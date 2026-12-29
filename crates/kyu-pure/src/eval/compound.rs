//! Lowers struct, list, tuple, `&`, and `|` forms for `kyu-pure`.

use std::collections::BTreeSet;

use kyu_ir::{
    Definition, DisjunctionBranch, DisjunctionShape, ListRules, ListShape, MapShape,
    PatternConstraint, RawAttribute, SchemaId, Shape, StructField, StructOpenness, StructShape,
    TupleShape,
};
use rscue_core::{Span, Spanned as _};
use rscue_parser::{
    BinaryOp, Decl, EmbeddingKind, Expr, ExprId, Field, FieldConstraint, FieldLabel,
    FieldLabelKind, ListLit, StructLit, UnaryOp,
};

use super::{
    CollapseMode, LoweredExpr, PureLowerer, StructDefault, extract_deprecated, is_null_shape,
};
use crate::{
    PureExtractError,
    literal::to_rust_stem,
    unify::{LiteralFit, classify_disjunction},
};

impl PureLowerer<'_> {
    pub(super) fn lower_disjunction(
        &mut self,
        path_id: &SchemaId,
        lhs: ExprId,
        rhs: ExprId,
        _span: Span,
        struct_default: StructDefault,
        collapse_mode: CollapseMode,
    ) -> Result<LoweredExpr, PureExtractError> {
        self.check_deadline()?;
        let mut raw_arms = Vec::new();
        self.flatten_binary(BinaryOp::Or, lhs, &mut raw_arms);
        self.flatten_binary(BinaryOp::Or, rhs, &mut raw_arms);

        let mut lowered_arms = Vec::with_capacity(raw_arms.len());
        for (idx, arm_expr) in raw_arms.into_iter().enumerate() {
            let is_default = matches!(
                self.arena.expr(arm_expr),
                Expr::Unary {
                    op: UnaryOp::Default,
                    expr: _,
                    op_span: _,
                    span: _,
                }
            );
            let arm_id = SchemaId::new(format!("{}.{idx}", path_id.as_str()));
            let mut attrs = Vec::new();
            let lowered = self.lower_expr(
                &arm_id,
                arm_expr,
                struct_default,
                CollapseMode::Standalone,
                &mut attrs,
            )?;
            lowered_arms.push((arm_id, is_default, lowered, attrs));
        }

        if matches!(collapse_mode, CollapseMode::StructField)
            && let Some(collapsed) = self.try_collapse_field_disjunction(path_id, &lowered_arms)?
        {
            return Ok(collapsed);
        }

        let mut branches = Vec::with_capacity(lowered_arms.len());
        for (arm_id, is_default, lowered, attrs) in lowered_arms {
            let literal = match &lowered.shape {
                Shape::Literal { literal } => Some(literal.clone()),
                Shape::Primitive {
                    scalar: _,
                    numeric_bounds: _,
                    string_rules: _,
                }
                | Shape::Struct(_)
                | Shape::List(_)
                | Shape::Tuple(_)
                | Shape::Map(_)
                | Shape::Disjunction(_)
                | Shape::Alias {
                    target: _,
                    newtype: _,
                }
                | Shape::Ref { target: _ }
                | Shape::Any
                | Shape::Constrained { inner: _, rules: _ } => None,
            };
            let branch_schema_id = if let Shape::Ref { target } = lowered.shape {
                target
            } else {
                self.schema.insert_definition(Definition {
                    id: arm_id.clone(),
                    cue_path: arm_id.as_str().to_owned(),
                    rust_stem: to_rust_stem(arm_id.as_str()),
                    docs: Vec::new(),
                    span: None,
                    attributes: attrs.clone(),
                    deprecated: extract_deprecated(&attrs),
                    rules: Vec::new(),
                    shape: lowered.shape,
                });
                arm_id
            };
            branches.push(DisjunctionBranch {
                schema_id: branch_schema_id,
                is_default,
                literal,
                docs: Vec::new(),
                attributes: attrs,
            });
        }

        let (form, tag_field) = classify_disjunction(&branches, &self.schema.definitions);
        Ok(LoweredExpr::plain(Shape::Disjunction(DisjunctionShape {
            form,
            tag_field,
            branches,
        })))
    }

    pub(super) fn lower_struct(
        &mut self,
        path_id: &SchemaId,
        st: &StructLit,
        struct_default: StructDefault,
        extra_attrs: &mut Vec<RawAttribute>,
    ) -> Result<LoweredExpr, PureExtractError> {
        self.check_deadline()?;
        let mut openness = if matches!(struct_default, StructDefault::Closed) || st.closed_hash {
            StructOpenness::Closed
        } else {
            StructOpenness::Open
        };
        let mut fields = Vec::new();
        let mut seen_fields = BTreeSet::new();
        let mut pattern_entries = Vec::new();
        let mut embeddings = Vec::new();

        for &decl_id in self.arena.decl_list(st.decls) {
            match self.arena.decl(decl_id) {
                Decl::Field(field_id) => {
                    let field = self.arena.field(*field_id);
                    let Some((first, tail)) = self.arena.field_labels(field.labels).split_first()
                    else {
                        continue;
                    };
                    if let FieldLabelKind::Pattern(pat_expr) = first.kind {
                        let pat_idx = pattern_entries.len();
                        pattern_entries.push(self.lower_pattern_field(
                            path_id,
                            pat_idx,
                            pat_expr,
                            tail,
                            field.value,
                            struct_default,
                        )?);
                    } else if let Some(struct_field) = self.lower_named_field(
                        path_id,
                        field,
                        first,
                        tail,
                        struct_default,
                        &mut seen_fields,
                    )? {
                        fields.push(struct_field);
                    }
                }
                Decl::Ellipsis(_) => openness = StructOpenness::Open,
                Decl::Attr(attr_id) => extra_attrs.push(self.to_raw_attr(*attr_id)),
                Decl::Embedding(emb) => match &emb.kind {
                    EmbeddingKind::Comprehension(_) => {
                        return Err(self.dynamic(emb.span, "struct comprehension"));
                    }
                    EmbeddingKind::Expr(expr_id) => {
                        if let Expr::Ident(ident) = self.arena.expr(*expr_id) {
                            let name = self.arena.str(ident.name);
                            if self.top_defs.contains_key(name) {
                                embeddings.push(self.qualify_id(name));
                                continue;
                            }
                        }
                        return Err(self.dynamic(emb.span, "dynamic struct embedding"));
                    }
                },
                Decl::Let(decl) => {
                    return Err(self.dynamic(decl.span, "`let` binding inside struct"));
                }
                Decl::Bad(span) => {
                    return Err(PureExtractError::Parse {
                        file: self.file_name.to_owned(),
                        message: String::from("invalid struct declaration"),
                        span: Some(self.lines.source_span(*span)),
                    });
                }
            }
        }

        if fields.is_empty()
            && embeddings.is_empty()
            && pattern_entries.len() == 1
            && let Some((key_pattern, entry_schema)) = pattern_entries.pop()
        {
            return Ok(LoweredExpr::plain(Shape::Map(MapShape {
                key_pattern,
                entry_schema,
            })));
        }
        let patterns: Vec<PatternConstraint> = pattern_entries
            .into_iter()
            .map(|(key_pattern, entry_schema)| PatternConstraint {
                key_pattern,
                entry_schema,
            })
            .collect();
        if matches!(openness, StructOpenness::Closed) && !patterns.is_empty() {
            openness = StructOpenness::ClosedWithPattern;
        }
        Ok(LoweredExpr::plain(Shape::Struct(StructShape {
            openness,
            fields,
            patterns,
            embeddings,
        })))
    }

    fn lower_named_field(
        &mut self,
        path_id: &SchemaId,
        field: &Field,
        first: &FieldLabel,
        tail: &[FieldLabel],
        struct_default: StructDefault,
        seen_fields: &mut BTreeSet<String>,
    ) -> Result<Option<StructField>, PureExtractError> {
        let name = self.label_name(first)?;
        if matches!(first.kind, FieldLabelKind::Ident(_)) && name.starts_with('_') {
            return Ok(None);
        }
        seen_fields
            .insert(name.clone())
            .then_some(())
            .ok_or_else(|| self.dynamic(field.span, format!("repeated struct field `{name}`")))?;
        let (start_line, _) = self
            .lines
            .line_col(usize::try_from(field.span.start).unwrap_or(0));
        let docs = self.comments.leading_docs(start_line);
        let field_attrs = self.collect_attrs(self.arena.attr_list(field.attrs));
        let child_id = SchemaId::new(format!("{}.{name}", path_id.as_str()));
        let mut inner_attrs = Vec::new();
        let LoweredExpr {
            shape,
            default_literal,
            nullable,
        } = if tail.is_empty() {
            self.lower_expr(
                &child_id,
                field.value,
                struct_default,
                CollapseMode::StructField,
                &mut inner_attrs,
            )?
        } else {
            self.lower_shorthand_labels(&child_id, tail, field.value, struct_default)?
        };
        let schema_id = self.register_child_or_ref(&child_id, &name, &shape, inner_attrs);
        Ok(Some(StructField {
            name,
            schema_id,
            optional: matches!(first.constraint, FieldConstraint::Optional),
            required: matches!(first.constraint, FieldConstraint::Required),
            nullable,
            default_literal,
            docs,
            span: Some(self.lines.source_span(field.span)),
            attributes: field_attrs,
        }))
    }

    fn lower_pattern_field(
        &mut self,
        parent_id: &SchemaId,
        pattern_idx: usize,
        pat_expr: ExprId,
        tail: &[FieldLabel],
        value_expr: ExprId,
        struct_default: StructDefault,
    ) -> Result<(Option<String>, SchemaId), PureExtractError> {
        let expr = self.arena.expr(pat_expr);
        let key_pattern = if let Expr::Ident(ident) = expr
            && self.arena.str(ident.name) == "string"
        {
            None
        } else if let Expr::Unary {
            op: UnaryOp::Match,
            expr: inner,
            op_span: _,
            span,
        } = expr
        {
            let Expr::String(lit) = self.arena.expr(*inner) else {
                return Err(self.dynamic(*span, "dynamic pattern key"));
            };
            Some(self.arena.str(lit.value).to_owned())
        } else {
            return Err(self.dynamic(expr.span(), "dynamic pattern key constraint"));
        };
        let entry_id = pattern_entry_id(parent_id, pattern_idx);
        let mut attrs = Vec::new();
        let lowered = if tail.is_empty() {
            self.lower_expr(
                &entry_id,
                value_expr,
                struct_default,
                CollapseMode::Standalone,
                &mut attrs,
            )?
        } else {
            self.lower_shorthand_labels(&entry_id, tail, value_expr, struct_default)?
        };
        let entry_schema = self.register_child_or_ref(&entry_id, "Entry", &lowered.shape, attrs);
        Ok((key_pattern, entry_schema))
    }

    pub(super) fn lower_list(
        &mut self,
        path_id: &SchemaId,
        list: &ListLit,
        struct_default: StructDefault,
    ) -> Result<LoweredExpr, PureExtractError> {
        let elems = self.arena.expr_list(list.elems);
        if elems.is_empty()
            && let Some(ellipsis) = list.ellipsis
        {
            let elem_id = SchemaId::new(format!("{}.$elem", path_id.as_str()));
            let element = match ellipsis.ty {
                Some(ty_expr) => {
                    let mut attrs = Vec::new();
                    let lowered = self.lower_expr(
                        &elem_id,
                        ty_expr,
                        struct_default,
                        CollapseMode::Standalone,
                        &mut attrs,
                    )?;
                    self.register_child_or_ref(&elem_id, "Item", &lowered.shape, attrs)
                }
                None => self.register_child_or_ref(&elem_id, "Item", &Shape::Any, Vec::new()),
            };
            return Ok(LoweredExpr::plain(Shape::List(ListShape {
                element,
                rules: ListRules::default(),
            })));
        }

        let mut tuple_ids = Vec::with_capacity(elems.len());
        for (idx, &elem_expr) in elems.iter().enumerate() {
            let elem_id = SchemaId::new(format!("{}.{idx}", path_id.as_str()));
            let mut attrs = Vec::new();
            let lowered = self.lower_expr(
                &elem_id,
                elem_expr,
                struct_default,
                CollapseMode::Standalone,
                &mut attrs,
            )?;
            let registered =
                self.register_child_or_ref(&elem_id, &format!("Elem{idx}"), &lowered.shape, attrs);
            tuple_ids.push(registered);
        }
        let tail = match list.ellipsis.and_then(|e| e.ty) {
            Some(tail_expr) => {
                let tail_id = SchemaId::new(format!("{}.$tail", path_id.as_str()));
                let mut attrs = Vec::new();
                let lowered = self.lower_expr(
                    &tail_id,
                    tail_expr,
                    struct_default,
                    CollapseMode::Standalone,
                    &mut attrs,
                )?;
                Some(self.register_child_or_ref(&tail_id, "Tail", &lowered.shape, attrs))
            }
            None => None,
        };
        Ok(LoweredExpr::plain(Shape::Tuple(TupleShape {
            elements: tuple_ids,
            tail,
        })))
    }
    fn try_collapse_field_disjunction(
        &mut self,
        path_id: &SchemaId,
        arms: &[(SchemaId, bool, LoweredExpr, Vec<RawAttribute>)],
    ) -> Result<Option<LoweredExpr>, PureExtractError> {
        match arms {
            [(_, def_a, low_a, _), (_, def_b, low_b, _)] => {
                let mark_a = if *def_a { DefaultMark::Marked } else { DefaultMark::Plain };
                let mark_b = if *def_b { DefaultMark::Marked } else { DefaultMark::Plain };
                self.collapse_pair(path_id, mark_a, low_a, low_b)?
                    .map_or_else(
                        || self.collapse_pair(path_id, mark_b, low_b, low_a),
                        |collapsed| Ok(Some(collapsed)),
                    )
            }
            [first, second, third] => {
                self.collapse_nullable_default_triple(path_id, [first, second, third])
            }
            _ => Ok(None),
        }
    }

    fn collapse_nullable_default_triple(
        &mut self,
        path_id: &SchemaId,
        arms: [&(SchemaId, bool, LoweredExpr, Vec<RawAttribute>); 3],
    ) -> Result<Option<LoweredExpr>, PureExtractError> {
        let mut has_null = false;
        let mut default_lit = None;
        let mut target = None;
        for (_, is_default, lowered, _) in arms {
            let is_null = is_null_shape(&lowered.shape);
            let is_lit = matches!(lowered.shape, Shape::Literal { literal: _ });
            match (*is_default, is_null, is_lit) {
                (false, true, _) if !has_null => has_null = true,
                (true, false, true)
                    if default_lit.is_none()
                        && let Shape::Literal { literal } = &lowered.shape =>
                {
                    default_lit = Some(literal.clone());
                }
                (false, false, false) if target.is_none() => {
                    target = Some(lowered);
                }
                _ => return Ok(None),
            }
        }
        if has_null
            && let (Some(lit), Some(target_expr)) = (default_lit, target)
            && matches!(
                self.literal_fits_shape(path_id, &lit, &target_expr.shape)?,
                LiteralFit::Fits
            )
        {
            Ok(Some(target_expr.clone().with_default(lit).into_nullable()))
        } else {
            Ok(None)
        }
    }

    fn collapse_pair(
        &mut self,
        path_id: &SchemaId,
        first_mark: DefaultMark,
        first: &LoweredExpr,
        second: &LoweredExpr,
    ) -> Result<Option<LoweredExpr>, PureExtractError> {
        if matches!(first_mark, DefaultMark::Marked)
            && let Shape::Literal { literal } = &first.shape
            && !matches!(second.shape, Shape::Literal { literal: _ })
        {
            if is_null_shape(&first.shape) && !is_null_shape(&second.shape) {
                Ok(Some(
                    second.clone().with_default(literal.clone()).into_nullable(),
                ))
            } else if matches!(
                self.literal_fits_shape(path_id, literal, &second.shape)?,
                LiteralFit::Fits
            ) {
                Ok(Some(second.clone().with_default(literal.clone())))
            } else {
                Ok(None)
            }
        } else if is_null_shape(&first.shape) && !is_null_shape(&second.shape) {
            Ok(Some(second.clone().into_nullable()))
        } else {
            Ok(None)
        }
    }
}

pub(super) fn pattern_entry_id(parent_id: &SchemaId, pattern_idx: usize) -> SchemaId {
    if pattern_idx == 0 {
        SchemaId::new(format!("{}.$entry", parent_id.as_str()))
    } else {
        SchemaId::new(format!("{}.$entry{pattern_idx}", parent_id.as_str()))
    }
}

#[derive(Clone, Copy)]
enum DefaultMark {
    Marked,
    Plain,
}
