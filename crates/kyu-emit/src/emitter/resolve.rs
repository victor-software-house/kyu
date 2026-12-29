//! Type lookup, cycle wraps, and root names.

use std::collections::{BTreeMap, BTreeSet};

use kyu_config::{
    AttrScope, FieldIndirection, RecursiveMode, RustAttr, UnsupportedRule, parse_rust_attributes,
};
use kyu_ir::{
    ConstraintRule, Definition, DiagnosticEntry, DiagnosticSeverity, Literal, NumericBounds,
    Scalar, Schema, SchemaId, Shape,
};
use proc_macro2::TokenStream;
use quote::quote;

use super::{ModuleEmitter, RESERVED_TYPE_NAMES};
use crate::{
    EmitError,
    naming::{allocate_unique_name, make_type_ident, to_pascal_case},
    rust_syntax::{
        UsedImport, bytes_type_tokens, choose_int_name, list_type_tokens, scalar_ident,
        string_type_tokens,
    },
};

impl ModuleEmitter<'_> {
    pub(crate) fn resolve_type_expr(
        &mut self,
        parent_id: &SchemaId,
        target_id: &SchemaId,
        hint_name: &str,
        inline_notes: &mut Vec<String>,
    ) -> Result<TokenStream, EmitError> {
        let def =
            self.schema
                .definition(target_id)
                .ok_or_else(|| EmitError::MissingDefinition {
                    id: target_id.as_str().to_owned(),
                })?;
        if parse_rust_attributes(AttrScope::Definition, &def.attributes)?.skip {
            return Err(EmitError::InvalidOverride {
                path: def.cue_path.clone(),
                detail: format!(
                    "definition `{}` is marked `@rust(skip)` and cannot be referenced without `@rust(type = ...)`",
                    def.cue_path
                ),
                span: def.span.clone(),
            });
        }

        if let Some(name) = self.type_names.get(target_id).cloned() {
            if let Some(owner) = self.root_owners.get(target_id)
                && *owner != self.current_module_stem
            {
                self.cross_imports
                    .entry(owner.clone())
                    .or_default()
                    .insert(name.clone());
            } else if !self.emitted_ids.contains(target_id) && target_id != parent_id {
                let _ = self.emit_definition(target_id, Some(&name))?;
            }
            let ident = make_type_ident(&name, target_id.as_str(), None)?;
            return Ok(quote! { #ident });
        }

        if matches!(def.shape, Shape::Struct(_) | Shape::Disjunction(_)) {
            let name = self
                .emit_definition(target_id, Some(hint_name))?
                .unwrap_or_else(|| to_pascal_case(hint_name));
            let ident = make_type_ident(&name, &def.cue_path, def.span.as_ref())?;
            Ok(quote! { #ident })
        } else {
            inline_notes.extend(self.handle_unmapped_rules(def, &def.rules)?);
            self.shape_to_type_expr(target_id, &def.shape, hint_name, inline_notes)
        }
    }

    pub(super) fn shape_to_type_expr(
        &mut self,
        owner_id: &SchemaId,
        shape: &Shape,
        hint_name: &str,
        inline_notes: &mut Vec<String>,
    ) -> Result<TokenStream, EmitError> {
        match shape {
            Shape::Primitive {
                scalar,
                numeric_bounds,
                string_rules: _,
            } => Ok(self.primitive_type_tokens(*scalar, numeric_bounds.as_ref())),
            Shape::Literal { literal } => Ok(self.literal_type_tokens(literal)),
            Shape::List(list) => {
                let elem = self.resolve_type_expr(
                    owner_id,
                    &list.element,
                    &format!("{hint_name}Item"),
                    inline_notes,
                )?;
                Ok(list_type_tokens(&elem, self.config.list_repr))
            }
            Shape::Map(map) => {
                self.imports.insert(UsedImport::BTreeMap);
                let key = string_type_tokens(self.config.string_repr, &mut self.imports);
                let val = self.resolve_type_expr(
                    owner_id,
                    &map.entry_schema,
                    &format!("{hint_name}Entry"),
                    inline_notes,
                )?;
                Ok(quote! { BTreeMap<#key, #val> })
            }
            Shape::Tuple(tuple) => {
                if tuple.tail.is_some() {
                    self.imports.insert(UsedImport::JsonDynamic);
                    Ok(list_type_tokens(
                        &quote! { JsonValue },
                        self.config.list_repr,
                    ))
                } else {
                    let mut elems = Vec::with_capacity(tuple.elements.len());
                    for (idx, elem_id) in tuple.elements.iter().enumerate() {
                        let elem_ty = self.resolve_type_expr(
                            owner_id,
                            elem_id,
                            &format!("{hint_name}Elem{idx}"),
                            inline_notes,
                        )?;
                        elems.push(self.wrap_cyclic_expr(owner_id, elem_id, elem_ty, None));
                    }
                    Ok(quote! { (#(#elems,)*) })
                }
            }
            Shape::Ref { target } | Shape::Alias { target, newtype: _ } => {
                self.resolve_type_expr(owner_id, target, hint_name, inline_notes)
            }
            Shape::Constrained { inner, rules } => {
                if let Some(def) = self.schema.definition(owner_id) {
                    inline_notes.extend(self.handle_unmapped_rules(def, rules)?);
                }
                self.resolve_type_expr(owner_id, inner, hint_name, inline_notes)
            }
            Shape::Any => {
                self.imports.insert(UsedImport::JsonDynamic);
                Ok(quote! { JsonValue })
            }
            Shape::Struct(_) | Shape::Disjunction(_) => {
                let name = self
                    .emit_definition(owner_id, Some(hint_name))?
                    .unwrap_or_else(|| to_pascal_case(hint_name));
                let ident = make_type_ident(&name, owner_id.as_str(), None)?;
                Ok(quote! { #ident })
            }
        }
    }

    fn primitive_type_tokens(
        &mut self,
        scalar: Scalar,
        bounds: Option<&NumericBounds>,
    ) -> TokenStream {
        match scalar {
            Scalar::Null => quote! { () },
            Scalar::Bool => quote! { bool },
            Scalar::Int | Scalar::Uint => {
                let ident = scalar_ident(choose_int_name(scalar, bounds, self.config.int_default));
                quote! { #ident }
            }
            Scalar::Float | Scalar::Number => quote! { f64 },
            Scalar::String => string_type_tokens(self.config.string_repr, &mut self.imports),
            Scalar::Bytes => bytes_type_tokens(self.config.bytes_repr),
        }
    }

    fn literal_type_tokens(&mut self, literal: &Literal) -> TokenStream {
        match literal {
            Literal::Null => quote! { () },
            Literal::Bool { flag: _ } => quote! { bool },
            Literal::Int { number: _ } => {
                let ident =
                    scalar_ident(choose_int_name(Scalar::Int, None, self.config.int_default));
                quote! { #ident }
            }
            Literal::Uint { number: _ } => {
                let ident =
                    scalar_ident(choose_int_name(Scalar::Uint, None, self.config.int_default));
                quote! { #ident }
            }
            Literal::Float { decimal: _ } => quote! { f64 },
            Literal::String { text: _ } => {
                string_type_tokens(self.config.string_repr, &mut self.imports)
            }
            Literal::Bytes { bytes: _ } => bytes_type_tokens(self.config.bytes_repr),
        }
    }

    pub(crate) fn effective_indirection(
        &self,
        from: &SchemaId,
        to: &SchemaId,
        explicit: Option<FieldIndirection>,
    ) -> Option<FieldIndirection> {
        match explicit {
            Some(FieldIndirection::Box) => Some(FieldIndirection::Box),
            Some(FieldIndirection::Arc) => Some(FieldIndirection::Arc),
            None if self.cycles.is_cyclic_edge(from, to) => match self.config.recursive {
                RecursiveMode::Box => Some(FieldIndirection::Box),
                RecursiveMode::Arc => Some(FieldIndirection::Arc),
                RecursiveMode::Error => None,
            },
            None => None,
        }
    }

    pub(crate) fn wrap_cyclic_expr(
        &mut self,
        from: &SchemaId,
        to: &SchemaId,
        ty: TokenStream,
        explicit: Option<FieldIndirection>,
    ) -> TokenStream {
        match self.effective_indirection(from, to, explicit) {
            Some(FieldIndirection::Box) => quote! { Box<#ty> },
            Some(FieldIndirection::Arc) => {
                self.imports.insert(UsedImport::Arc);
                quote! { Arc<#ty> }
            }
            None => ty,
        }
    }

    pub(crate) fn handle_unmapped_rules(
        &mut self,
        def: &Definition,
        rules: &[ConstraintRule],
    ) -> Result<Vec<String>, EmitError> {
        let mut doc_notes = Vec::new();
        for rule in rules {
            let rendered = format_constraint_rule(rule);
            match self.config.unsupported_rule {
                UnsupportedRule::Error => {
                    return Err(EmitError::unsupported_rule(def, &rendered));
                }
                UnsupportedRule::Warn => {
                    self.diagnostics.push(DiagnosticEntry {
                        code: String::from("kyu.emit.unsupported_rule"),
                        severity: DiagnosticSeverity::Warning,
                        message: format!("unmapped `CUE` rule `{rendered}` on `{}`", def.cue_path),
                        span: def.span.clone(),
                        hint: Some(String::from(
                            r#"set `unsupported_rule = "comment"` to document unmapped rules in rustdoc"#,
                        )),
                    });
                }
                UnsupportedRule::Comment => {
                    doc_notes.push(format!("Unmapped `CUE` rule: `{rendered}`."));
                }
            }
        }
        Ok(doc_notes)
    }

    pub(super) fn resolve_def_name(
        &mut self,
        def: &Definition,
        def_attr: &RustAttr,
        hint_name: Option<&str>,
    ) -> String {
        if let Some(existing) = self.type_names.get(&def.id) {
            return existing.clone();
        }
        let base = def_attr
            .name
            .clone()
            .or_else(|| hint_name.map(ToOwned::to_owned))
            .unwrap_or_else(|| to_pascal_case(&def.rust_stem));
        let unique = allocate_unique_name(&base, &mut self.used_type_names);
        self.type_names.insert(def.id.clone(), unique.clone());
        unique
    }
}

pub(crate) fn format_constraint_rule(rule: &ConstraintRule) -> String {
    match rule {
        ConstraintRule::MinFields { count } => format!("struct.MinFields({count})"),
        ConstraintRule::MaxFields { count } => format!("struct.MaxFields({count})"),
        ConstraintRule::RawExpr { expr } => expr.clone(),
    }
}

pub(super) fn parse_package_attrs(schema: &Schema) -> Result<RustAttr, EmitError> {
    let Some(pkg) = schema.packages.first() else {
        return Ok(RustAttr::default());
    };
    parse_rust_attributes(AttrScope::Package, &pkg.attributes).map_err(EmitError::from)
}

pub(super) fn preassign_root_names(
    schema: &Schema,
) -> Result<(BTreeMap<SchemaId, String>, BTreeSet<String>), EmitError> {
    let mut map = BTreeMap::new();
    let mut used: BTreeSet<String> = RESERVED_TYPE_NAMES
        .iter()
        .map(|name| (*name).to_owned())
        .collect();
    for root_id in &schema.roots {
        let Some(def) = schema.definition(root_id) else {
            continue;
        };
        let def_attr = parse_rust_attributes(AttrScope::Definition, &def.attributes)?;
        let base = def_attr
            .name
            .unwrap_or_else(|| to_pascal_case(&def.rust_stem));
        let unique = allocate_unique_name(&base, &mut used);
        map.insert(root_id.clone(), unique);
    }
    Ok((map, used))
}
