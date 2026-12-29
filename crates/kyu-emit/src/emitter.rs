//! Core Rust 2024 module emitter for structs, aliases, and layouts.

mod resolve;

use std::collections::{BTreeMap, BTreeSet};

use kyu_config::{
    AttrScope, ClosedStructs, Config, OpenStructs, RustAttr, Visibility, parse_rust_attributes,
};
use kyu_ir::{Definition, DiagnosticEntry, Schema, SchemaId, Shape, StructOpenness, StructShape};
use proc_macro2::TokenStream;
use quote::quote;

pub(crate) use self::resolve::format_constraint_rule;
use self::resolve::{parse_package_attrs, preassign_root_names};
use crate::{
    EmitError, EmitOutput, EmittedModule,
    cycles::CycleSet,
    fields::FieldPosition,
    layout::{partition_roots, render_mod_index, render_module},
    naming::{allocate_unique_name, make_type_ident},
    preset::{
        self, EnumDefault, EnumDeriveMode, StructLayout,
        bok::{self, BokFieldPlan, BokSchemaPlan, DefaultHoist},
        garde, is_bok, is_garde, is_newtype_validation,
        newtype::{self, CrossModuleDefault, NewtypeEmitContext, NewtypeMeta},
    },
    rust_syntax::{
        ModuleScope, TraitCaps, UsedImport, compute_trait_caps, deprecated_attr_tokens,
        doc_attr_tokens, scoped_vis_tokens,
    },
};

pub(super) const RESERVED_TYPE_NAMES: &[&str] = &[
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
    "HashSet",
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
    preset::check_preset_features(config)?;
    let cycles = CycleSet::analyze(schema, config.recursive)?;
    let trait_caps = compute_trait_caps(schema, config);
    let pkg_attr = parse_package_attrs(schema)?;
    let bok_plan = is_bok(config).then(|| bok::analyze_schema(schema, config, &pkg_attr, &cycles));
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

    let (root_validated_newtypes, cross_module_default_newtypes) = if is_newtype_validation(config)
    {
        newtype::analyze_schema_newtypes(schema, config, &trait_caps, &root_owners)
    } else {
        (BTreeMap::new(), BTreeSet::new())
    };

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
            bok_plan: bok_plan.as_ref(),
            cycles: &cycles,
            trait_caps: &trait_caps,
            root_owners: &root_owners,
            cross_module_default_newtypes: &cross_module_default_newtypes,
            current_module_stem: current_stem,
            module_scope,
            type_names: type_names.clone(),
            used_type_names: initial_used.clone(),
            used_default_fns,
            validated_newtypes: root_validated_newtypes.clone(),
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
    pub(crate) bok_plan: Option<&'a BokSchemaPlan>,
    pub(crate) cycles: &'a CycleSet,
    pub(crate) trait_caps: &'a BTreeMap<SchemaId, TraitCaps>,
    pub(crate) root_owners: &'a BTreeMap<SchemaId, String>,
    pub(crate) cross_module_default_newtypes: &'a BTreeSet<SchemaId>,
    pub(crate) current_module_stem: String,
    pub(crate) module_scope: ModuleScope,
    pub(crate) type_names: BTreeMap<SchemaId, String>,
    pub(crate) used_type_names: BTreeSet<String>,
    pub(crate) used_default_fns: BTreeSet<String>,
    pub(crate) validated_newtypes: BTreeMap<SchemaId, NewtypeMeta>,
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
                self.emit_alias_or_newtype(
                    def,
                    type_name,
                    def_attr,
                    &inner_ty,
                    Some(target),
                    form,
                    &notes,
                )?;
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
                self.emit_alias_or_newtype(
                    def,
                    type_name,
                    def_attr,
                    &inner_ty,
                    Some(inner),
                    form,
                    &notes,
                )?;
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
                if is_newtype_validation(self.config)
                    && self
                        .try_emit_named_validated_newtype(def, type_name, def_attr, &mut notes)?
                {
                    return Ok(());
                }
                let inner_ty = self.shape_to_type_expr(
                    &def.id,
                    &def.shape,
                    &format!("{type_name}Inner"),
                    &mut notes,
                )?;
                let form = if def_attr.newtype { AliasForm::Newtype } else { AliasForm::TypeAlias };
                let inner_id = Some(alias_inner_id(def));
                self.emit_alias_or_newtype(
                    def, type_name, def_attr, &inner_ty, inner_id, form, &notes,
                )?;
            }
        }
        Ok(())
    }

    pub(crate) fn list_element_caps(&self, shape: &Shape) -> TraitCaps {
        let Shape::List(list) = shape else {
            return TraitCaps {
                eq: false,
                hash: false,
                default: false,
            };
        };
        self.trait_caps
            .get(&list.element)
            .copied()
            .unwrap_or(TraitCaps {
                eq: false,
                hash: false,
                default: false,
            })
    }

    fn try_emit_named_validated_newtype(
        &mut self,
        def: &Definition,
        type_name: &str,
        def_attr: &RustAttr,
        rule_notes: &mut Vec<String>,
    ) -> Result<bool, EmitError> {
        let elem_caps = self.list_element_caps(&def.shape);
        let unmapped =
            newtype::collect_unmapped_rules(self.schema, self.config, &def.shape, elem_caps);
        rule_notes.extend(self.handle_unmapped_rules(def, &unmapped)?);

        let vis = self.item_vis_tokens(def_attr);
        let mut docs_lines = def.docs.clone();
        docs_lines.extend(rule_notes.iter().cloned());

        let cross_default = if self.cross_module_default_newtypes.contains(&def.id) {
            CrossModuleDefault::SuperDefaultCtor
        } else {
            CrossModuleDefault::PrivateOnly
        };
        let err_name =
            allocate_unique_name(&format!("{type_name}Error"), &mut self.used_type_names);
        let emitted = self.emit_validated_newtype_shape(
            def,
            Some(def_attr),
            type_name,
            &err_name,
            &vis,
            &mut docs_lines,
            cross_default,
            elem_caps,
        )?;
        let Some(validated) = emitted else {
            self.used_type_names.remove(&err_name);
            return Ok(false);
        };
        self.validated_newtypes
            .insert(def.id.clone(), validated.meta);
        self.declarations.extend(validated.declarations);
        Ok(true)
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "shared validated-newtype dispatch forwards context, error name, visibility, and caps"
    )]
    pub(crate) fn emit_validated_newtype_shape(
        &mut self,
        def: &Definition,
        def_attr: Option<&RustAttr>,
        type_name: &str,
        err_name: &str,
        vis: &TokenStream,
        docs_lines: &mut Vec<String>,
        cross_module_default: CrossModuleDefault,
        elem_caps: TraitCaps,
    ) -> Result<Option<newtype::ValidatedNewtype>, EmitError> {
        match &def.shape {
            Shape::Primitive {
                scalar: _,
                numeric_bounds: _,
                string_rules: _,
            } => {
                let ctx = NewtypeEmitContext {
                    def,
                    def_attr,
                    pkg_attr: self.pkg_attr,
                    type_name,
                    err_name,
                    vis,
                    docs_lines,
                    cross_module_default,
                    config: self.config,
                };
                newtype::maybe_emit_newtype(&ctx, &def.shape, &mut self.imports)
            }
            Shape::List(list)
                if list.rules.min_len.is_some()
                    || list.rules.max_len.is_some()
                    || list.rules.unique =>
            {
                let mut elem_notes = Vec::new();
                let elem_ty = self.resolve_type_expr(
                    &def.id,
                    &list.element,
                    &format!("{type_name}Item"),
                    &mut elem_notes,
                )?;
                docs_lines.extend(elem_notes);
                let ctx = NewtypeEmitContext {
                    def,
                    def_attr,
                    pkg_attr: self.pkg_attr,
                    type_name,
                    err_name,
                    vis,
                    docs_lines,
                    cross_module_default,
                    config: self.config,
                };
                newtype::emit_validated_list_newtype(
                    &ctx,
                    &list.rules,
                    &elem_ty,
                    elem_caps,
                    &mut self.imports,
                )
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
            | Shape::Constrained { inner: _, rules: _ } => Ok(None),
        }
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

        let mut prepared_fields = Vec::with_capacity(st.fields.len() + 1);
        let mut used_field_names = BTreeSet::new();
        for field in &st.fields {
            if let Some(prepared) = self.prepare_struct_field(
                def,
                type_name,
                field,
                Some(&vis),
                FieldPosition::Struct,
                &mut used_field_names,
            )? {
                prepared_fields.push(prepared);
            }
        }

        if let Some(extra_field) = self.prepare_open_or_pattern_field(
            def,
            st,
            type_name,
            &vis,
            FieldPosition::Struct,
            &mut used_field_names,
        )? {
            prepared_fields.push(extra_field);
        }

        let caps = self.def_trait_caps(&def.id);
        let (bok_container, hoist) = if is_bok(self.config)
            && let Some(schema_plan) = self.bok_plan
        {
            let plans: Vec<&BokFieldPlan> = prepared_fields
                .iter()
                .filter_map(|field| field.bok_plan())
                .collect();
            bok::build_struct_container_attr(&def.id, caps, schema_plan, &plans)
        } else {
            (quote! {}, DefaultHoist::PerField)
        };

        let field_tokens: Vec<TokenStream> = prepared_fields
            .into_iter()
            .map(|field| field.into_tokens(hoist))
            .collect();

        let derives = self.struct_derives(def, def_attr, StructLayout::Named)?;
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
            #bok_container
            #serde_attr
            #non_exhaustive
            #vis struct #ident {
                #(#field_tokens,)*
            }
        });
        Ok(())
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "alias/newtype emitter passes definition metadata, target id, and doc notes"
    )]
    fn emit_alias_or_newtype(
        &mut self,
        def: &Definition,
        type_name: &str,
        def_attr: &RustAttr,
        inner_ty: &TokenStream,
        inner_id: Option<&SchemaId>,
        form: AliasForm,
        rule_notes: &[String],
    ) -> Result<(), EmitError> {
        let ident = make_type_ident(type_name, &def.cue_path, def.span.as_ref())?;
        let vis = self.item_vis_tokens(def_attr);
        let mut docs_lines = def.docs.clone();
        docs_lines.extend(rule_notes.iter().cloned());
        let deprecated = deprecated_attr_tokens(def.deprecated.as_deref());
        match form {
            AliasForm::Newtype => {
                let derives = self.struct_derives(def, def_attr, StructLayout::TupleNewtype)?;
                let serde_attr = if cfg!(feature = "serde") {
                    quote! { #[serde(transparent)] }
                } else {
                    quote! {}
                };
                let garde_attr = if is_garde(self.config) {
                    let mut unmapped = Vec::new();
                    let attr = garde::newtype_inner_garde_attr(
                        self.schema,
                        self.config,
                        def,
                        inner_id,
                        &mut unmapped,
                    )?;
                    docs_lines.extend(self.handle_unmapped_rules(def, &unmapped)?);
                    attr
                } else {
                    quote! {}
                };
                let docs = doc_attr_tokens(
                    &docs_lines,
                    &format!("Generated `{}` type.", def.cue_path),
                    self.config,
                );
                self.declarations.push(quote! {
                    #docs
                    #deprecated
                    #derives
                    #serde_attr
                    #vis struct #ident(#garde_attr #vis #inner_ty);
                });
            }
            AliasForm::TypeAlias => {
                let docs = doc_attr_tokens(
                    &docs_lines,
                    &format!("Generated `{}` type.", def.cue_path),
                    self.config,
                );
                self.declarations.push(quote! {
                    #docs
                    #deprecated
                    #vis type #ident = #inner_ty;
                });
            }
        }
        Ok(())
    }

    fn def_trait_caps(&self, id: &SchemaId) -> TraitCaps {
        self.trait_caps.get(id).copied().unwrap_or(TraitCaps {
            eq: false,
            hash: false,
            default: false,
        })
    }

    fn struct_derives(
        &mut self,
        def: &Definition,
        def_attr: &RustAttr,
        layout: StructLayout,
    ) -> Result<TokenStream, EmitError> {
        let caps = self.def_trait_caps(&def.id);
        preset::struct_derives(
            def,
            def_attr,
            self.pkg_attr,
            caps,
            layout,
            self.config,
            &mut self.imports,
        )
    }

    pub(crate) fn enum_derives(
        &mut self,
        def: &Definition,
        def_attr: &RustAttr,
        mode: EnumDeriveMode,
        default_derive: EnumDefault,
    ) -> Result<TokenStream, EmitError> {
        let caps = self.def_trait_caps(&def.id);
        preset::enum_derives(
            def,
            def_attr,
            self.pkg_attr,
            caps,
            mode,
            default_derive,
            self.config,
            &mut self.imports,
        )
    }
}

const fn alias_inner_id(def: &Definition) -> &SchemaId {
    match &def.shape {
        Shape::Ref { target } => target,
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
        | Shape::Any
        | Shape::Constrained { inner: _, rules: _ } => &def.id,
    }
}
