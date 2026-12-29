//! Struct fields, `serde` tags, `bok` field plans, `garde` rules, and inline
//! validated newtypes.

use std::collections::BTreeSet;

use kyu_config::{
    AttrDefault, AttrScope, FieldIndirection, NullableOptional, OpenStructs, RustAttr,
    parse_rust_attributes,
};
use kyu_ir::{
    ConstraintRule, Definition, DisjunctionForm, Literal, Schema, SchemaId, Shape, StructField,
    StructOpenness, StructShape,
};
use proc_macro2::{Ident, TokenStream};
use quote::quote;

use crate::{
    EmitError,
    defaults::{DefaultEmission, DefaultTarget, emit_literal_default},
    emitter::ModuleEmitter,
    naming::{
        allocate_unique_name, make_field_ident, make_type_ident, raw_ident_name, to_pascal_case,
        to_snake_case,
    },
    preset::{
        bok::{self, BokFieldInput, BokFieldPlan, DefaultHoist},
        garde, is_bok, is_garde, is_newtype_validation,
        newtype::{self, CrossModuleDefault, NewtypeCopy, NewtypeInvariant, NewtypeMeta},
    },
    rust_syntax::{
        TraitCaps, UsedImport, doc_attr_tokens, parse_type_override, string_type_tokens,
    },
};

/// Whether a field belongs to a named struct or an enum struct variant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FieldPosition {
    /// Named struct field (supports `bok` attributes).
    Struct,
    /// Tagged enum struct-variant field (no `bok` attributes).
    EnumVariant,
}

/// Prepared field tokens awaiting optional struct-level `bok` hoist rendering.
pub(crate) struct PreparedField {
    docs: TokenStream,
    serde_attr: TokenStream,
    garde_attr: TokenStream,
    bok_plan: Option<BokFieldPlan>,
    vis: TokenStream,
    ident: Ident,
    ty: TokenStream,
}

impl PreparedField {
    /// Returns the planned `bok` field metadata, if any.
    pub(crate) const fn bok_plan(&self) -> Option<&BokFieldPlan> {
        self.bok_plan.as_ref()
    }

    /// Renders this prepared field into Rust field tokens.
    pub(crate) fn into_tokens(self, hoist: DefaultHoist) -> TokenStream {
        let Self {
            docs,
            serde_attr,
            garde_attr,
            bok_plan,
            vis,
            ident,
            ty,
        } = self;
        let bok_attr =
            bok_plan.map_or_else(|| quote! {}, |plan| bok::render_field_attr(&plan, hoist));
        quote! {
            #docs
            #serde_attr
            #bok_attr
            #garde_attr
            #vis #ident: #ty
        }
    }
}

pub(crate) struct FieldSerdeContext<'a> {
    pub(crate) parent: &'a Definition,
    pub(crate) parent_name: &'a str,
    pub(crate) rust_name: &'a str,
    pub(crate) field: &'a StructField,
    pub(crate) ident: &'a Ident,
    pub(crate) field_attr: &'a RustAttr,
    pub(crate) base_ty: &'a TokenStream,
    pub(crate) field_ty: &'a TokenStream,
    pub(crate) indirection: Option<FieldIndirection>,
}

struct InlineNewtypeResolution {
    base_ty: TokenStream,
    meta: Option<NewtypeMeta>,
}

impl ModuleEmitter<'_> {
    pub(crate) fn emit_variant_fields(
        &mut self,
        def: &Definition,
        st: &StructShape,
        variant_prefix: &str,
        strip_tag_field: Option<&str>,
    ) -> Result<Vec<TokenStream>, EmitError> {
        let mut fields = Vec::new();
        let mut used_names = BTreeSet::new();
        for field in &st.fields {
            if strip_tag_field.is_some_and(|tag| field.name == tag) {
                continue;
            }
            if let Some(prepared) = self.prepare_struct_field(
                def,
                variant_prefix,
                field,
                None,
                FieldPosition::EnumVariant,
                &mut used_names,
            )? {
                fields.push(prepared.into_tokens(DefaultHoist::PerField));
            }
        }
        let empty_vis = quote! {};
        if let Some(extra_field) = self.prepare_open_or_pattern_field(
            def,
            st,
            variant_prefix,
            &empty_vis,
            FieldPosition::EnumVariant,
            &mut used_names,
        )? {
            fields.push(extra_field.into_tokens(DefaultHoist::PerField));
        }
        Ok(fields)
    }

    pub(crate) fn prepare_struct_field(
        &mut self,
        parent: &Definition,
        parent_name: &str,
        field: &StructField,
        field_vis: Option<&TokenStream>,
        position: FieldPosition,
        used_names: &mut BTreeSet<String>,
    ) -> Result<Option<PreparedField>, EmitError> {
        let field_attr = parse_rust_attributes(AttrScope::Field, &field.attributes)?;
        if field_attr.skip {
            return Ok(None);
        }

        let base_rust_name = field_attr
            .name
            .clone()
            .unwrap_or_else(|| to_snake_case(&field.name));
        let rust_name = allocate_unique_name(&base_rust_name, used_names);
        let field_ident = make_field_ident(&rust_name, &parent.cue_path, field.span.as_ref())?;
        let hint = format!("{parent_name}{}", to_pascal_case(&field.name));
        let vis = field_vis.cloned().unwrap_or_default();
        let mut inline_notes = Vec::new();
        let resolved_ty = self.resolve_field_base_expr(
            parent,
            field,
            &field_attr,
            &hint,
            &vis,
            &mut inline_notes,
        )?;
        let base_ty = resolved_ty.base_ty;

        let indirection =
            self.effective_indirection(&parent.id, &field.schema_id, field_attr.indirection);
        let boxed_ty = self.wrap_cyclic_expr(
            &parent.id,
            &field.schema_id,
            base_ty.clone(),
            field_attr.indirection,
        );
        let final_ty = wrap_optional_nullable(&boxed_ty, field, self.config.nullable_optional);

        let ctx = FieldSerdeContext {
            parent,
            parent_name,
            rust_name: &rust_name,
            field,
            ident: &field_ident,
            field_attr: &field_attr,
            base_ty: &base_ty,
            field_ty: &boxed_ty,
            indirection,
        };
        let literal_emission = self
            .compute_literal_default(&ctx, resolved_ty.meta.as_ref().map(|meta| &meta.invariant))?;
        let serde_attr = self.build_field_serde_attr(&ctx, literal_emission.as_ref());
        let (garde_attr, bok_plan) = self.build_field_preset_attrs(
            parent,
            field,
            &field_attr,
            position,
            indirection,
            literal_emission,
            resolved_ty.meta.as_ref().map(|meta| meta.copy),
            &mut inline_notes,
        )?;

        let mut docs_lines = field.docs.clone();
        docs_lines.extend(inline_notes);
        let docs = doc_attr_tokens(
            &docs_lines,
            &format!("`{}` field.", field.name),
            self.config,
        );

        Ok(Some(PreparedField {
            docs,
            serde_attr,
            garde_attr,
            bok_plan,
            vis,
            ident: field_ident,
            ty: final_ty,
        }))
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "field preset planning gathers field IR, attributes, indirection, defaults, and diagnostics"
    )]
    fn build_field_preset_attrs(
        &mut self,
        parent: &Definition,
        field: &StructField,
        field_attr: &RustAttr,
        position: FieldPosition,
        indirection: Option<FieldIndirection>,
        literal_emission: Option<DefaultEmission>,
        validated_newtype: Option<NewtypeCopy>,
        inline_notes: &mut Vec<String>,
    ) -> Result<(TokenStream, Option<BokFieldPlan>), EmitError> {
        let garde_attr = if is_garde(self.config) {
            let mut unmapped = Vec::new();
            let attr = garde::field_garde_attr(
                self.schema,
                self.config,
                field,
                field_attr,
                &mut unmapped,
            )?;
            inline_notes.extend(self.handle_unmapped_rules(parent, &unmapped)?);
            attr
        } else {
            quote! {}
        };

        let bok_plan = if matches!(position, FieldPosition::Struct)
            && is_bok(self.config)
            && let Some(schema_plan) = self.bok_plan
        {
            let (default_expr, is_trait_default) = match literal_emission {
                Some(DefaultEmission::TraitDefault) => (None, true),
                Some(DefaultEmission::HelperFn {
                    body_expr,
                    fn_name: _,
                    fn_tokens: _,
                }) => (Some(body_expr), false),
                None => (None, false),
            };
            let input = BokFieldInput {
                parent_id: &parent.id,
                field,
                field_attr,
                indirection,
                default_expr,
                is_trait_default,
                target_enum_has_default: field_attr.type_override.is_none()
                    && self.target_enum_has_default(&field.schema_id),
                validated_newtype,
            };
            let (plan, nested_target) = bok::plan_struct_field(
                self.schema,
                self.config,
                self.pkg_attr,
                schema_plan,
                &input,
            )?;
            if let Some(target_id) = nested_target {
                bok::record_partial_cross_import(
                    &target_id,
                    &self.current_module_stem,
                    self.root_owners,
                    &self.type_names,
                    &mut self.cross_imports,
                );
            }
            Some(plan)
        } else {
            None
        };

        Ok((garde_attr, bok_plan))
    }

    fn resolve_field_base_expr(
        &mut self,
        parent: &Definition,
        field: &StructField,
        field_attr: &RustAttr,
        hint: &str,
        vis: &TokenStream,
        inline_notes: &mut Vec<String>,
    ) -> Result<InlineNewtypeResolution, EmitError> {
        if let Some(raw_ty) = field_attr.type_override.as_deref() {
            let base_ty = parse_type_override(raw_ty, &parent.cue_path, field.span.as_ref())?;
            Ok(InlineNewtypeResolution {
                base_ty,
                meta: None,
            })
        } else if is_newtype_validation(self.config)
            && !self.type_names.contains_key(&field.schema_id)
            && let Some(synthesized) =
                self.try_emit_inline_validated_newtype(parent, field, hint, vis, inline_notes)?
        {
            Ok(synthesized)
        } else {
            let base_ty =
                self.resolve_type_expr(&parent.id, &field.schema_id, hint, inline_notes)?;
            let meta = self.validated_newtypes.get(&field.schema_id).cloned();
            Ok(InlineNewtypeResolution { base_ty, meta })
        }
    }

    fn try_emit_inline_validated_newtype(
        &mut self,
        parent: &Definition,
        field: &StructField,
        hint: &str,
        vis: &TokenStream,
        inline_notes: &mut Vec<String>,
    ) -> Result<Option<InlineNewtypeResolution>, EmitError> {
        let Some(target_def) = self.schema.definition(&field.schema_id) else {
            return Ok(None);
        };
        let mut newtype_docs = field.docs.clone();
        newtype_docs.extend(self.handle_unmapped_rules(target_def, &target_def.rules)?);

        let maybe = match &target_def.shape {
            Shape::Primitive {
                scalar: _,
                numeric_bounds: _,
                string_rules: _,
            } => {
                let unique = allocate_unique_name(hint, &mut self.used_type_names);
                let emitted = newtype::maybe_emit_newtype(
                    target_def,
                    &target_def.shape,
                    &unique,
                    vis,
                    &newtype_docs,
                    CrossModuleDefault::PrivateOnly,
                    self.config,
                    &mut self.imports,
                )?;
                if emitted.is_none() {
                    self.used_type_names.remove(&unique);
                    self.forward_unmapped_string_regex(parent, target_def, inline_notes)?;
                }
                emitted.map(|nt| (unique, nt))
            }
            Shape::List(list)
                if list.rules.min_len.is_some()
                    || list.rules.max_len.is_some()
                    || list.rules.unique =>
            {
                let elem_ty = self.resolve_type_expr(
                    &target_def.id,
                    &list.element,
                    &format!("{hint}Item"),
                    inline_notes,
                )?;
                let elem_caps = self
                    .trait_caps
                    .get(&list.element)
                    .copied()
                    .unwrap_or(TraitCaps {
                        eq: false,
                        hash: false,
                        default: false,
                    });
                let unique = allocate_unique_name(hint, &mut self.used_type_names);
                let emitted = newtype::emit_validated_list_newtype(
                    target_def,
                    &list.rules,
                    &elem_ty,
                    elem_caps,
                    &unique,
                    vis,
                    &newtype_docs,
                    CrossModuleDefault::PrivateOnly,
                    self.config,
                    &mut self.imports,
                )?;
                if emitted.is_none() {
                    self.used_type_names.remove(&unique);
                }
                emitted.map(|nt| (unique, nt))
            }
            Shape::List(_)
            | Shape::Literal { literal: _ }
            | Shape::Struct(_)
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

        maybe
            .map(|(unique_name, validated)| {
                inline_notes.extend(self.handle_unmapped_rules(parent, &validated.unmapped_rules)?);
                self.declarations.extend(validated.declarations);
                let ident = make_type_ident(&unique_name, &parent.cue_path, field.span.as_ref())?;
                Ok(InlineNewtypeResolution {
                    base_ty: quote! { #ident },
                    meta: Some(validated.meta),
                })
            })
            .transpose()
    }

    fn forward_unmapped_string_regex(
        &mut self,
        parent: &Definition,
        target_def: &Definition,
        inline_notes: &mut Vec<String>,
    ) -> Result<(), EmitError> {
        if let Shape::Primitive {
            scalar: _,
            numeric_bounds: _,
            string_rules: Some(rules),
        } = &target_def.shape
        {
            let mut unmapped = Vec::new();
            for pat in &rules.patterns {
                unmapped.push(ConstraintRule::RawExpr {
                    expr: format!(r#"=~"{pat}" (regex requires validation = "garde")"#),
                });
            }
            for neg in &rules.negated_patterns {
                unmapped.push(ConstraintRule::RawExpr {
                    expr: format!(r#"!~"{neg}" (regex requires validation = "garde")"#),
                });
            }
            inline_notes.extend(self.handle_unmapped_rules(parent, &unmapped)?);
        }
        Ok(())
    }

    pub(crate) fn prepare_open_or_pattern_field(
        &mut self,
        parent: &Definition,
        st: &StructShape,
        parent_name: &str,
        vis: &TokenStream,
        position: FieldPosition,
        used_names: &mut BTreeSet<String>,
    ) -> Result<Option<PreparedField>, EmitError> {
        let mut inline_notes = Vec::new();
        let (value_ty, entry_schema_id) = if let [single] = st.patterns.as_slice() {
            let ty = self.resolve_type_expr(
                &parent.id,
                &single.entry_schema,
                &format!("{parent_name}Entry"),
                &mut inline_notes,
            )?;
            (ty, Some(&single.entry_schema))
        } else if !st.patterns.is_empty()
            || (matches!(st.openness, StructOpenness::Open)
                && matches!(self.config.open_structs, OpenStructs::Flatten))
        {
            self.imports.insert(UsedImport::JsonDynamic);
            (quote! { JsonValue }, None)
        } else {
            return Ok(None);
        };

        self.imports.insert(UsedImport::BTreeMap);
        let base_name = if used_names.contains("extra") { "extra_fields" } else { "extra" };
        let unique_name = allocate_unique_name(base_name, used_names);
        let ident = make_field_ident(&unique_name, &parent.cue_path, parent.span.as_ref())?;
        let key_ty = string_type_tokens(self.config.string_repr, &mut self.imports);
        let serde_attr = if cfg!(feature = "serde") {
            quote! { #[serde(flatten)] }
        } else {
            quote! {}
        };
        let garde_attr = if is_garde(self.config) {
            garde::extra_field_garde_attr(self.schema, entry_schema_id)
        } else {
            quote! {}
        };
        let bok_plan = (matches!(position, FieldPosition::Struct) && is_bok(self.config))
            .then(bok::plan_extra_field);
        let docs = doc_attr_tokens(
            &inline_notes,
            "Additional keys preserved on round-trip.",
            self.config,
        );
        Ok(Some(PreparedField {
            docs,
            serde_attr,
            garde_attr,
            bok_plan,
            vis: vis.clone(),
            ident,
            ty: quote! { BTreeMap<#key_ty, #value_ty> },
        }))
    }

    fn compute_literal_default(
        &mut self,
        ctx: &FieldSerdeContext<'_>,
        validated_newtype: Option<&NewtypeInvariant>,
    ) -> Result<Option<DefaultEmission>, EmitError> {
        let Some(lit) = ctx.field.default_literal.as_ref().filter(|_| {
            !ctx.field.optional
                && ctx.field_attr.default_override.is_none()
                && self.config.emit_defaults
        }) else {
            return Ok(None);
        };
        if ctx.field_attr.type_override.is_some() && !matches!(lit, Literal::Null) {
            Err(EmitError::InvalidOverride {
                path: format!("{}.{}", ctx.parent.cue_path, ctx.field.name),
                detail: String::from(
                    r#"field with `@rust(type = ...)` and a `CUE` default must also set `@rust(default)` or `@rust(default = "fn")`"#,
                ),
                span: ctx.field.span.clone(),
            })
        } else {
            let (resolved_def, newtype_inner_shape) =
                resolve_default_target(self.schema, &ctx.field.schema_id);
            let cross_module_validated_newtype = if validated_newtype.is_some()
                && self
                    .root_owners
                    .get(&ctx.field.schema_id)
                    .is_some_and(|owner| owner != &self.current_module_stem)
            {
                CrossModuleDefault::SuperDefaultCtor
            } else {
                CrossModuleDefault::PrivateOnly
            };
            let target = DefaultTarget {
                field_ctx: ctx,
                resolved_def,
                newtype_inner_shape,
                validated_newtype,
                cross_module_validated_newtype,
                config: self.config,
            };
            emit_literal_default(
                self.schema,
                lit,
                &target,
                &mut self.imports,
                &mut self.used_default_fns,
            )
        }
    }

    fn build_field_serde_attr(
        &mut self,
        ctx: &FieldSerdeContext<'_>,
        literal_emission: Option<&DefaultEmission>,
    ) -> TokenStream {
        if !cfg!(feature = "serde") {
            return quote! {};
        }
        let mut parts = Vec::new();
        let raw_ident = raw_ident_name(ctx.ident);
        if raw_ident != ctx.field.name {
            let wire = &ctx.field.name;
            parts.push(quote! { rename = #wire });
        }
        for aliases in ctx.field_attr.aliases.values() {
            for alias in aliases {
                parts.push(quote! { alias = #alias });
            }
        }

        if ctx.field.optional {
            match ctx.field_attr.default_override.as_ref() {
                Some(AttrDefault::FunctionPath(path)) => parts.push(quote! { default = #path }),
                Some(AttrDefault::TraitDefault) | None => parts.push(quote! { default }),
            }
            parts.push(quote! { skip_serializing_if = "Option::is_none" });
            if ctx.field.nullable
                && matches!(
                    self.config.nullable_optional,
                    NullableOptional::DoubleOption
                )
            {
                parts.push(quote! { deserialize_with = "deserialize_double_option" });
                self.needs_double_option = true;
            }
        } else if ctx.field.nullable {
            self.push_nullable_serde_parts(ctx, literal_emission, &mut parts);
        } else {
            self.push_required_serde_parts(ctx, literal_emission, &mut parts);
        }

        if parts.is_empty() {
            quote! {}
        } else {
            quote! { #[serde(#(#parts),*)] }
        }
    }

    fn push_nullable_serde_parts(
        &mut self,
        ctx: &FieldSerdeContext<'_>,
        literal_emission: Option<&DefaultEmission>,
        parts: &mut Vec<TokenStream>,
    ) {
        match ctx.field_attr.default_override.as_ref() {
            Some(AttrDefault::TraitDefault) => parts.push(quote! { default }),
            Some(AttrDefault::FunctionPath(path)) => parts.push(quote! { default = #path }),
            None => match literal_emission {
                Some(DefaultEmission::TraitDefault) => parts.push(quote! { default }),
                Some(DefaultEmission::HelperFn {
                    fn_name,
                    fn_tokens,
                    body_expr: _,
                }) => {
                    parts.push(quote! { default = #fn_name });
                    self.default_fns.push(fn_tokens.clone());
                }
                None => parts.push(quote! { deserialize_with = "Option::deserialize" }),
            },
        }
    }

    fn push_required_serde_parts(
        &mut self,
        ctx: &FieldSerdeContext<'_>,
        literal_emission: Option<&DefaultEmission>,
        parts: &mut Vec<TokenStream>,
    ) {
        match ctx.field_attr.default_override.as_ref() {
            Some(AttrDefault::TraitDefault) => parts.push(quote! { default }),
            Some(AttrDefault::FunctionPath(path)) => parts.push(quote! { default = #path }),
            None if self.config.emit_defaults => match literal_emission {
                Some(DefaultEmission::TraitDefault) => parts.push(quote! { default }),
                Some(DefaultEmission::HelperFn {
                    fn_name,
                    fn_tokens,
                    body_expr: _,
                }) => {
                    parts.push(quote! { default = #fn_name });
                    self.default_fns.push(fn_tokens.clone());
                }
                None if ctx.field_attr.type_override.is_none()
                    && self.target_enum_has_default(&ctx.field.schema_id) =>
                {
                    parts.push(quote! { default });
                }
                None => {}
            },
            None => {}
        }
    }

    fn target_enum_has_default(&self, schema_id: &SchemaId) -> bool {
        matches!(
            resolve_default_target(self.schema, schema_id),
            (Some(def), None)
                if matches!(
                    &def.shape,
                    Shape::Disjunction(disj)
                        if matches!(
                            disj.form,
                            DisjunctionForm::StringEnum | DisjunctionForm::LiteralEnum
                        ) && disj.branches.iter().any(|b| b.is_default)
                )
        )
    }
}

pub(crate) fn resolve_default_target<'a>(
    schema: &'a Schema,
    start: &SchemaId,
) -> (Option<&'a Definition>, Option<&'a Shape>) {
    let mut visited = BTreeSet::new();
    let mut current = start;
    while visited.insert(current.clone()) {
        let Some(def) = schema.definition(current) else {
            return (None, None);
        };
        let attr_newtype = parse_rust_attributes(AttrScope::Definition, &def.attributes)
            .is_ok_and(|attr| attr.newtype);
        match &def.shape {
            Shape::Alias { target, newtype } if *newtype || attr_newtype => {
                let (inner_def, inner_newtype) = resolve_default_target(schema, target);
                return (
                    Some(def),
                    inner_newtype.or_else(|| inner_def.map(|d| &d.shape)),
                );
            }
            Shape::Ref { target }
            | Shape::Constrained {
                inner: target,
                rules: _,
            } if attr_newtype => {
                let (inner_def, inner_newtype) = resolve_default_target(schema, target);
                return (
                    Some(def),
                    inner_newtype.or_else(|| inner_def.map(|d| &d.shape)),
                );
            }
            Shape::Ref { target }
            | Shape::Alias {
                target,
                newtype: false,
            }
            | Shape::Constrained {
                inner: target,
                rules: _,
            } => {
                current = target;
            }
            Shape::Primitive {
                scalar: _,
                numeric_bounds: _,
                string_rules: _,
            }
            | Shape::Literal { literal: _ }
            | Shape::Struct(_)
            | Shape::List(_)
            | Shape::Tuple(_)
            | Shape::Map(_)
            | Shape::Disjunction(_)
            | Shape::Alias {
                target: _,
                newtype: _,
            }
            | Shape::Any => {
                return (Some(def), attr_newtype.then_some(&def.shape));
            }
        }
    }
    (None, None)
}

fn wrap_optional_nullable(
    ty: &TokenStream,
    field: &StructField,
    mode: NullableOptional,
) -> TokenStream {
    match (field.optional, field.nullable, mode) {
        (true, true, NullableOptional::DoubleOption) => quote! { Option<Option<#ty>> },
        (true, _, _) | (false, true, _) => quote! { Option<#ty> },
        (false, false, _) => ty.clone(),
    }
}
