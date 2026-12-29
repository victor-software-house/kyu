//! Core Rust 2024 module emitter for structs, aliases, and layouts.

use std::collections::{BTreeMap, BTreeSet};

use kyu_config::{
    AttrScope, ClosedStructs, Config, FieldIndirection, OpenStructs, RecursiveMode, RustAttr,
    UnsupportedRule, Visibility, parse_rust_attributes,
};
use kyu_ir::{
    ConstraintRule, Definition, DiagnosticEntry, DiagnosticSeverity, Literal, Scalar, Schema,
    SchemaId, Shape, StructOpenness, StructShape,
};
use proc_macro2::TokenStream;
use quote::quote;

use crate::{
    EmitError, EmitOutput, EmittedModule,
    cycles::CycleSet,
    layout::{partition_roots, render_mod_index, render_module},
    naming::{allocate_unique_name, make_type_ident, to_pascal_case},
    rust_syntax::{
        ModuleScope, TraitCaps, UsedImport, bytes_type_tokens, choose_int_name, compute_trait_caps,
        deprecated_attr_tokens, doc_attr_tokens, list_type_tokens, parse_derive_path, scalar_ident,
        scoped_vis_tokens, string_type_tokens,
    },
};

const RESERVED_TYPE_NAMES: &[&str] = &[
    "Arc",
    "BTreeMap",
    "Box",
    "Clone",
    "Copy",
    "Debug",
    "Default",
    "Deserialize",
    "Eq",
    "Err",
    "Hash",
    "JsonValue",
    "None",
    "Ok",
    "Option",
    "PartialEq",
    "Result",
    "Serialize",
    "Some",
    "String",
    "Vec",
];

/// Emits one or more Rust modules for `schema` according to `config.layout`.
pub(crate) fn emit_all(schema: &Schema, config: &Config) -> Result<EmitOutput, EmitError> {
    let cycles = CycleSet::analyze(schema, config.recursive)?;
    let trait_caps = compute_trait_caps(schema, config);
    let pkg_attr = parse_package_attrs(schema)?;
    let (type_names, initial_used) = preassign_root_names(schema)?;
    let mut diagnostics = Vec::new();

    let groups = partition_roots(schema, config.layout);
    let mut root_owners = BTreeMap::new();
    for (file_name, roots) in &groups {
        let stem = file_name.strip_suffix(".rs").unwrap_or(file_name);
        for root_id in roots {
            root_owners.insert(root_id.clone(), stem.to_owned());
        }
    }

    let module_scope =
        if groups.len() > 1 { ModuleScope::MultiFile } else { ModuleScope::SingleFile };
    let mut modules = Vec::with_capacity(groups.len() + 1);
    for (file_name, roots) in groups {
        let current_stem = file_name
            .strip_suffix(".rs")
            .unwrap_or(&file_name)
            .to_owned();
        let mut used_default_fns = BTreeSet::new();
        used_default_fns.insert(String::from("deserialize_double_option"));
        let mut emitter = ModuleEmitter {
            schema,
            config,
            pkg_attr: &pkg_attr,
            cycles: &cycles,
            trait_caps: &trait_caps,
            root_owners: &root_owners,
            current_module_stem: current_stem,
            module_scope,
            type_names: type_names.clone(),
            used_type_names: initial_used.clone(),
            used_default_fns,
            emitted_ids: BTreeSet::new(),
            imports: BTreeSet::new(),
            cross_imports: BTreeMap::new(),
            declarations: Vec::new(),
            default_fns: Vec::new(),
            needs_double_option: false,
            diagnostics: Vec::new(),
        };
        for root_id in roots {
            emitter.emit_definition(&root_id, None)?;
        }
        if emitter.needs_double_option {
            emitter.imports.insert(UsedImport::Serde);
            emitter.default_fns.push(quote! {
                fn deserialize_double_option<'de, T, D>(
                    deserializer: D,
                ) -> Result<Option<Option<T>>, D::Error>
                where
                    T: Deserialize<'de>,
                    D: serde::Deserializer<'de>,
                {
                    Deserialize::deserialize(deserializer).map(Some)
                }
            });
        }
        diagnostics.extend(emitter.diagnostics);
        let source = render_module(
            config,
            &emitter.imports,
            &emitter.cross_imports,
            &emitter.declarations,
            &emitter.default_fns,
        )?;
        modules.push(EmittedModule {
            path: file_name,
            source,
        });
    }

    if modules.len() > 1 {
        let mod_rs = render_mod_index(config, &modules)?;
        modules.push(EmittedModule {
            path: String::from("mod.rs"),
            source: mod_rs,
        });
    }

    Ok(EmitOutput {
        modules,
        diagnostics,
    })
}

/// Derive profile for an emitted Rust enum.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EnumDeriveMode {
    /// Unit enum with `Copy` and `#[derive(Serialize, Deserialize)]`.
    CopyDerived,
    /// Unit enum with `Copy` and hand-emitted `Serialize`/`Deserialize`.
    CopyCustomCodec,
    /// Data-carrying enum with `#[derive(Serialize, Deserialize)]`.
    OwnedDerived,
}

/// Whether an emitted Rust enum derives `Default`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EnumDefault {
    /// Do not derive `Default`.
    None,
    /// Derive `Default` alongside `#[default]` on the marked variant.
    DeriveDefault,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AliasForm {
    TypeAlias,
    Newtype,
}

/// Stateful emitter for a single Rust `.rs` output module.
pub(crate) struct ModuleEmitter<'a> {
    pub(crate) schema: &'a Schema,
    pub(crate) config: &'a Config,
    pub(crate) pkg_attr: &'a RustAttr,
    pub(crate) cycles: &'a CycleSet,
    pub(crate) trait_caps: &'a BTreeMap<SchemaId, TraitCaps>,
    pub(crate) root_owners: &'a BTreeMap<SchemaId, String>,
    pub(crate) current_module_stem: String,
    pub(crate) module_scope: ModuleScope,
    pub(crate) type_names: BTreeMap<SchemaId, String>,
    pub(crate) used_type_names: BTreeSet<String>,
    pub(crate) used_default_fns: BTreeSet<String>,
    pub(crate) emitted_ids: BTreeSet<SchemaId>,
    pub(crate) imports: BTreeSet<UsedImport>,
    pub(crate) cross_imports: BTreeMap<String, BTreeSet<String>>,
    pub(crate) declarations: Vec<TokenStream>,
    pub(crate) default_fns: Vec<TokenStream>,
    pub(crate) needs_double_option: bool,
    pub(crate) diagnostics: Vec<DiagnosticEntry>,
}

impl ModuleEmitter<'_> {
    pub(crate) fn effective_vis(&self, def_attr: &RustAttr) -> Visibility {
        def_attr
            .vis
            .or(self.pkg_attr.vis)
            .unwrap_or(self.config.vis)
    }

    pub(crate) fn item_vis_tokens(&self, def_attr: &RustAttr) -> TokenStream {
        scoped_vis_tokens(self.effective_vis(def_attr), self.module_scope)
    }

    pub(crate) fn non_exhaustive_attr(&self, def_attr: &RustAttr) -> TokenStream {
        if self.config.non_exhaustive || def_attr.non_exhaustive {
            quote! { #[non_exhaustive] }
        } else {
            quote! {}
        }
    }

    pub(crate) fn emit_definition(
        &mut self,
        id: &SchemaId,
        hint_name: Option<&str>,
    ) -> Result<Option<String>, EmitError> {
        let def = self
            .schema
            .definition(id)
            .ok_or_else(|| EmitError::MissingDefinition {
                id: id.as_str().to_owned(),
            })?;
        let def_attr = parse_rust_attributes(AttrScope::Definition, &def.attributes)?;
        if def_attr.skip {
            return Ok(None);
        }
        let type_name = self.resolve_def_name(def, &def_attr, hint_name);
        if self.emitted_ids.insert(id.clone()) {
            self.emit_definition_body(def, &type_name, &def_attr)?;
        }
        Ok(Some(type_name))
    }

    fn emit_definition_body(
        &mut self,
        def: &Definition,
        type_name: &str,
        def_attr: &RustAttr,
    ) -> Result<(), EmitError> {
        let rule_notes = self.handle_unmapped_rules(def, &def.rules)?;

        match &def.shape {
            Shape::Struct(st) => {
                self.emit_struct(def, st, type_name, def_attr, &rule_notes)?;
            }
            Shape::Disjunction(disj) => {
                self.emit_disjunction(def, disj, type_name, def_attr, &rule_notes)?;
            }
            Shape::Alias { target, newtype } => {
                let mut notes = rule_notes;
                let inner_ty = self.resolve_type_expr(
                    &def.id,
                    target,
                    &format!("{type_name}Inner"),
                    &mut notes,
                )?;
                let form = if *newtype || def_attr.newtype {
                    AliasForm::Newtype
                } else {
                    AliasForm::TypeAlias
                };
                self.emit_alias_or_newtype(def, type_name, def_attr, &inner_ty, form, &notes)?;
            }
            Shape::Constrained { inner, rules } => {
                let mut notes = rule_notes;
                notes.extend(self.handle_unmapped_rules(def, rules)?);
                let inner_ty = self.resolve_type_expr(
                    &def.id,
                    inner,
                    &format!("{type_name}Inner"),
                    &mut notes,
                )?;
                let form = if def_attr.newtype { AliasForm::Newtype } else { AliasForm::TypeAlias };
                self.emit_alias_or_newtype(def, type_name, def_attr, &inner_ty, form, &notes)?;
            }
            Shape::Primitive {
                scalar: _,
                numeric_bounds: _,
                string_rules: _,
            }
            | Shape::Literal { literal: _ }
            | Shape::List(_)
            | Shape::Tuple(_)
            | Shape::Map(_)
            | Shape::Ref { target: _ }
            | Shape::Any => {
                let mut notes = rule_notes;
                let inner_ty = self.shape_to_type_expr(
                    &def.id,
                    &def.shape,
                    &format!("{type_name}Inner"),
                    &mut notes,
                )?;
                let form = if def_attr.newtype { AliasForm::Newtype } else { AliasForm::TypeAlias };
                self.emit_alias_or_newtype(def, type_name, def_attr, &inner_ty, form, &notes)?;
            }
        }
        Ok(())
    }

    fn emit_struct(
        &mut self,
        def: &Definition,
        st: &StructShape,
        type_name: &str,
        def_attr: &RustAttr,
        rule_notes: &[String],
    ) -> Result<(), EmitError> {
        if matches!(st.openness, StructOpenness::Open)
            && matches!(self.config.open_structs, OpenStructs::Error)
        {
            return Err(EmitError::open_struct_rejected(def));
        }

        let ident = make_type_ident(type_name, &def.cue_path, def.span.as_ref())?;
        let vis = self.item_vis_tokens(def_attr);
        let mut docs_lines = def.docs.clone();
        docs_lines.extend(rule_notes.iter().cloned());
        let docs = doc_attr_tokens(
            &docs_lines,
            &format!("Generated `{}` struct.", def.cue_path),
            self.config,
        );
        let deprecated = deprecated_attr_tokens(def.deprecated.as_deref());

        let mut field_tokens = Vec::with_capacity(st.fields.len() + 1);
        let mut used_field_names = BTreeSet::new();
        for field in &st.fields {
            if let Some(tokens) =
                self.emit_struct_field(def, type_name, field, Some(&vis), &mut used_field_names)?
            {
                field_tokens.push(tokens);
            }
        }

        if let Some(extra_field) =
            self.emit_open_or_pattern_field(def, st, type_name, &vis, &mut used_field_names)?
        {
            field_tokens.push(extra_field);
        }

        let derives = self.struct_derives(def, def_attr)?;
        let serde_attr = if cfg!(feature = "serde")
            && matches!(st.openness, StructOpenness::Closed)
            && matches!(self.config.closed_structs, ClosedStructs::Deny)
        {
            quote! { #[serde(deny_unknown_fields)] }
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
            #vis struct #ident {
                #(#field_tokens,)*
            }
        });
        Ok(())
    }

    fn emit_alias_or_newtype(
        &mut self,
        def: &Definition,
        type_name: &str,
        def_attr: &RustAttr,
        inner_ty: &TokenStream,
        form: AliasForm,
        rule_notes: &[String],
    ) -> Result<(), EmitError> {
        let ident = make_type_ident(type_name, &def.cue_path, def.span.as_ref())?;
        let vis = self.item_vis_tokens(def_attr);
        let mut docs_lines = def.docs.clone();
        docs_lines.extend(rule_notes.iter().cloned());
        let docs = doc_attr_tokens(
            &docs_lines,
            &format!("Generated `{}` type.", def.cue_path),
            self.config,
        );
        let deprecated = deprecated_attr_tokens(def.deprecated.as_deref());
        match form {
            AliasForm::Newtype => {
                let derives = self.struct_derives(def, def_attr)?;
                let serde_attr = if cfg!(feature = "serde") {
                    quote! { #[serde(transparent)] }
                } else {
                    quote! {}
                };
                self.declarations.push(quote! {
                    #docs
                    #deprecated
                    #derives
                    #serde_attr
                    #vis struct #ident(#vis #inner_ty);
                });
            }
            AliasForm::TypeAlias => {
                self.declarations.push(quote! {
                    #docs
                    #deprecated
                    #vis type #ident = #inner_ty;
                });
            }
        }
        Ok(())
    }

    pub(crate) fn resolve_type_expr(
        &mut self,
        parent_id: &SchemaId,
        target_id: &SchemaId,
        hint_name: &str,
        inline_notes: &mut Vec<String>,
    ) -> Result<TokenStream, EmitError> {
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

        let def =
            self.schema
                .definition(target_id)
                .ok_or_else(|| EmitError::MissingDefinition {
                    id: target_id.as_str().to_owned(),
                })?;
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

    fn shape_to_type_expr(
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
        bounds: Option<&kyu_ir::NumericBounds>,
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

    fn struct_derives(
        &mut self,
        def: &Definition,
        def_attr: &RustAttr,
    ) -> Result<TokenStream, EmitError> {
        let caps = self.trait_caps.get(&def.id).copied().unwrap_or(TraitCaps {
            eq: false,
            hash: false,
            default: false,
        });
        let mut derives = vec![quote! { Clone }, quote! { Debug }, quote! { PartialEq }];
        if caps.eq {
            derives.push(quote! { Eq });
        }
        if caps.hash {
            derives.push(quote! { Hash });
        }
        if cfg!(feature = "serde") {
            self.imports.insert(UsedImport::Serde);
            derives.push(quote! { Serialize });
            derives.push(quote! { Deserialize });
        }
        self.append_extra_derives(def, def_attr, &mut derives)?;
        Ok(quote! { #[derive(#(#derives),*)] })
    }

    pub(crate) fn enum_derives(
        &mut self,
        def: &Definition,
        def_attr: &RustAttr,
        mode: EnumDeriveMode,
        default_derive: EnumDefault,
    ) -> Result<TokenStream, EmitError> {
        let caps = self.trait_caps.get(&def.id).copied().unwrap_or(TraitCaps {
            eq: false,
            hash: false,
            default: false,
        });
        let is_copy = matches!(
            mode,
            EnumDeriveMode::CopyDerived | EnumDeriveMode::CopyCustomCodec
        );
        let derive_serde = matches!(
            mode,
            EnumDeriveMode::CopyDerived | EnumDeriveMode::OwnedDerived
        );
        let mut derives = vec![quote! { Clone }];
        if is_copy {
            derives.push(quote! { Copy });
        }
        derives.push(quote! { Debug });
        if matches!(default_derive, EnumDefault::DeriveDefault) {
            derives.push(quote! { Default });
        }
        derives.push(quote! { PartialEq });
        if caps.eq {
            derives.push(quote! { Eq });
        }
        if caps.hash {
            derives.push(quote! { Hash });
        }
        if derive_serde && cfg!(feature = "serde") {
            self.imports.insert(UsedImport::Serde);
            derives.push(quote! { Serialize });
            derives.push(quote! { Deserialize });
        }
        self.append_extra_derives(def, def_attr, &mut derives)?;
        Ok(quote! { #[derive(#(#derives),*)] })
    }

    fn append_extra_derives(
        &self,
        def: &Definition,
        def_attr: &RustAttr,
        out: &mut Vec<TokenStream>,
    ) -> Result<(), EmitError> {
        let mut seen: BTreeSet<String> = out.iter().map(ToString::to_string).collect();
        for raw in self
            .config
            .extra_derives
            .iter()
            .chain(self.pkg_attr.derives.iter())
            .chain(def_attr.derives.iter())
        {
            if seen.insert(raw.clone()) {
                out.push(parse_derive_path(raw, &def.cue_path, def.span.as_ref())?);
            }
        }
        Ok(())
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

    fn resolve_def_name(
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

fn format_constraint_rule(rule: &ConstraintRule) -> String {
    match rule {
        ConstraintRule::MinFields { count } => format!("struct.MinFields({count})"),
        ConstraintRule::MaxFields { count } => format!("struct.MaxFields({count})"),
        ConstraintRule::RawExpr { expr } => expr.clone(),
    }
}

fn parse_package_attrs(schema: &Schema) -> Result<RustAttr, EmitError> {
    let Some(pkg) = schema.packages.first() else {
        return Ok(RustAttr::default());
    };
    parse_rust_attributes(AttrScope::Package, &pkg.attributes).map_err(EmitError::from)
}

fn preassign_root_names(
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
