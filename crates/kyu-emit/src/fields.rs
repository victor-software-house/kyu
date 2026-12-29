//! Struct fields and `serde` tags.

use std::collections::BTreeSet;

use kyu_config::{
    AttrDefault, AttrScope, NullableOptional, OpenStructs, RustAttr, parse_rust_attributes,
};
use kyu_ir::{
    Definition, DisjunctionForm, Literal, SchemaId, Shape, StructField, StructOpenness, StructShape,
};
use proc_macro2::{Ident, TokenStream};
use quote::quote;

use crate::{
    EmitError,
    defaults::{DefaultEmission, DefaultTarget, emit_literal_default},
    emitter::ModuleEmitter,
    naming::{make_field_ident, raw_ident_name, to_pascal_case, to_snake_case},
    rust_syntax::{UsedImport, doc_attr_tokens, parse_type_override, string_type_tokens},
};

impl ModuleEmitter<'_> {
    pub(crate) fn emit_variant_fields(
        &mut self,
        def: &Definition,
        st: &StructShape,
        variant_prefix: &str,
        strip_tag_field: Option<&str>,
    ) -> Result<Vec<TokenStream>, EmitError> {
        let mut fields = Vec::new();
        for field in &st.fields {
            if strip_tag_field.is_some_and(|tag| field.name == tag) {
                continue;
            }
            if let Some((_, tokens)) = self.emit_struct_field(def, variant_prefix, field, None)? {
                fields.push(tokens);
            }
        }
        Ok(fields)
    }

    pub(crate) fn emit_struct_field(
        &mut self,
        parent: &Definition,
        parent_name: &str,
        field: &StructField,
        field_vis: Option<&TokenStream>,
    ) -> Result<Option<(String, TokenStream)>, EmitError> {
        let field_attr = parse_rust_attributes(AttrScope::Field, &field.attributes)?;
        if field_attr.skip {
            return Ok(None);
        }

        let rust_name = field_attr
            .name
            .clone()
            .unwrap_or_else(|| to_snake_case(&field.name));
        let field_ident = make_field_ident(&rust_name, &parent.cue_path, field.span.as_ref())?;
        let hint = format!("{parent_name}{}", to_pascal_case(&field.name));
        let base_ty = match field_attr.type_override.as_deref() {
            Some(raw_ty) => parse_type_override(raw_ty, &parent.cue_path, field.span.as_ref())?,
            None => self.resolve_type_expr(&parent.id, &field.schema_id, &hint)?,
        };
        let boxed_ty = self.wrap_cyclic_expr(
            &parent.id,
            &field.schema_id,
            base_ty,
            field_attr.indirection,
        );
        let final_ty = wrap_optional_nullable(&boxed_ty, field, self.config.nullable_optional);

        let serde_attr =
            self.build_field_serde_attr(parent_name, field, &field_ident, &field_attr, &boxed_ty);
        let docs = doc_attr_tokens(
            &field.docs,
            &format!("`{}` field.", field.name),
            self.config,
        );
        let vis = field_vis.cloned().unwrap_or_default();

        Ok(Some((
            rust_name,
            quote! {
                #docs
                #serde_attr
                #vis #field_ident: #final_ty
            },
        )))
    }

    pub(crate) fn emit_open_or_pattern_field(
        &mut self,
        parent: &Definition,
        st: &StructShape,
        parent_name: &str,
        vis: &TokenStream,
        used_names: &BTreeSet<String>,
    ) -> Result<Option<TokenStream>, EmitError> {
        let value_ty = if let [single] = st.patterns.as_slice() {
            self.resolve_type_expr(
                &parent.id,
                &single.entry_schema,
                &format!("{parent_name}Entry"),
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
        let name = if used_names.contains("extra") { "extra_fields" } else { "extra" };
        let ident = make_field_ident(name, &parent.cue_path, parent.span.as_ref())?;
        let key_ty = string_type_tokens(self.config.string_repr, &mut self.imports);
        let serde_attr = if cfg!(feature = "serde") {
            quote! { #[serde(flatten)] }
        } else {
            quote! {}
        };
        let docs = doc_attr_tokens(&[], "Additional keys preserved on round-trip.", self.config);
        Ok(Some(quote! {
            #docs
            #serde_attr
            #vis #ident: BTreeMap<#key_ty, #value_ty>
        }))
    }

    fn build_field_serde_attr(
        &mut self,
        parent_name: &str,
        field: &StructField,
        ident: &Ident,
        field_attr: &RustAttr,
        inner_ty: &TokenStream,
    ) -> TokenStream {
        if !cfg!(feature = "serde") {
            return quote! {};
        }
        let mut parts = Vec::new();
        let raw_ident = raw_ident_name(ident);
        if raw_ident != field.name {
            let wire = &field.name;
            parts.push(quote! { rename = #wire });
        }
        for aliases in field_attr.aliases.values() {
            for alias in aliases {
                parts.push(quote! { alias = #alias });
            }
        }

        if field.optional {
            parts.push(quote! { default });
            parts.push(quote! { skip_serializing_if = "Option::is_none" });
            if field.nullable
                && matches!(
                    self.config.nullable_optional,
                    NullableOptional::DoubleOption
                )
            {
                parts.push(quote! { deserialize_with = "deserialize_double_option" });
                self.needs_double_option = true;
            }
        } else if field.nullable {
            self.push_nullable_serde_parts(parent_name, field, field_attr, inner_ty, &mut parts);
        } else {
            self.push_required_serde_parts(parent_name, field, field_attr, inner_ty, &mut parts);
        }

        if parts.is_empty() {
            quote! {}
        } else {
            quote! { #[serde(#(#parts),*)] }
        }
    }

    fn push_nullable_serde_parts(
        &mut self,
        parent_name: &str,
        field: &StructField,
        field_attr: &RustAttr,
        inner_ty: &TokenStream,
        parts: &mut Vec<TokenStream>,
    ) {
        match field_attr.default_override.as_ref() {
            Some(AttrDefault::TraitDefault) => parts.push(quote! { default }),
            Some(AttrDefault::FunctionPath(path)) => parts.push(quote! { default = #path }),
            None => {
                if self.config.emit_defaults
                    && let Some(ref lit) = field.default_literal
                {
                    self.push_literal_default_part(parent_name, field, inner_ty, lit, parts);
                } else {
                    parts.push(quote! { deserialize_with = "Option::deserialize" });
                }
            }
        }
    }

    fn push_required_serde_parts(
        &mut self,
        parent_name: &str,
        field: &StructField,
        field_attr: &RustAttr,
        inner_ty: &TokenStream,
        parts: &mut Vec<TokenStream>,
    ) {
        match field_attr.default_override.as_ref() {
            Some(AttrDefault::TraitDefault) => parts.push(quote! { default }),
            Some(AttrDefault::FunctionPath(path)) => parts.push(quote! { default = #path }),
            None if self.config.emit_defaults => {
                if let Some(ref lit) = field.default_literal {
                    self.push_literal_default_part(parent_name, field, inner_ty, lit, parts);
                } else if self.target_enum_has_default(&field.schema_id) {
                    parts.push(quote! { default });
                }
            }
            None => {}
        }
    }

    fn push_literal_default_part(
        &mut self,
        parent_name: &str,
        field: &StructField,
        inner_ty: &TokenStream,
        lit: &Literal,
        parts: &mut Vec<TokenStream>,
    ) {
        let inner_shape = self.schema.definition(&field.schema_id).map(|d| &d.shape);
        let target = DefaultTarget {
            parent_name,
            field_name: &field.name,
            inner_ty,
            inner_shape,
            nullable: field.nullable,
            config: self.config,
        };
        if let Some(emission) = emit_literal_default(lit, &target, &mut self.imports) {
            match emission {
                DefaultEmission::TraitDefault => parts.push(quote! { default }),
                DefaultEmission::HelperFn { fn_name, fn_tokens } => {
                    parts.push(quote! { default = #fn_name });
                    self.default_fns.push(fn_tokens);
                }
            }
        }
    }

    fn target_enum_has_default(&self, schema_id: &SchemaId) -> bool {
        let Some(def) = self.schema.definition(schema_id) else {
            return false;
        };
        match &def.shape {
            Shape::Disjunction(disj) => {
                matches!(
                    disj.form,
                    DisjunctionForm::StringEnum | DisjunctionForm::LiteralEnum
                ) && disj.branches.iter().any(|b| b.is_default)
            }
            Shape::Ref { target } | Shape::Alias { target, newtype: _ } => {
                self.target_enum_has_default(target)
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
            | Shape::Any
            | Shape::Constrained { inner: _, rules: _ } => false,
        }
    }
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
