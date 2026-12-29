//! Lowers `CUE` `&` conjunctions and unifies struct shapes for `kyu-pure`.

use std::collections::BTreeSet;

use kyu_ir::{RawAttribute, SchemaId, Shape, SourceSpan, StructOpenness, StructShape};
use rscue_core::Span;
use rscue_parser::{BinaryOp, ExprId};

use super::{CollapseMode, LoweredExpr, PureLowerer, StructDefault, compound::pattern_entry_id};
use crate::{
    PureExtractError,
    unify::{Nullability, intersect_nullable, unify_non_struct_shapes},
};

impl PureLowerer<'_> {
    #[expect(
        clippy::too_many_arguments,
        reason = "conjunction lowering threads scope, collapse mode, and attributes"
    )]
    pub(super) fn lower_conjunction(
        &mut self,
        path_id: &SchemaId,
        lhs: ExprId,
        rhs: ExprId,
        span: Span,
        struct_default: StructDefault,
        collapse_mode: CollapseMode,
        extra_attrs: &mut Vec<RawAttribute>,
    ) -> Result<LoweredExpr, PureExtractError> {
        self.check_deadline()?;
        let mut terms = Vec::new();
        self.flatten_binary(BinaryOp::And, lhs, &mut terms);
        self.flatten_binary(BinaryOp::And, rhs, &mut terms);

        let and_prefix = format!("{}.$and.", path_id.as_str());
        let mut acc = LoweredExpr::plain(Shape::Any);
        let mut seen_refs = BTreeSet::new();
        let src_span = self.lines.source_span(span);

        for (idx, term) in terms.into_iter().enumerate() {
            self.check_deadline()?;
            let term_id = SchemaId::new(format!("{and_prefix}{idx}"));
            let mut next =
                self.lower_expr(&term_id, term, struct_default, collapse_mode, extra_attrs)?;
            if let Shape::Ref { ref target } = next.shape {
                if !seen_refs.insert(target.clone()) {
                    continue;
                }
                if let Some(expanded) = self.try_expand_top_def(&term_id, target, collapse_mode)? {
                    next = expanded;
                }
            }
            if next.default_literal.is_some() {
                acc.default_literal = next.default_literal;
            }
            let lhs_null = if acc.nullable { Nullability::Nullable } else { Nullability::NonNull };
            let rhs_null = if next.nullable { Nullability::Nullable } else { Nullability::NonNull };
            let nullable = intersect_nullable((&acc.shape, lhs_null), (&next.shape, rhs_null));
            acc.shape =
                self.unify_shapes_in_ctx(path_id, &and_prefix, acc.shape, next.shape, &src_span)?;
            acc.nullable = nullable;
        }
        if let Shape::Struct(ref mut st) = acc.shape {
            self.rehome_struct_children(path_id, &and_prefix, st);
        }
        Ok(acc)
    }

    fn try_expand_top_def(
        &mut self,
        term_id: &SchemaId,
        target: &SchemaId,
        collapse_mode: CollapseMode,
    ) -> Result<Option<LoweredExpr>, PureExtractError> {
        let short = target
            .as_str()
            .rsplit_once('.')
            .map_or(target.as_str(), |(_, tail)| tail)
            .to_owned();
        let Some(def_field_id) = self.top_defs.get(&short).copied() else {
            return Ok(None);
        };
        let def_field = self.arena.field(def_field_id);
        let def_span = def_field.span;
        self.active_inline
            .insert(short.clone())
            .then_some(())
            .ok_or_else(|| self.dynamic(def_span, format!("cyclic unification of `{short}`")))?;
        let labels = self.arena.field_labels(def_field.labels);
        let tail = labels.get(1..).unwrap_or(&[]);
        let mut ignored = Vec::new();
        let expanded = if tail.is_empty() {
            self.lower_expr(
                term_id,
                def_field.value,
                StructDefault::Closed,
                collapse_mode,
                &mut ignored,
            )
        } else {
            self.lower_shorthand_labels(term_id, tail, def_field.value, StructDefault::Closed)
        };
        self.active_inline.remove(&short);
        let mut expanded = expanded?;
        if let Shape::Struct(ref mut st) = expanded.shape
            && !st.embeddings.contains(target)
        {
            st.embeddings.push(target.clone());
        }
        Ok(Some(expanded))
    }

    fn unify_shapes_in_ctx(
        &mut self,
        path_id: &SchemaId,
        and_prefix: &str,
        lhs: Shape,
        rhs: Shape,
        span: &SourceSpan,
    ) -> Result<Shape, PureExtractError> {
        match (lhs, rhs) {
            (Shape::Struct(left), Shape::Struct(right)) => self
                .unify_struct_shapes(path_id, and_prefix, left, right, span)
                .map(Shape::Struct),
            (left, right) => unify_non_struct_shapes(left, right, self.file_name, span.clone()),
        }
    }

    fn unify_struct_shapes(
        &mut self,
        path_id: &SchemaId,
        and_prefix: &str,
        mut left: StructShape,
        right: StructShape,
        span: &SourceSpan,
    ) -> Result<StructShape, PureExtractError> {
        left.openness = match (left.openness, right.openness) {
            (StructOpenness::Closed, _) | (_, StructOpenness::Closed) => StructOpenness::Closed,
            (StructOpenness::ClosedWithPattern, _) | (_, StructOpenness::ClosedWithPattern) => {
                StructOpenness::ClosedWithPattern
            }
            (StructOpenness::Open, StructOpenness::Open) => StructOpenness::Open,
        };
        for incoming in right.fields {
            if let Some(existing) = left.fields.iter_mut().find(|f| f.name == incoming.name) {
                let left_shape = self
                    .schema
                    .definition(&existing.schema_id)
                    .map_or(Shape::Any, |d| d.shape.clone());
                let right_shape = self
                    .schema
                    .definition(&incoming.schema_id)
                    .map_or(Shape::Any, |d| d.shape.clone());
                let merged_id = SchemaId::new(format!("{}.{}", path_id.as_str(), existing.name));
                let merged_shape = self.unify_shapes_in_ctx(
                    &merged_id,
                    and_prefix,
                    left_shape.clone(),
                    right_shape.clone(),
                    span,
                )?;
                let old_left = existing.schema_id.clone();
                let old_right = incoming.schema_id.clone();
                existing.optional &= incoming.optional;
                existing.required |= incoming.required;
                let lhs_null =
                    if existing.nullable { Nullability::Nullable } else { Nullability::NonNull };
                let rhs_null =
                    if incoming.nullable { Nullability::Nullable } else { Nullability::NonNull };
                existing.nullable =
                    intersect_nullable((&left_shape, lhs_null), (&right_shape, rhs_null));
                if incoming.default_literal.is_some() {
                    existing.default_literal = incoming.default_literal;
                }
                if existing.docs.is_empty() {
                    existing.docs = incoming.docs;
                }
                existing.attributes.extend(incoming.attributes);
                let field_attrs = existing.attributes.clone();
                existing.schema_id = self.register_child_or_ref(
                    &merged_id,
                    &existing.name,
                    &merged_shape,
                    field_attrs,
                );
                if old_left.as_str().starts_with(and_prefix) && old_left != existing.schema_id {
                    let _ = self.schema.definitions.remove(&old_left);
                }
                if old_right.as_str().starts_with(and_prefix) && old_right != existing.schema_id {
                    let _ = self.schema.definitions.remove(&old_right);
                }
            } else {
                left.fields.push(incoming);
            }
        }
        left.patterns.extend(right.patterns);
        if matches!(left.openness, StructOpenness::Closed) && !left.patterns.is_empty() {
            left.openness = StructOpenness::ClosedWithPattern;
        }
        for emb in right.embeddings {
            if !left.embeddings.contains(&emb) {
                left.embeddings.push(emb);
            }
        }
        Ok(left)
    }

    fn rehome_struct_children(
        &mut self,
        path_id: &SchemaId,
        and_prefix: &str,
        st: &mut StructShape,
    ) {
        for field in &mut st.fields {
            if field.schema_id.as_str().starts_with(and_prefix) {
                let target_id = SchemaId::new(format!("{}.{}", path_id.as_str(), field.name));
                if let Some(mut def) = self.schema.definitions.remove(&field.schema_id) {
                    def.id = target_id.clone();
                    target_id.as_str().clone_into(&mut def.cue_path);
                    self.schema.insert_definition(def);
                    field.schema_id = target_id;
                }
            }
        }
        for (idx, pattern) in st.patterns.iter_mut().enumerate() {
            if pattern.entry_schema.as_str().starts_with(and_prefix) {
                let target_id = pattern_entry_id(path_id, idx);
                if let Some(mut def) = self.schema.definitions.remove(&pattern.entry_schema) {
                    def.id = target_id.clone();
                    target_id.as_str().clone_into(&mut def.cue_path);
                    self.schema.insert_definition(def);
                    pattern.entry_schema = target_id;
                }
            }
        }
    }
}
