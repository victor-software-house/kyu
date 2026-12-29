//! Walks a declarative `CUE` file AST into a [`kyu_ir::Schema`].

mod compound;
mod expr;

use std::collections::{BTreeMap, BTreeSet};

use kyu_ir::{
    Definition, Literal, PackageRecord, RawAttribute, Scalar, Schema, SchemaId, Shape, StructField,
    StructOpenness, StructShape,
};
use rscue_core::Span;
use rscue_parser::{
    AstArena, AttrId, BinaryOp, Decl, DeclId, Expr, ExprId, FieldConstraint, FieldLabel,
    FieldLabelKind, File,
};

use crate::{
    PureExtractError,
    literal::to_rust_stem,
    span::{CommentTable, LineIndex},
};

/// Whether struct literals inside the current scope default to closed or open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum StructDefault {
    Closed,
    Open,
}

/// Output of lowering one `CUE` expression.
#[derive(Clone)]
pub(super) struct LoweredExpr {
    pub(super) shape: Shape,
    pub(super) default_literal: Option<Literal>,
    pub(super) nullable: bool,
}

impl LoweredExpr {
    pub(super) const fn plain(shape: Shape) -> Self {
        Self {
            shape,
            default_literal: None,
            nullable: false,
        }
    }

    pub(super) fn with_default(mut self, default_literal: Literal) -> Self {
        self.default_literal = Some(default_literal);
        self
    }

    pub(super) const fn into_nullable(mut self) -> Self {
        self.nullable = true;
        self
    }
}

/// Walks a parsed `CUE` [`File`] into a lossless [`Schema`].
pub(crate) struct PureLowerer<'a> {
    pub(super) file_name: &'a str,
    pub(super) arena: &'a AstArena,
    pub(super) lines: LineIndex<'a>,
    pub(super) comments: CommentTable,
    pub(super) pkg_name: String,
    pub(super) top_defs: BTreeMap<String, (ExprId, Span)>,
    pub(super) active_inline: BTreeSet<String>,
    pub(super) schema: Schema,
}

impl<'a> PureLowerer<'a> {
    pub(crate) fn lower_file(
        file_name: &'a str,
        source: &'a str,
        parsed: &File,
        arena: &'a AstArena,
    ) -> Result<Schema, PureExtractError> {
        let lines = LineIndex::new(file_name, source);
        let comments = CommentTable::from_comments(arena.comments(parsed.comments), arena, &lines);
        let pkg_name = parsed
            .package
            .map_or_default(|pkg| arena.str(pkg.name.name).to_owned());
        let mut lowerer = Self {
            file_name,
            arena,
            lines,
            comments,
            pkg_name,
            top_defs: BTreeMap::new(),
            active_inline: BTreeSet::new(),
            schema: Schema::empty("pure"),
        };
        lowerer.run(parsed)?;
        Ok(lowerer.schema)
    }

    fn run(&mut self, parsed: &File) -> Result<(), PureExtractError> {
        for &imp_decl_id in self.arena.import_decls(parsed.imports) {
            let imp_decl = self.arena.import_decl(imp_decl_id);
            if let Some(&spec_id) = self.arena.import_specs(imp_decl.specs).first() {
                let spec = self.arena.import_spec(spec_id);
                let path = self.arena.str(spec.path);
                return Err(self.dynamic(spec.span, format!("import `{path}`")));
            }
        }

        if let Some(pkg) = parsed.package {
            let (pkg_line, _) = self
                .lines
                .line_col(usize::try_from(pkg.span.start).unwrap_or(0));
            let name = self.pkg_name.clone();
            self.schema.packages.push(PackageRecord {
                import_path: name.clone(),
                name,
                docs: self.comments.leading_docs(pkg_line),
                attributes: self.collect_attrs(self.arena.attr_list(parsed.attrs)),
            });
        }

        let decls = self.arena.decl_list(parsed.decls);
        self.index_top_defs(decls);

        let mut def_roots = Vec::new();
        let mut field_roots = Vec::new();
        for &decl_id in decls {
            match self.arena.decl(decl_id) {
                Decl::Field(field_id) => {
                    let field = self.arena.field(*field_id);
                    let Some((first, tail)) = self.arena.field_labels(field.labels).split_first()
                    else {
                        continue;
                    };
                    let key = self.label_name(first)?;
                    if key.starts_with('_') {
                        continue;
                    }
                    let id = self.qualify_id(&key);
                    let is_def = key.starts_with('#');
                    let struct_default =
                        if is_def { StructDefault::Closed } else { StructDefault::Open };
                    let (start_line, _) = self
                        .lines
                        .line_col(usize::try_from(field.span.start).unwrap_or(0));
                    let docs = self.comments.leading_docs(start_line);
                    let mut attrs = self.collect_attrs(self.arena.attr_list(field.attrs));
                    let lowered = if tail.is_empty() {
                        self.lower_expr(&id, field.value, struct_default, &mut attrs)?
                    } else {
                        self.lower_shorthand_labels(&id, tail, field.value, struct_default)?
                    };
                    let deprecated = extract_deprecated(&attrs);
                    let def = Definition {
                        id: id.clone(),
                        cue_path: id.as_str().to_owned(),
                        rust_stem: to_rust_stem(&key),
                        docs,
                        span: Some(self.lines.source_span(field.span)),
                        attributes: attrs,
                        deprecated,
                        rules: Vec::new(),
                        shape: lowered.shape,
                    };
                    self.schema.insert_definition(def);
                    if is_def {
                        def_roots.push(id);
                    } else {
                        field_roots.push(id);
                    }
                }
                Decl::Attr(_) | Decl::Ellipsis(_) => {}
                Decl::Embedding(emb) => {
                    return Err(self.dynamic(emb.span, "top-level embedding"));
                }
                Decl::Let(decl) => {
                    return Err(self.dynamic(decl.span, "`let` binding"));
                }
                Decl::Bad(span) => {
                    return Err(PureExtractError::Parse {
                        file: self.file_name.to_owned(),
                        message: String::from("invalid top-level declaration"),
                        span: Some(self.lines.source_span(*span)),
                    });
                }
            }
        }

        self.schema.roots = if def_roots.is_empty() { field_roots } else { def_roots };
        Ok(())
    }

    fn index_top_defs(&mut self, decls: &[DeclId]) {
        for &decl_id in decls {
            if let Decl::Field(field_id) = self.arena.decl(decl_id) {
                let field = self.arena.field(*field_id);
                let labels = self.arena.field_labels(field.labels);
                if let [label] = labels
                    && let FieldLabelKind::Ident(ident) = label.kind
                {
                    let name = self.arena.str(ident.name);
                    if name.starts_with('#') {
                        self.top_defs
                            .insert(name.to_owned(), (field.value, field.span));
                    }
                }
            }
        }
    }

    pub(super) fn lower_shorthand_labels(
        &mut self,
        parent_id: &SchemaId,
        rest: &[FieldLabel],
        value: ExprId,
        struct_default: StructDefault,
    ) -> Result<LoweredExpr, PureExtractError> {
        let Some((first, tail)) = rest.split_first() else {
            let mut attrs = Vec::new();
            return self.lower_expr(parent_id, value, struct_default, &mut attrs);
        };
        let name = self.label_name(first)?;
        let child_id = SchemaId::new(format!("{}.{name}", parent_id.as_str()));
        let mut child_attrs = Vec::new();
        let LoweredExpr {
            shape,
            default_literal,
            nullable,
        } = if tail.is_empty() {
            self.lower_expr(&child_id, value, struct_default, &mut child_attrs)?
        } else {
            self.lower_shorthand_labels(&child_id, tail, value, struct_default)?
        };
        let field_schema_id = self.register_child_or_ref(&child_id, &name, &shape, child_attrs);
        let field = StructField {
            name,
            schema_id: field_schema_id,
            optional: matches!(first.constraint, FieldConstraint::Optional),
            required: matches!(first.constraint, FieldConstraint::Required),
            nullable,
            default_literal,
            docs: Vec::new(),
            span: Some(self.lines.source_span(first.span)),
            attributes: Vec::new(),
        };
        let openness = match struct_default {
            StructDefault::Closed => StructOpenness::Closed,
            StructDefault::Open => StructOpenness::Open,
        };
        Ok(LoweredExpr::plain(Shape::Struct(StructShape {
            openness,
            fields: vec![field],
            patterns: Vec::new(),
            embeddings: Vec::new(),
        })))
    }

    pub(super) fn register_child_or_ref(
        &mut self,
        child_id: &SchemaId,
        name: &str,
        shape: &Shape,
        attrs: Vec<RawAttribute>,
    ) -> SchemaId {
        if let Shape::Ref { target } = shape {
            return target.clone();
        }
        let deprecated = extract_deprecated(&attrs);
        self.schema.insert_definition(Definition {
            id: child_id.clone(),
            cue_path: child_id.as_str().to_owned(),
            rust_stem: to_rust_stem(name),
            docs: Vec::new(),
            span: None,
            attributes: attrs,
            deprecated,
            rules: Vec::new(),
            shape: shape.clone(),
        });
        child_id.clone()
    }

    pub(super) fn flatten_binary(&self, op: BinaryOp, expr_id: ExprId, out: &mut Vec<ExprId>) {
        if let Expr::Binary {
            op: inner_op,
            lhs,
            rhs,
            op_span: _,
            span: _,
        } = self.arena.expr(expr_id)
            && *inner_op == op
        {
            self.flatten_binary(op, *lhs, out);
            self.flatten_binary(op, *rhs, out);
        } else if let Expr::Paren { inner, span: _ } = self.arena.expr(expr_id) {
            self.flatten_binary(op, *inner, out);
        } else {
            out.push(expr_id);
        }
    }

    pub(super) fn label_name(&self, label: &FieldLabel) -> Result<String, PureExtractError> {
        match label.kind {
            FieldLabelKind::Ident(ident) => Ok(self.arena.str(ident.name).to_owned()),
            FieldLabelKind::String(lit) => Ok(self.arena.str(lit.value).to_owned()),
            FieldLabelKind::Interpolation(_)
            | FieldLabelKind::Dynamic(_)
            | FieldLabelKind::Pattern(_) => Err(self.dynamic(label.span, "dynamic field label")),
        }
    }

    pub(super) fn qualify_id(&self, name: &str) -> SchemaId {
        if self.pkg_name.is_empty() {
            SchemaId::new(name)
        } else {
            SchemaId::new(format!("{}.{name}", self.pkg_name))
        }
    }

    pub(super) fn collect_attrs(&self, ids: &[AttrId]) -> Vec<RawAttribute> {
        ids.iter().map(|&id| self.to_raw_attr(id)).collect()
    }

    pub(super) fn to_raw_attr(&self, id: AttrId) -> RawAttribute {
        let attr = self.arena.attr(id);
        RawAttribute {
            name: self.arena.str(attr.name).to_owned(),
            body: self.arena.str(attr.body).to_owned(),
            span: Some(self.lines.source_span(attr.span)),
        }
    }

    pub(super) fn dynamic(&self, span: Span, detail: impl Into<String>) -> PureExtractError {
        PureExtractError::UnsupportedDynamic {
            file: self.file_name.to_owned(),
            detail: detail.into(),
            span: Some(self.lines.source_span(span)),
        }
    }
}

pub(super) const fn is_null_shape(shape: &Shape) -> bool {
    matches!(
        shape,
        Shape::Literal {
            literal: Literal::Null,
        } | Shape::Primitive {
            scalar: Scalar::Null,
            numeric_bounds: _,
            string_rules: _,
        }
    )
}

pub(super) fn extract_deprecated(attrs: &[RawAttribute]) -> Option<String> {
    attrs
        .iter()
        .find(|attr| attr.name == "deprecated")
        .map(|attr| attr.body.clone())
}
