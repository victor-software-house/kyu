//! Lowers `CUE` `&` conjunctions and unifies struct shapes for `kyu-pure`.

use std::collections::BTreeSet;

use kyu_ir::{Literal, RawAttribute, SchemaId, Shape, SourceSpan, StructOpenness, StructShape};
use rscue_core::Span;
use rscue_parser::{BinaryOp, ExprId};

use super::{CollapseMode, LoweredExpr, PureLowerer, StructDefault, compound::pattern_entry_id};
use crate::{
    PureExtractError,
    literal::to_rust_stem,
    unify::{
        LiteralFit, Nullability, check_literal_against_shape, intersect_nullable,
        unify_non_struct_shapes,
    },
};

const MAX_UNIFY_DEPTH: usize = 64;

/// Cached shape for fit checks.
#[derive(Clone, Debug)]
pub(super) enum FitShape {
    Leaf(Shape),
    Disjunction(Vec<Self>),
}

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
        let term_count = terms.len();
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
            acc.shape = self.unify_shapes_in_ctx(
                path_id,
                &and_prefix,
                acc.shape,
                next.shape,
                &src_span,
                0,
            )?;
            acc.nullable = nullable;
        }
        if let Some(lit) = acc.default_literal.clone() {
            let nullability =
                if acc.nullable { Nullability::Nullable } else { Nullability::NonNull };
            if !self.default_still_fits(path_id, &lit, &acc.shape, nullability, &src_span)? {
                acc.default_literal = None;
            }
        }
        if let Shape::Struct(ref mut st) = acc.shape {
            self.rehome_struct_children(path_id, &and_prefix, st);
        } else {
            for idx in 0..term_count {
                let term_id = SchemaId::new(format!("{and_prefix}{idx}"));
                rewrite_shape_prefix(&mut acc.shape, term_id.as_str(), path_id.as_str());
                self.rehome_descendants_and_drop(&term_id, path_id);
            }
        }
        Ok(acc)
    }

    pub(super) fn literal_fits_shape(
        &mut self,
        path_id: &SchemaId,
        literal: &Literal,
        shape: &Shape,
    ) -> Result<LiteralFit, PureExtractError> {
        let mut seen = BTreeSet::new();
        let summary = self.capture_fit_shape(shape, &mut BTreeSet::new());
        self.check_fit_shape(path_id, literal, &summary, &mut seen)
    }

    fn check_fit_shape(
        &mut self,
        path_id: &SchemaId,
        literal: &Literal,
        fit: &FitShape,
        seen: &mut BTreeSet<SchemaId>,
    ) -> Result<LiteralFit, PureExtractError> {
        match fit {
            FitShape::Disjunction(arms) => {
                let mut saw_unknown = false;
                for arm in arms {
                    match self.check_fit_shape(path_id, literal, arm, seen)? {
                        LiteralFit::Fits => return Ok(LiteralFit::Fits),
                        LiteralFit::Unknown => saw_unknown = true,
                        LiteralFit::Mismatch => {}
                    }
                }
                Ok(if saw_unknown { LiteralFit::Unknown } else { LiteralFit::Mismatch })
            }
            FitShape::Leaf(Shape::Ref { target }) => {
                if !seen.insert(target.clone()) {
                    return Ok(LiteralFit::Mismatch);
                }
                self.lookup_or_expand_fit(path_id, target)?
                    .map_or(Ok(LiteralFit::Mismatch), |resolved| {
                        self.check_fit_shape(path_id, literal, &resolved, seen)
                    })
            }
            FitShape::Leaf(other) => Ok(check_literal_against_shape(literal, other)),
        }
    }

    fn capture_fit_shape(&self, shape: &Shape, seen: &mut BTreeSet<SchemaId>) -> FitShape {
        let Shape::Disjunction(disj) = shape else {
            return FitShape::Leaf(shape.clone());
        };
        let mut arms = Vec::with_capacity(disj.branches.len());
        for branch in &disj.branches {
            if let Some(ref lit) = branch.literal {
                arms.push(FitShape::Leaf(Shape::Literal {
                    literal: lit.clone(),
                }));
            } else if seen.insert(branch.schema_id.clone()) {
                if let Some(def) = self.schema.definition(&branch.schema_id) {
                    arms.push(self.capture_fit_shape(&def.shape, seen));
                } else {
                    arms.push(FitShape::Leaf(Shape::Ref {
                        target: branch.schema_id.clone(),
                    }));
                }
                seen.remove(&branch.schema_id);
            }
        }
        FitShape::Disjunction(arms)
    }

    fn lookup_or_expand_fit(
        &mut self,
        path_id: &SchemaId,
        cur: &SchemaId,
    ) -> Result<Option<FitShape>, PureExtractError> {
        if let Some(cached) = self
            .schema
            .definition(cur)
            .map(|d| Some(self.capture_fit_shape(&d.shape, &mut BTreeSet::new())))
            .or_else(|| self.fit_cache.get(cur).cloned())
        {
            return Ok(cached);
        }
        let short = cur
            .as_str()
            .rsplit_once('.')
            .map_or(cur.as_str(), |(_, tail)| tail);
        if self.active_inline.contains(short) {
            Ok(None)
        } else {
            let fit_prefix = format!("{}.$fit.", path_id.as_str());
            let scratch_id = SchemaId::new(format!("{fit_prefix}0"));
            let expanded = self.try_expand_top_def(&scratch_id, cur, CollapseMode::Standalone);
            let summary = match expanded {
                Ok(Some(exp)) => Some(self.capture_fit_shape(&exp.shape, &mut BTreeSet::new())),
                Ok(None) => None,
                Err(PureExtractError::UnsupportedDynamic {
                    file: _,
                    detail: _,
                    span: _,
                }) => {
                    self.schema
                        .definitions
                        .retain(|id, _| !id.as_str().starts_with(&fit_prefix));
                    return Ok(None);
                }
                Err(
                    err @ (PureExtractError::Parse {
                        file: _,
                        message: _,
                        span: _,
                    }
                    | PureExtractError::InputTooLarge {
                        file: _,
                        actual: _,
                        limit: _,
                    }
                    | PureExtractError::Timeout {
                        file: _,
                        deadline: _,
                    }),
                ) => {
                    self.schema
                        .definitions
                        .retain(|id, _| !id.as_str().starts_with(&fit_prefix));
                    return Err(err);
                }
            };
            self.schema
                .definitions
                .retain(|id, _| !id.as_str().starts_with(&fit_prefix));
            self.fit_cache.insert(cur.clone(), summary.clone());
            Ok(summary)
        }
    }

    fn resolve_leaf_for_checks(
        &mut self,
        path_id: &SchemaId,
        target: &SchemaId,
    ) -> Result<Option<Shape>, PureExtractError> {
        let mut seen = BTreeSet::new();
        let mut cur = target.clone();
        while seen.insert(cur.clone()) {
            match self.lookup_or_expand_fit(path_id, &cur)? {
                Some(FitShape::Leaf(Shape::Ref { target: next })) => cur = next,
                Some(FitShape::Leaf(leaf)) => return Ok(Some(leaf)),
                Some(FitShape::Disjunction(_)) | None => return Ok(None),
            }
        }
        Ok(None)
    }

    fn default_still_fits(
        &mut self,
        path_id: &SchemaId,
        literal: &Literal,
        shape: &Shape,
        nullability: Nullability,
        span: &SourceSpan,
    ) -> Result<bool, PureExtractError> {
        if matches!(literal, Literal::Null) {
            return Ok(matches!(nullability, Nullability::Nullable)
                || matches!(
                    shape,
                    Shape::Any
                        | Shape::Literal {
                            literal: Literal::Null
                        }
                ));
        }
        match self.literal_fits_shape(path_id, literal, shape)? {
            LiteralFit::Fits => Ok(true),
            LiteralFit::Mismatch => Ok(false),
            LiteralFit::Unknown => Err(PureExtractError::UnsupportedDynamic {
                file: self.file_name.to_owned(),
                detail: String::from(
                    "default compatibility with regex constraint requires the `go` backend",
                ),
                span: Some(span.clone()),
            }),
        }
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

    fn resolve_field_shape(
        &mut self,
        schema_id: &SchemaId,
        scratch_id: &SchemaId,
        span: &SourceSpan,
    ) -> Result<Shape, PureExtractError> {
        let mut seen = BTreeSet::new();
        let mut cur = schema_id.clone();
        while seen.insert(cur.clone()) {
            let next_shape = if let Some(def) = self.schema.definition(&cur) {
                Some(def.shape.clone())
            } else {
                self.try_expand_top_def(scratch_id, &cur, CollapseMode::Standalone)?
                    .map(|exp| exp.shape)
            };
            match next_shape {
                Some(Shape::Ref { target }) => cur = target,
                Some(shape) => return Ok(shape),
                None => {
                    return Err(PureExtractError::UnsupportedDynamic {
                        file: self.file_name.to_owned(),
                        detail: format!("unification with unresolved `{}`", cur.as_str()),
                        span: Some(span.clone()),
                    });
                }
            }
        }
        Err(PureExtractError::UnsupportedDynamic {
            file: self.file_name.to_owned(),
            detail: format!("cyclic field unification at `{}`", schema_id.as_str()),
            span: Some(span.clone()),
        })
    }

    fn unify_shapes_in_ctx(
        &mut self,
        path_id: &SchemaId,
        and_prefix: &str,
        lhs: Shape,
        rhs: Shape,
        span: &SourceSpan,
        depth: usize,
    ) -> Result<Shape, PureExtractError> {
        self.check_deadline()?;
        if depth >= MAX_UNIFY_DEPTH {
            return Err(PureExtractError::UnsupportedDynamic {
                file: self.file_name.to_owned(),
                detail: format!(
                    "unification recursion depth exceeded at `{}`",
                    path_id.as_str()
                ),
                span: Some(span.clone()),
            });
        }
        match (lhs, rhs) {
            (Shape::Struct(left), Shape::Struct(right)) => self
                .unify_struct_shapes(path_id, and_prefix, left, right, span, depth + 1)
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
        depth: usize,
    ) -> Result<StructShape, PureExtractError> {
        self.check_deadline()?;
        left.openness = match (left.openness, right.openness) {
            (StructOpenness::Closed, _) | (_, StructOpenness::Closed) => StructOpenness::Closed,
            (StructOpenness::ClosedWithPattern, _) | (_, StructOpenness::ClosedWithPattern) => {
                StructOpenness::ClosedWithPattern
            }
            (StructOpenness::Open, StructOpenness::Open) => StructOpenness::Open,
        };
        for incoming in right.fields {
            if let Some(existing) = left.fields.iter_mut().find(|f| f.name == incoming.name) {
                self.merge_shared_field(path_id, and_prefix, existing, incoming, span, depth)?;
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
        self.rehome_struct_children(path_id, and_prefix, &mut left);
        Ok(left)
    }

    fn merge_shared_field(
        &mut self,
        path_id: &SchemaId,
        and_prefix: &str,
        existing: &mut kyu_ir::StructField,
        incoming: kyu_ir::StructField,
        span: &SourceSpan,
        depth: usize,
    ) -> Result<(), PureExtractError> {
        self.check_deadline()?;
        let merged_id = SchemaId::new(format!("{}.{}", path_id.as_str(), existing.name));
        let left_scratch =
            SchemaId::new(format!("{and_prefix}lhs.{}.$scratch", merged_id.as_str()));
        let right_scratch =
            SchemaId::new(format!("{and_prefix}rhs.{}.$scratch", merged_id.as_str()));
        let (left_shape, right_shape, mut merged_shape) = if existing.schema_id
            == incoming.schema_id
        {
            let shared_ref = Shape::Ref {
                target: existing.schema_id.clone(),
            };
            let resolved = self
                .resolve_leaf_for_checks(&merged_id, &existing.schema_id)?
                .unwrap_or_else(|| shared_ref.clone());
            (resolved.clone(), resolved, shared_ref)
        } else {
            let left_shape = self.resolve_field_shape(&existing.schema_id, &left_scratch, span)?;
            let right_shape =
                self.resolve_field_shape(&incoming.schema_id, &right_scratch, span)?;
            let merged_shape = self.unify_shapes_in_ctx(
                &merged_id,
                and_prefix,
                left_shape.clone(),
                right_shape.clone(),
                span,
                depth,
            )?;
            (left_shape, right_shape, merged_shape)
        };
        let old_left = existing.schema_id.clone();
        let old_right = incoming.schema_id.clone();
        existing.optional &= incoming.optional;
        existing.required |= incoming.required;
        let lhs_null = if existing.nullable { Nullability::Nullable } else { Nullability::NonNull };
        let rhs_null = if incoming.nullable { Nullability::Nullable } else { Nullability::NonNull };
        existing.nullable = intersect_nullable((&left_shape, lhs_null), (&right_shape, rhs_null));
        if incoming.default_literal.is_some() {
            existing.default_literal = incoming.default_literal;
        }
        if let Some(lit) = existing.default_literal.clone() {
            let nullability =
                if existing.nullable { Nullability::Nullable } else { Nullability::NonNull };
            let check_shape = if existing.schema_id == incoming.schema_id {
                &left_shape
            } else {
                &merged_shape
            };
            if !self.default_still_fits(&merged_id, &lit, check_shape, nullability, span)? {
                existing.default_literal = None;
            }
        }
        if existing.docs.is_empty() {
            existing.docs = incoming.docs;
        }
        existing.attributes.extend(incoming.attributes);
        for old in [&old_left, &old_right, &left_scratch, &right_scratch] {
            if old.as_str().starts_with(and_prefix) && old != &merged_id {
                rewrite_shape_prefix(&mut merged_shape, old.as_str(), merged_id.as_str());
                self.rehome_descendants_and_drop(old, &merged_id);
            }
        }
        let field_attrs = existing.attributes.clone();
        existing.schema_id =
            self.register_child_or_ref(&merged_id, &existing.name, &merged_shape, field_attrs);
        Ok(())
    }

    fn rehome_descendants_and_drop(&mut self, old_root: &SchemaId, new_root: &SchemaId) {
        let old_str = old_root.as_str();
        let new_str = new_root.as_str();
        let dot_prefix = format!("{old_str}.");
        let child_keys: Vec<SchemaId> = self
            .schema
            .definitions
            .keys()
            .filter(|id| id.as_str().starts_with(&dot_prefix))
            .cloned()
            .collect();
        for old_key in child_keys {
            if let Some(mut def) = self.schema.definitions.remove(&old_key) {
                let new_key = rewrite_schema_id(&old_key, old_str, new_str);
                if !self.schema.definitions.contains_key(&new_key) {
                    if def.rust_stem == to_rust_stem(old_key.as_str()) {
                        def.rust_stem = to_rust_stem(new_key.as_str());
                    }
                    def.id = new_key.clone();
                    new_key.as_str().clone_into(&mut def.cue_path);
                    rewrite_shape_prefix(&mut def.shape, old_str, new_str);
                    self.schema.insert_definition(def);
                }
            }
        }
        let _ = self.schema.definitions.remove(old_root);
    }

    fn rehome_subtree(&mut self, old_root: &SchemaId, new_root: &SchemaId) {
        if old_root == new_root {
            return;
        }
        let old_str = old_root.as_str();
        let new_str = new_root.as_str();
        let dot_prefix = format!("{old_str}.");
        let keys: Vec<SchemaId> = self
            .schema
            .definitions
            .keys()
            .filter(|id| *id == old_root || id.as_str().starts_with(&dot_prefix))
            .cloned()
            .collect();
        for old_key in keys {
            if let Some(mut def) = self.schema.definitions.remove(&old_key) {
                let new_key = rewrite_schema_id(&old_key, old_str, new_str);
                if def.rust_stem == to_rust_stem(old_key.as_str()) {
                    def.rust_stem = to_rust_stem(new_key.as_str());
                }
                def.id = new_key.clone();
                new_key.as_str().clone_into(&mut def.cue_path);
                rewrite_shape_prefix(&mut def.shape, old_str, new_str);
                self.schema.insert_definition(def);
            }
        }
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
                self.rehome_subtree(&field.schema_id, &target_id);
                field.schema_id = target_id;
            }
        }
        for (idx, pattern) in st.patterns.iter_mut().enumerate() {
            if pattern.entry_schema.as_str().starts_with(and_prefix) {
                let target_id = pattern_entry_id(path_id, idx);
                self.rehome_subtree(&pattern.entry_schema, &target_id);
                pattern.entry_schema = target_id;
            }
        }
    }
}

fn rewrite_schema_id(id: &SchemaId, old_prefix: &str, new_prefix: &str) -> SchemaId {
    id.as_str().strip_prefix(old_prefix).map_or_else(
        || id.clone(),
        |rest| {
            if rest.is_empty() || rest.starts_with('.') {
                SchemaId::new(format!("{new_prefix}{rest}"))
            } else {
                id.clone()
            }
        },
    )
}

fn rewrite_shape_prefix(shape: &mut Shape, old_prefix: &str, new_prefix: &str) {
    match shape {
        Shape::Struct(st) => {
            for field in &mut st.fields {
                field.schema_id = rewrite_schema_id(&field.schema_id, old_prefix, new_prefix);
            }
            for pattern in &mut st.patterns {
                pattern.entry_schema =
                    rewrite_schema_id(&pattern.entry_schema, old_prefix, new_prefix);
            }
        }
        Shape::List(list) => {
            list.element = rewrite_schema_id(&list.element, old_prefix, new_prefix);
        }
        Shape::Tuple(tuple) => {
            for elem in &mut tuple.elements {
                *elem = rewrite_schema_id(elem, old_prefix, new_prefix);
            }
            if let Some(ref mut tail) = tuple.tail {
                *tail = rewrite_schema_id(tail, old_prefix, new_prefix);
            }
        }
        Shape::Map(map) => {
            map.entry_schema = rewrite_schema_id(&map.entry_schema, old_prefix, new_prefix);
        }
        Shape::Disjunction(disj) => {
            for branch in &mut disj.branches {
                branch.schema_id = rewrite_schema_id(&branch.schema_id, old_prefix, new_prefix);
            }
        }
        Shape::Alias { target, newtype: _ } | Shape::Ref { target } => {
            *target = rewrite_schema_id(target, old_prefix, new_prefix);
        }
        Shape::Constrained { inner, rules: _ } => {
            *inner = rewrite_schema_id(inner, old_prefix, new_prefix);
        }
        Shape::Primitive {
            scalar: _,
            numeric_bounds: _,
            string_rules: _,
        }
        | Shape::Literal { literal: _ }
        | Shape::Any => {}
    }
}
