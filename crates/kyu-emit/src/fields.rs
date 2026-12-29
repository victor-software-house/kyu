//! Struct fields and `serde` tags.

use std::collections::BTreeSet;

use kyu_config::{
    AttrDefault, AttrScope, FieldIndirection, NullableOptional, OpenStructs, RustAttr,
    parse_rust_attributes,
};
use kyu_ir::{
    Definition, DisjunctionForm, Literal, Schema, SchemaId, Shape, StructField, StructOpenness,
    StructShape,
};
use proc_macro2::{Ident, TokenStream};
use quote::quote;

use crate::{
    EmitError,
    defaults::{DefaultEmission, DefaultTarget, emit_literal_default},
    emitter::ModuleEmitter,
    naming::{
        allocate_unique_name, make_field_ident, raw_ident_name, to_pascal_case, to_snake_case,
    },
    rust_syntax::{UsedImport, doc_attr_tokens, parse_type_override, string_type_tokens},
};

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
            if let Some(tokens) =
                self.emit_struct_field(def, variant_prefix, field, None, &mut used_names)?
            {
                fields.push(tokens);
            }
        }
        let empty_vis = quote! {};
        if let Some(extra_field) =
            self.emit_open_or_pattern_field(def, st, variant_prefix, &empty_vis, &mut used_names)?
        {
            fields.push(extra_field);
        }
        Ok(fields)
    }

    pub(crate) fn emit_struct_field(
        &mut self,
        parent: &Definition,
        parent_name: &str,
        field: &StructField,
        field_vis: Option<&TokenStream>,
        used_names: &mut BTreeSet<String>,
    ) -> Result<Option<TokenStream>, EmitError> {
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
        let mut inline_notes = Vec::new();
        let base_ty = match field_attr.type_override.as_deref() {
            Some(raw_ty) => parse_type_override(raw_ty, &parent.cue_path, field.span.as_ref())?,
            None => {
                self.resolve_type_expr(&parent.id, &field.schema_id, &hint, &mut inline_notes)?
            }
        };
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
        let serde_attr = self.build_field_serde_attr(&ctx)?;
        let mut docs_lines = field.docs.clone();
        docs_lines.extend(inline_notes);
        let docs = doc_attr_tokens(
            &docs_lines,
            &format!("`{}` field.", field.name),
            self.config,
        );
        let vis = field_vis.cloned().unwrap_or_default();

        Ok(Some(quote! {
            #docs
            #serde_attr
            #vis #field_ident: #final_ty
        }))
    }

    pub(crate) fn emit_open_or_pattern_field(
        &mut self,
        parent: &Definition,
        st: &StructShape,
        parent_name: &str,
        vis: &TokenStream,
        used_names: &mut BTreeSet<String>,
    ) -> Result<Option<TokenStream>, EmitError> {
        let mut inline_notes = Vec::new();
        let value_ty = if let [single] = st.patterns.as_slice() {
            self.resolve_type_expr(
                &parent.id,
                &single.entry_schema,
                &format!("{parent_name}Entry"),
                &mut inline_notes,
            )?
        } else if !st.patterns.is_empty()
            || (matches!(st.openness, StructOpenness::Open)
                && matches!(self.config.open_structs, OpenStructs::Flatten))
        {
            self.imports.insert(UsedImport::JsonDynamic);
            quote! { JsonValue }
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
        let docs = doc_attr_tokens(
            &inline_notes,
            "Additional keys preserved on round-trip.",
            self.config,
        );
        Ok(Some(quote! {
            #docs
            #serde_attr
            #vis #ident: BTreeMap<#key_ty, #value_ty>
        }))
    }

    fn build_field_serde_attr(
        &mut self,
        ctx: &FieldSerdeContext<'_>,
    ) -> Result<TokenStream, EmitError> {
        if !cfg!(feature = "serde") {
            return Ok(quote! {});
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
            self.push_nullable_serde_parts(ctx, &mut parts)?;
        } else {
            self.push_required_serde_parts(ctx, &mut parts)?;
        }

        if parts.is_empty() {
            Ok(quote! {})
        } else {
            Ok(quote! { #[serde(#(#parts),*)] })
        }
    }

    fn push_nullable_serde_parts(
        &mut self,
        ctx: &FieldSerdeContext<'_>,
        parts: &mut Vec<TokenStream>,
    ) -> Result<(), EmitError> {
        match ctx.field_attr.default_override.as_ref() {
            Some(AttrDefault::TraitDefault) => parts.push(quote! { default }),
            Some(AttrDefault::FunctionPath(path)) => parts.push(quote! { default = #path }),
            None => {
                if self.config.emit_defaults
                    && let Some(ref lit) = ctx.field.default_literal
                {
                    self.push_literal_default_part(ctx, lit, parts)?;
                } else {
                    parts.push(quote! { deserialize_with = "Option::deserialize" });
                }
            }
        }
        Ok(())
    }

    fn push_required_serde_parts(
        &mut self,
        ctx: &FieldSerdeContext<'_>,
        parts: &mut Vec<TokenStream>,
    ) -> Result<(), EmitError> {
        match ctx.field_attr.default_override.as_ref() {
            Some(AttrDefault::TraitDefault) => parts.push(quote! { default }),
            Some(AttrDefault::FunctionPath(path)) => parts.push(quote! { default = #path }),
            None if self.config.emit_defaults => {
                if let Some(ref lit) = ctx.field.default_literal {
                    self.push_literal_default_part(ctx, lit, parts)?;
                } else if ctx.field_attr.type_override.is_none()
                    && self.target_enum_has_default(&ctx.field.schema_id)
                {
                    parts.push(quote! { default });
                }
            }
            None => {}
        }
        Ok(())
    }

    fn push_literal_default_part(
        &mut self,
        ctx: &FieldSerdeContext<'_>,
        lit: &Literal,
        parts: &mut Vec<TokenStream>,
    ) -> Result<(), EmitError> {
        if ctx.field_attr.type_override.is_some() && !matches!(lit, Literal::Null) {
            return Err(EmitError::InvalidOverride {
                path: format!("{}.{}", ctx.parent.cue_path, ctx.field.name),
                detail: String::from(
                    r#"field with `@rust(type = ...)` and a `CUE` default must also set `@rust(default)` or `@rust(default = "fn")`"#,
                ),
                span: ctx.field.span.clone(),
            });
        }
        let (resolved_def, newtype_inner_shape) =
            resolve_default_target(self.schema, &ctx.field.schema_id);
        let target = DefaultTarget {
            field_ctx: ctx,
            resolved_def,
            newtype_inner_shape,
            config: self.config,
        };
        if let Some(emission) = emit_literal_default(
            self.schema,
            lit,
            &target,
            &mut self.imports,
            &mut self.used_default_fns,
        )? {
            match emission {
                DefaultEmission::TraitDefault => parts.push(quote! { default }),
                DefaultEmission::HelperFn { fn_name, fn_tokens } => {
                    parts.push(quote! { default = #fn_name });
                    self.default_fns.push(fn_tokens);
                }
            }
        }
        Ok(())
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
