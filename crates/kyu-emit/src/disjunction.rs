//! Rust enums for `CUE` unions.

pub(crate) mod literal_enum;

use std::collections::BTreeSet;

use kyu_config::{
    AttrScope, ClosedStructs, EnumTagStyle, OpenStructs, RustAttr, parse_rust_attributes,
};
use kyu_ir::{
    Definition, DisjunctionBranch, DisjunctionForm, DisjunctionShape, Literal, Scalar, Schema,
    SchemaId, Shape, StructOpenness, StructShape,
};
use proc_macro2::{Ident, TokenStream};
use quote::quote;

use self::literal_enum::literal_variant_stem;
use crate::{
    EmitError,
    emitter::ModuleEmitter,
    naming::{
        allocate_unique_name, make_type_ident, raw_ident_name, serde_kebab_case, to_pascal_case,
    },
    preset::{EnumDefault, EnumDeriveMode, bok, garde, is_bok, is_garde, is_schemars, schemars},
    rust_syntax::{UsedImport, deprecated_attr_tokens, doc_attr_tokens},
};

/// Shared string enum variant info.
pub(crate) struct StringEnumVariant<'a> {
    pub(crate) branch: &'a DisjunctionBranch,
    pub(crate) wire: String,
    pub(crate) ident_name: String,
    pub(crate) var_ident: Ident,
    pub(crate) aliases: Vec<String>,
}

/// Resolves string enum variants with shared names.
pub(crate) fn resolve_string_enum_variants<'a>(
    def: &Definition,
    disj: &'a DisjunctionShape,
    def_attr: &RustAttr,
) -> Result<Vec<StringEnumVariant<'a>>, EmitError> {
    let mut used_names = BTreeSet::new();
    let mut out = Vec::with_capacity(disj.branches.len());
    for (idx, branch) in disj.branches.iter().enumerate() {
        let wire = if let Some(Literal::String { text }) = &branch.literal {
            text.clone()
        } else {
            format!("variant_{idx}")
        };
        let branch_attr = parse_rust_attributes(AttrScope::Field, &branch.attributes)?;
        let base_name = branch_attr
            .name
            .clone()
            .unwrap_or_else(|| to_pascal_case(&wire));
        let unique_name = allocate_unique_name(&base_name, &mut used_names);
        let var_ident = make_type_ident(&unique_name, &def.cue_path, def.span.as_ref())?;
        let ident_name = raw_ident_name(&var_ident);
        let aliases = collect_variant_aliases(def_attr, &branch_attr, &wire, &unique_name);
        out.push(StringEnumVariant {
            branch,
            wire,
            ident_name,
            var_ident,
            aliases,
        });
    }
    Ok(out)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CaseStyle {
    KebabAll,
    Mixed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum UnknownFields {
    Deny,
    Allow,
}

struct TaggedBranch<'a> {
    branch: &'a DisjunctionBranch,
    branch_def: &'a Definition,
    shape: &'a StructShape,
    tag_lit: String,
    unique_name: String,
    var_ident: Ident,
    aliases: Vec<String>,
}

impl ModuleEmitter<'_> {
    pub(crate) fn emit_disjunction(
        &mut self,
        def: &Definition,
        disj: &DisjunctionShape,
        type_name: &str,
        def_attr: &RustAttr,
        rule_notes: &[String],
    ) -> Result<(), EmitError> {
        match disj.form {
            DisjunctionForm::Nullable => {
                self.emit_nullable_alias(def, disj, type_name, def_attr, rule_notes)
            }
            DisjunctionForm::StringEnum => {
                self.emit_string_enum(def, disj, type_name, def_attr, rule_notes)
            }
            DisjunctionForm::LiteralEnum => {
                self.emit_literal_enum(def, disj, type_name, def_attr, rule_notes)
            }
            DisjunctionForm::TaggedStruct => {
                self.emit_tagged_struct_enum(def, disj, type_name, def_attr, rule_notes)
            }
            DisjunctionForm::Untagged | DisjunctionForm::Mixed => {
                self.emit_untagged_enum(def, disj, type_name, def_attr, rule_notes)
            }
        }
    }

    fn emit_nullable_alias(
        &mut self,
        def: &Definition,
        disj: &DisjunctionShape,
        type_name: &str,
        def_attr: &RustAttr,
        rule_notes: &[String],
    ) -> Result<(), EmitError> {
        let mut docs_lines = def.docs.clone();
        docs_lines.extend(rule_notes.iter().cloned());
        let inner_branch = disj
            .branches
            .iter()
            .find(|branch| !matches!(branch.literal, Some(Literal::Null)))
            .or_else(|| disj.branches.first());
        let inner_ty = if let Some(branch) = inner_branch {
            let ty = self.resolve_type_expr(
                &def.id,
                &branch.schema_id,
                &format!("{type_name}Value"),
                &mut docs_lines,
            )?;
            self.wrap_cyclic_expr(&def.id, &branch.schema_id, ty, None)
        } else {
            self.imports.insert(UsedImport::JsonDynamic);
            quote! { JsonValue }
        };
        let ident = make_type_ident(type_name, &def.cue_path, def.span.as_ref())?;
        let vis = self.item_vis_tokens(def_attr);
        let docs = doc_attr_tokens(
            &docs_lines,
            &format!("Nullable `{}` value.", def.cue_path),
            self.config,
        );
        let deprecated = deprecated_attr_tokens(def.deprecated.as_deref());
        self.declarations.push(quote! {
            #docs
            #deprecated
            #vis type #ident = Option<#inner_ty>;
        });
        Ok(())
    }

    fn emit_string_enum(
        &mut self,
        def: &Definition,
        disj: &DisjunctionShape,
        type_name: &str,
        def_attr: &RustAttr,
        rule_notes: &[String],
    ) -> Result<(), EmitError> {
        let ident = make_type_ident(type_name, &def.cue_path, def.span.as_ref())?;
        let vis = self.item_vis_tokens(def_attr);
        let mut docs_lines = def.docs.clone();
        docs_lines.extend(rule_notes.iter().cloned());
        let docs = doc_attr_tokens(
            &docs_lines,
            &format!("Generated `{}` string enum.", def.cue_path),
            self.config,
        );
        let deprecated = deprecated_attr_tokens(def.deprecated.as_deref());
        let default_derive =
            if self.config.emit_defaults && disj.branches.iter().any(|branch| branch.is_default) {
                EnumDefault::DeriveDefault
            } else {
                EnumDefault::None
            };

        let variants_meta = resolve_string_enum_variants(def, disj, def_attr)?;

        if is_bok(self.config) {
            return self.emit_bok_string_enum(
                def,
                &ident,
                &vis,
                &docs,
                &deprecated,
                def_attr,
                default_derive,
                variants_meta,
            );
        }

        let case_style = if variants_meta
            .iter()
            .all(|v| serde_kebab_case(&v.ident_name) == v.wire)
        {
            CaseStyle::KebabAll
        } else {
            CaseStyle::Mixed
        };
        let derives =
            self.enum_derives(def, def_attr, EnumDeriveMode::CopyDerived, default_derive)?;
        let serde_container =
            if cfg!(feature = "serde") && matches!(case_style, CaseStyle::KebabAll) {
                quote! { #[serde(rename_all = "kebab-case")] }
            } else {
                quote! {}
            };
        let non_exhaustive = self.non_exhaustive_attr(def_attr);

        let mut variant_tokens = Vec::with_capacity(variants_meta.len());
        for variant in variants_meta {
            let fallback_doc = if variant.branch.is_default && self.config.emit_defaults {
                format!(r#"Default variant (`"{}"`)."#, variant.wire)
            } else {
                format!(r#"`"{}"` variant."#, variant.wire)
            };
            let var_docs = doc_attr_tokens(&variant.branch.docs, &fallback_doc, self.config);
            let default_attr = if variant.branch.is_default && self.config.emit_defaults {
                quote! { #[default] }
            } else {
                quote! {}
            };
            let serde_attrs = variant_serde_attrs(
                &variant.wire,
                &variant.ident_name,
                case_style,
                &variant.aliases,
            );
            let var_ident = variant.var_ident;
            variant_tokens.push(quote! {
                #var_docs
                #default_attr
                #serde_attrs
                #var_ident
            });
        }

        self.declarations.push(quote! {
            #docs
            #deprecated
            #derives
            #serde_container
            #non_exhaustive
            #vis enum #ident {
                #(#variant_tokens,)*
            }
        });
        Ok(())
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "string enum helper forwards pre-rendered container tokens and resolved variants"
    )]
    fn emit_bok_string_enum(
        &mut self,
        def: &Definition,
        ident: &Ident,
        vis: &TokenStream,
        docs: &TokenStream,
        deprecated: &TokenStream,
        def_attr: &RustAttr,
        default_derive: EnumDefault,
        variants_meta: Vec<StringEnumVariant<'_>>,
    ) -> Result<(), EmitError> {
        let derives =
            self.enum_derives(def, def_attr, EnumDeriveMode::BokEnumStr, default_derive)?;
        let bok_container = bok::enum_str_container_attr();
        let schemars_style = is_schemars(self.config).then(|| {
            schemars::classify_enum_case(
                variants_meta
                    .iter()
                    .map(|v| (v.ident_name.as_str(), v.wire.as_str())),
            )
        });
        let schemars_container =
            schemars_style.map_or_else(|| quote! {}, schemars::bok_enum_container_attr);
        let non_exhaustive = self.non_exhaustive_attr(def_attr);

        let mut variant_tokens = Vec::with_capacity(variants_meta.len());
        for variant in variants_meta {
            let fallback_doc = if variant.branch.is_default && self.config.emit_defaults {
                format!(r#"Default variant (`"{}"`)."#, variant.wire)
            } else {
                format!(r#"`"{}"` variant."#, variant.wire)
            };
            let var_docs = doc_attr_tokens(&variant.branch.docs, &fallback_doc, self.config);
            let default_attr = if variant.branch.is_default && self.config.emit_defaults {
                quote! { #[default] }
            } else {
                quote! {}
            };
            let bok_attr =
                bok::enum_str_variant_attr(&variant.wire, &variant.ident_name, &variant.aliases);
            let schemars_var = schemars_style.map_or_else(
                || quote! {},
                |style| schemars::bok_enum_variant_attr(&variant.wire, &variant.ident_name, style),
            );
            let var_ident = variant.var_ident;
            variant_tokens.push(quote! {
                #var_docs
                #default_attr
                #bok_attr
                #schemars_var
                #var_ident
            });
        }

        self.declarations.push(quote! {
            #docs
            #deprecated
            #derives
            #bok_container
            #schemars_container
            #non_exhaustive
            #vis enum #ident {
                #(#variant_tokens,)*
            }
        });
        Ok(())
    }

    fn emit_tagged_struct_enum(
        &mut self,
        def: &Definition,
        disj: &DisjunctionShape,
        type_name: &str,
        def_attr: &RustAttr,
        rule_notes: &[String],
    ) -> Result<(), EmitError> {
        let ident = make_type_ident(type_name, &def.cue_path, def.span.as_ref())?;
        let vis = self.item_vis_tokens(def_attr);
        let mut docs_lines = def.docs.clone();
        docs_lines.extend(rule_notes.iter().cloned());
        let docs = doc_attr_tokens(
            &docs_lines,
            &format!("Generated `{}` tagged union.", def.cue_path),
            self.config,
        );
        let deprecated = deprecated_attr_tokens(def.deprecated.as_deref());
        let style = def_attr.enum_style.unwrap_or(EnumTagStyle::Internal);
        let cue_tag_field = disj
            .tag_field
            .as_deref()
            .or(def_attr.tag.as_deref())
            .unwrap_or("type");
        let serde_tag_field = def_attr
            .tag
            .as_deref()
            .or(disj.tag_field.as_deref())
            .unwrap_or("type");
        let content_field = def_attr.content.as_deref().unwrap_or("content");

        let Some((branch_specs, all_closed)) =
            collect_tagged_branches(self.schema, def, disj, def_attr, cue_tag_field)?
        else {
            return self.emit_untagged_enum(def, disj, type_name, def_attr, rule_notes);
        };

        let case_style = if branch_specs
            .iter()
            .all(|spec| serde_kebab_case(&raw_ident_name(&spec.var_ident)) == spec.tag_lit)
        {
            CaseStyle::KebabAll
        } else {
            CaseStyle::Mixed
        };
        let strip_tag = matches!(style, EnumTagStyle::Internal | EnumTagStyle::Adjacent)
            .then_some(cue_tag_field);
        let mut variant_tokens = Vec::with_capacity(branch_specs.len());
        for spec in branch_specs {
            variant_tokens.push(self.emit_tagged_variant(type_name, spec, strip_tag, case_style)?);
        }

        let derives = self.enum_derives(
            def,
            def_attr,
            EnumDeriveMode::OwnedDerived,
            EnumDefault::None,
        )?;
        let unknown = if all_closed && matches!(self.config.closed_structs, ClosedStructs::Deny) {
            UnknownFields::Deny
        } else {
            UnknownFields::Allow
        };
        let serde_attr =
            tagged_serde_attr(style, serde_tag_field, content_field, case_style, unknown);
        let non_exhaustive = self.non_exhaustive_attr(def_attr);
        self.declarations.push(quote! {
            #docs
            #deprecated
            #derives
            #serde_attr
            #non_exhaustive
            #vis enum #ident {
                #(#variant_tokens,)*
            }
        });
        Ok(())
    }

    fn emit_tagged_variant(
        &mut self,
        type_name: &str,
        spec: TaggedBranch<'_>,
        strip_tag: Option<&str>,
        case_style: CaseStyle,
    ) -> Result<TokenStream, EmitError> {
        if matches!(spec.shape.openness, StructOpenness::Open)
            && matches!(self.config.open_structs, OpenStructs::Error)
        {
            return Err(EmitError::open_struct_rejected(spec.branch_def));
        }
        let fields_tokens = self.emit_variant_fields(
            spec.branch_def,
            spec.shape,
            &format!("{type_name}{}", spec.unique_name),
            strip_tag,
        )?;
        let mut docs_lines = if spec.branch.docs.is_empty() {
            spec.branch_def.docs.clone()
        } else {
            spec.branch.docs.clone()
        };
        docs_lines.extend(self.handle_unmapped_rules(spec.branch_def, &spec.branch_def.rules)?);
        let var_docs = doc_attr_tokens(
            &docs_lines,
            &format!(r#"`"{}"` variant."#, spec.tag_lit),
            self.config,
        );
        let ident_name = raw_ident_name(&spec.var_ident);
        let serde_attrs =
            variant_serde_attrs(&spec.tag_lit, &ident_name, case_style, &spec.aliases);
        let var_ident = spec.var_ident;
        if fields_tokens.is_empty() {
            Ok(quote! {
                #var_docs
                #serde_attrs
                #var_ident {}
            })
        } else {
            Ok(quote! {
                #var_docs
                #serde_attrs
                #var_ident {
                    #(#fields_tokens,)*
                }
            })
        }
    }

    fn emit_untagged_enum(
        &mut self,
        def: &Definition,
        disj: &DisjunctionShape,
        type_name: &str,
        def_attr: &RustAttr,
        rule_notes: &[String],
    ) -> Result<(), EmitError> {
        let ident = make_type_ident(type_name, &def.cue_path, def.span.as_ref())?;
        let vis = self.item_vis_tokens(def_attr);
        let mut docs_lines = def.docs.clone();
        docs_lines.extend(rule_notes.iter().cloned());
        let docs = doc_attr_tokens(
            &docs_lines,
            &format!("Generated `{}` untagged union.", def.cue_path),
            self.config,
        );
        let deprecated = deprecated_attr_tokens(def.deprecated.as_deref());
        let mut used_names = BTreeSet::new();
        let mut variant_tokens = Vec::with_capacity(disj.branches.len());

        for (idx, branch) in disj.branches.iter().enumerate() {
            let branch_attr = parse_rust_attributes(AttrScope::Field, &branch.attributes)?;
            let fallback_stem = self.untagged_variant_stem(&branch.schema_id, idx);
            let base_name = branch_attr.name.unwrap_or(fallback_stem);
            let unique_name = allocate_unique_name(&base_name, &mut used_names);
            let var_ident = make_type_ident(&unique_name, &def.cue_path, def.span.as_ref())?;
            let ty_hint = format!("{type_name}{unique_name}");
            let mut var_doc_lines = branch.docs.clone();
            let mut inner_ty =
                self.resolve_type_expr(&def.id, &branch.schema_id, &ty_hint, &mut var_doc_lines)?;
            inner_ty = self.wrap_cyclic_expr(&def.id, &branch.schema_id, inner_ty, None);
            let garde_attr = if is_garde(self.config) {
                let mut unmapped = Vec::new();
                let attr = garde::target_garde_attr(
                    self.schema,
                    self.config,
                    &branch.schema_id,
                    &mut unmapped,
                )?;
                var_doc_lines.extend(self.handle_unmapped_rules(def, &unmapped)?);
                attr
            } else {
                quote! {}
            };
            let var_docs = doc_attr_tokens(
                &var_doc_lines,
                &format!("`{unique_name}` branch."),
                self.config,
            );
            variant_tokens.push(quote! {
                #var_docs
                #var_ident(#garde_attr #inner_ty)
            });
        }

        let derives = self.enum_derives(
            def,
            def_attr,
            EnumDeriveMode::OwnedDerived,
            EnumDefault::None,
        )?;
        let serde_attr = if cfg!(feature = "serde") {
            quote! { #[serde(untagged)] }
        } else {
            quote! {}
        };
        let non_exhaustive = self.non_exhaustive_attr(def_attr);
        self.declarations.push(quote! {
            #docs
            #deprecated
            #derives
            #serde_attr
            #non_exhaustive
            #vis enum #ident {
                #(#variant_tokens,)*
            }
        });
        Ok(())
    }

    fn untagged_variant_stem(&self, schema_id: &SchemaId, idx: usize) -> String {
        if let Some(name) = self.type_names.get(schema_id) {
            return name.clone();
        }
        self.schema.definition(schema_id).map_or_else(
            || format!("Variant{idx}"),
            |def| match &def.shape {
                Shape::Primitive {
                    scalar,
                    numeric_bounds: _,
                    string_rules: _,
                } => String::from(scalar_variant_stem(*scalar)),
                Shape::List(_) => String::from("List"),
                Shape::Map(_) => String::from("Map"),
                Shape::Tuple(_) => String::from("Tuple"),
                Shape::Struct(_) | Shape::Disjunction(_) => format!("Variant{idx}"),
                Shape::Literal { literal } => literal_variant_stem(literal, idx),
                Shape::Ref { target } | Shape::Alias { target, newtype: _ } => {
                    self.untagged_variant_stem(target, idx)
                }
                Shape::Any => String::from("Any"),
                Shape::Constrained { inner, rules: _ } => self.untagged_variant_stem(inner, idx),
            },
        )
    }
}

fn collect_tagged_branches<'a>(
    schema: &'a Schema,
    def: &Definition,
    disj: &'a DisjunctionShape,
    def_attr: &RustAttr,
    tag_field: &str,
) -> Result<Option<(Vec<TaggedBranch<'a>>, bool)>, EmitError> {
    let mut used_names = BTreeSet::new();
    let mut specs = Vec::with_capacity(disj.branches.len());
    let mut all_closed = true;

    for (idx, branch) in disj.branches.iter().enumerate() {
        let branch_def =
            schema
                .definition(&branch.schema_id)
                .ok_or_else(|| EmitError::MissingDefinition {
                    id: branch.schema_id.as_str().to_owned(),
                })?;
        let Shape::Struct(ref shape) = branch_def.shape else {
            return Ok(None);
        };
        if !matches!(shape.openness, StructOpenness::Closed) {
            all_closed = false;
        }
        let tag_lit =
            find_tag_string(schema, shape, tag_field).unwrap_or_else(|| format!("variant_{idx}"));
        let branch_attr = parse_rust_attributes(AttrScope::Field, &branch.attributes)?;
        let base_name = branch_attr
            .name
            .clone()
            .unwrap_or_else(|| to_pascal_case(&tag_lit));
        let unique_name = allocate_unique_name(&base_name, &mut used_names);
        let var_ident = make_type_ident(&unique_name, &def.cue_path, def.span.as_ref())?;
        let aliases = collect_variant_aliases(def_attr, &branch_attr, &tag_lit, &unique_name);
        specs.push(TaggedBranch {
            branch,
            branch_def,
            shape,
            tag_lit,
            unique_name,
            var_ident,
            aliases,
        });
    }

    Ok(Some((specs, all_closed)))
}

fn find_tag_string(schema: &Schema, st: &StructShape, tag_field: &str) -> Option<String> {
    let field = st.fields.iter().find(|f| f.name == tag_field)?;
    let def = schema.definition(&field.schema_id)?;
    if let Shape::Literal {
        literal: Literal::String { text },
    } = &def.shape
    {
        Some(text.clone())
    } else {
        None
    }
}

const fn scalar_variant_stem(scalar: Scalar) -> &'static str {
    match scalar {
        Scalar::Bool => "Bool",
        Scalar::Null => "Null",
        Scalar::String => "String",
        Scalar::Bytes => "Bytes",
        Scalar::Int => "Int",
        Scalar::Uint => "Uint",
        Scalar::Float => "Float",
        Scalar::Number => "Number",
    }
}

fn collect_variant_aliases(
    def_attr: &RustAttr,
    branch_attr: &RustAttr,
    wire: &str,
    variant_name: &str,
) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    let lookup_keys = [wire, variant_name];
    for key in lookup_keys {
        if let Some(list) = def_attr.aliases.get(key) {
            for alias in list {
                if seen.insert(alias.clone()) {
                    out.push(alias.clone());
                }
            }
        }
    }
    for list in branch_attr.aliases.values() {
        for alias in list {
            if seen.insert(alias.clone()) {
                out.push(alias.clone());
            }
        }
    }
    out
}

fn variant_serde_attrs(
    wire: &str,
    variant_name: &str,
    case_style: CaseStyle,
    aliases: &[String],
) -> TokenStream {
    if !cfg!(feature = "serde") {
        return quote! {};
    }
    let mut parts = Vec::new();
    if !matches!(case_style, CaseStyle::KebabAll) && wire != variant_name {
        parts.push(quote! { rename = #wire });
    }
    for alias in aliases {
        parts.push(quote! { alias = #alias });
    }
    if parts.is_empty() {
        quote! {}
    } else {
        quote! { #[serde(#(#parts),*)] }
    }
}

fn tagged_serde_attr(
    style: EnumTagStyle,
    tag_field: &str,
    content_field: &str,
    case_style: CaseStyle,
    unknown_fields: UnknownFields,
) -> TokenStream {
    if !cfg!(feature = "serde") {
        return quote! {};
    }
    let mut parts = Vec::new();
    match style {
        EnumTagStyle::Internal => parts.push(quote! { tag = #tag_field }),
        EnumTagStyle::Adjacent => {
            parts.push(quote! { tag = #tag_field });
            parts.push(quote! { content = #content_field });
        }
        EnumTagStyle::Untagged => parts.push(quote! { untagged }),
        EnumTagStyle::External => {}
    }
    if matches!(case_style, CaseStyle::KebabAll) && !matches!(style, EnumTagStyle::Untagged) {
        parts.push(quote! { rename_all = "kebab-case" });
    }
    if matches!(unknown_fields, UnknownFields::Deny) && !matches!(style, EnumTagStyle::Untagged) {
        parts.push(quote! { deny_unknown_fields });
    }
    if parts.is_empty() {
        quote! {}
    } else {
        quote! { #[serde(#(#parts),*)] }
    }
}
