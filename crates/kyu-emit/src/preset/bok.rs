//! First-class `bok` preset emission (`EnumStr`, `Builder`, `With`, `Getter`,
//! `Partial`).

use std::collections::{BTreeMap, BTreeSet};

use kyu_config::{
    AttrDefault, AttrScope, BoolMode, Config, FieldIndirection, ListRepr, NullableOptional,
    RustAttr, parse_rust_attributes,
};
use kyu_ir::{
    Definition, DisjunctionForm, Literal, Scalar, Schema, SchemaId, Shape, StructField, StructShape,
};
use proc_macro2::TokenStream;
use quote::quote;

use crate::{
    EmitError,
    cycles::CycleSet,
    fields::resolve_default_target,
    naming::split_words,
    preset::newtype::NewtypeCopy,
    rust_syntax::{TraitCaps, choose_int_name},
};

/// Minimum bare-default field count before hoisting to `#[bok(on(_,
/// default))]`.
const HOIST_BARE_DEFAULT_THRESHOLD: usize = 4;

/// Schema-wide analysis for `bok` builder defaults and nested struct targets.
#[derive(Clone, Debug, Default)]
pub(crate) struct BokSchemaPlan {
    /// Named structs that emit `bok::Builder`/`bok::Partial` (not skipped).
    pub(crate) emitted_structs: BTreeSet<SchemaId>,
    /// Named structs whose every builder field has a default (`impl Default`).
    pub(crate) all_defaulted_structs: BTreeSet<SchemaId>,
}

/// How one struct field satisfies `bok::Builder` defaults.
#[derive(Clone, Debug)]
pub(crate) enum BokFieldDefault {
    /// Builder already defaults this field (`Option<T>` or `Flag` bool).
    Implicit,
    /// Requires bare `#[bok(default)]` (candidate for `on(_, default)` hoist).
    BareDefault,
    /// Requires explicit `#[bok(default = <expr>)]`.
    Expr(TokenStream),
    /// Field is required in `bok::Builder`.
    Required,
    /// Required-nullable `Option<T>` needing `#[bok(required)]`.
    ExplicitRequired,
}

/// Planned `#[bok(...)]` tokens for one emitted struct field.
pub(crate) struct BokFieldPlan {
    /// Builder default classification for this field.
    pub(crate) default: BokFieldDefault,
    /// Non-default `bok` field clauses (`iter`, `bool_param`, `nested`, `copy`,
    /// `partial(nested)`).
    pub(crate) clauses: Vec<TokenStream>,
}

/// Planned field attributes and metadata for `bok` struct analysis.
pub(crate) struct BokFieldInput<'a> {
    pub(crate) parent_id: &'a SchemaId,
    pub(crate) field: &'a StructField,
    pub(crate) field_attr: &'a RustAttr,
    pub(crate) indirection: Option<FieldIndirection>,
    pub(crate) default_expr: Option<TokenStream>,
    pub(crate) is_trait_default: bool,
    pub(crate) target_enum_has_default: bool,
    pub(crate) validated_newtype: Option<NewtypeCopy>,
}

/// Whether `#[bok(on(_, default))]` hoisted bare defaults on the struct.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DefaultHoist {
    /// Keep per-field `#[bok(default)]` attributes.
    PerField,
    /// Bare `#[bok(default)]` was hoisted to struct-level `on(_, default)`.
    HoistedOnStruct,
}

/// Matches `bok::EnumStr`'s built-in `kebab-case` transform (`split_words`).
#[must_use]
pub(crate) fn bok_kebab_case(ident: &str) -> String {
    split_words(ident)
        .into_iter()
        .map(|word| word.to_ascii_lowercase())
        .collect::<Vec<_>>()
        .join("-")
}

/// Computes `emitted_structs` and fixed-point `all_defaulted_structs`.
#[must_use]
pub(crate) fn analyze_schema(
    schema: &Schema,
    config: &Config,
    pkg_attr: &RustAttr,
    cycles: &CycleSet,
) -> BokSchemaPlan {
    let mut emitted_structs = BTreeSet::new();
    for (id, def) in &schema.definitions {
        if matches!(def.shape, Shape::Struct(_)) {
            let skipped = parse_rust_attributes(AttrScope::Definition, &def.attributes)
                .is_ok_and(|attr| attr.skip);
            if !skipped {
                emitted_structs.insert(id.clone());
            }
        }
    }

    let mut all_defaulted = BTreeSet::new();
    for _ in 0..emitted_structs.len().saturating_add(1) {
        let mut changed = false;
        for id in &emitted_structs {
            if all_defaulted.contains(id) {
                continue;
            }
            let Some(def) = schema.definition(id) else {
                continue;
            };
            let Shape::Struct(ref st) = def.shape else {
                continue;
            };
            if struct_is_all_defaulted(schema, id, st, config, pkg_attr, cycles, &all_defaulted) {
                all_defaulted.insert(id.clone());
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }

    BokSchemaPlan {
        emitted_structs,
        all_defaulted_structs: all_defaulted,
    }
}

/// Returns the `#[bok(...)]` attribute for a `bok::EnumStr` container.
#[must_use]
pub(crate) fn enum_str_container_attr() -> TokenStream {
    if cfg!(feature = "serde") {
        quote! { #[bok(serde)] }
    } else {
        quote! {}
    }
}

/// Returns the `#[bok(...)]` attribute for one `bok::EnumStr` variant.
#[must_use]
pub(crate) fn enum_str_variant_attr(
    wire: &str,
    ident_name: &str,
    aliases: &[String],
) -> TokenStream {
    let mut parts = Vec::new();
    if bok_kebab_case(ident_name) != wire {
        parts.push(quote! { rename = #wire });
    }
    if !aliases.is_empty() {
        parts.push(quote! { aliases(#(#aliases),*) });
    }
    if parts.is_empty() {
        quote! {}
    } else {
        quote! { #[bok(#(#parts),*)] }
    }
}

#[derive(Clone, Copy)]
enum DirectBool {
    Yes,
    No,
}

#[derive(Clone, Copy)]
enum NestedDefault {
    AllDefaulted,
    Required,
}

#[derive(Clone, Copy)]
enum ExplicitNewtype {
    Yes,
    No,
}

#[derive(Clone, Copy)]
enum EffectiveIndirection {
    Boxed,
    Direct,
}

/// Resolves `#[bok(...)]` clauses for a single struct field and reports any
/// cross-module `Partial<Child>` import required by `partial(nested)`.
pub(crate) fn plan_struct_field(
    schema: &Schema,
    config: &Config,
    pkg_attr: &RustAttr,
    plan: &BokSchemaPlan,
    input: &BokFieldInput<'_>,
) -> Result<(BokFieldPlan, Option<SchemaId>), EmitError> {
    let field = input.field;
    let field_attr = input.field_attr;
    let direct = !field.optional
        && !field.nullable
        && input.indirection.is_none()
        && field_attr.type_override.is_none()
        && input.validated_newtype.is_none();

    let (resolved_def, newtype_inner) = resolve_default_target(schema, &field.schema_id);
    let mut clauses = Vec::new();
    let mut nested_partial_target = None;
    let mut nested_default = NestedDefault::Required;

    if matches!(input.validated_newtype, Some(NewtypeCopy::Copy))
        && direct_value_position(field, input.indirection)
    {
        clauses.push(quote! { copy });
    }

    if direct && newtype_inner.is_none() {
        if let Some(target_def) = resolved_def {
            match &target_def.shape {
                Shape::List(_) if matches!(config.list_repr, ListRepr::Vec) => {
                    clauses.push(quote! { iter });
                }
                Shape::Map(_) => clauses.push(quote! { iter }),
                Shape::Struct(_) if plan.emitted_structs.contains(&target_def.id) => {
                    nested_partial_target = Some(target_def.id.clone());
                    if plan.all_defaulted_structs.contains(&target_def.id) {
                        clauses.push(quote! { nested });
                        nested_default = NestedDefault::AllDefaulted;
                    }
                    clauses.push(quote! { partial(nested) });
                }
                Shape::Disjunction(disj)
                    if matches!(
                        disj.form,
                        DisjunctionForm::StringEnum | DisjunctionForm::LiteralEnum
                    ) =>
                {
                    clauses.push(quote! { copy });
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
                | Shape::Disjunction(_)
                | Shape::Alias {
                    target: _,
                    newtype: _,
                }
                | Shape::Ref { target: _ }
                | Shape::Any
                | Shape::Constrained { inner: _, rules: _ } => {}
            }
        }
    } else if single_option_struct(field, config)
        && input.indirection.is_none()
        && field_attr.type_override.is_none()
        && let Some(target_def) = resolved_def
        && matches!(target_def.shape, Shape::Struct(_))
        && plan.all_defaulted_structs.contains(&target_def.id)
    {
        clauses.push(quote! { nested });
    }

    let direct_bool = if direct
        && newtype_inner.is_none()
        && matches!(
            resolved_def.map(|d| &d.shape),
            Some(Shape::Primitive {
                scalar: Scalar::Bool,
                numeric_bounds: _,
                string_rules: _,
            })
        ) {
        DirectBool::Yes
    } else {
        DirectBool::No
    };
    let bool_mode = effective_bool_mode(field_attr, pkg_attr, config);
    if matches!(direct_bool, DirectBool::Yes) && matches!(bool_mode, BoolMode::Param) {
        clauses.push(quote! { bool_param });
    }

    let explicit_newtype =
        if newtype_inner.is_some() { ExplicitNewtype::Yes } else { ExplicitNewtype::No };
    let default = classify_field_default(
        config,
        input,
        direct_bool,
        bool_mode,
        nested_default,
        explicit_newtype,
        resolved_def,
    )?;

    Ok((BokFieldPlan { default, clauses }, nested_partial_target))
}

/// Plans `#[bok(...)]` for a flattened open/pattern `extra` map field.
#[must_use]
pub(crate) fn plan_extra_field() -> BokFieldPlan {
    BokFieldPlan {
        default: BokFieldDefault::BareDefault,
        clauses: vec![quote! { iter }],
    }
}

/// Decides struct-level `#[bok(...)]` container attributes and whether bare
/// field defaults should be hoisted to `on(_, default)`.
#[must_use]
pub(crate) fn build_struct_container_attr(
    def_id: &SchemaId,
    caps: TraitCaps,
    plan: &BokSchemaPlan,
    field_plans: &[&BokFieldPlan],
) -> (TokenStream, DefaultHoist) {
    let mut parts = Vec::new();
    let all_defaulted = plan.all_defaulted_structs.contains(def_id);
    if all_defaulted {
        parts.push(quote! { default });
    }

    let bare_count = field_plans
        .iter()
        .filter(|fp| matches!(fp.default, BokFieldDefault::BareDefault))
        .count();
    let has_required = field_plans.iter().any(|fp| {
        matches!(
            fp.default,
            BokFieldDefault::Required | BokFieldDefault::ExplicitRequired
        )
    });
    let hoist = if !has_required && bare_count >= HOIST_BARE_DEFAULT_THRESHOLD {
        parts.push(quote! { on(_, default) });
        DefaultHoist::HoistedOnStruct
    } else {
        DefaultHoist::PerField
    };

    let partial_derives = if caps.eq {
        quote! { Clone, Debug, PartialEq, Eq }
    } else {
        quote! { Clone, Debug, PartialEq }
    };
    parts.push(quote! { partial(derive(#partial_derives)) });

    (quote! { #[bok(#(#parts),*)] }, hoist)
}

/// Renders one field's `#[bok(...)]` attribute after hoist resolution.
#[must_use]
pub(crate) fn render_field_attr(plan: &BokFieldPlan, hoist: DefaultHoist) -> TokenStream {
    let mut parts = Vec::with_capacity(plan.clauses.len() + 1);
    match &plan.default {
        BokFieldDefault::Implicit | BokFieldDefault::Required => {}
        BokFieldDefault::BareDefault => {
            if matches!(hoist, DefaultHoist::PerField) {
                parts.push(quote! { default });
            }
        }
        BokFieldDefault::Expr(expr) => {
            parts.push(quote! { default = #expr });
        }
        BokFieldDefault::ExplicitRequired => {
            parts.push(quote! { required });
        }
    }
    parts.extend(plan.clauses.iter().cloned());
    if parts.is_empty() {
        quote! {}
    } else {
        quote! { #[bok(#(#parts),*)] }
    }
}

/// Renders a typed numeric or boolean literal expression for `#[bok(default =
/// ...)]` when possible (for example `8080_u16`, `3_u8`, `true`).
#[must_use]
pub(crate) fn inline_scalar_default_expr(
    literal: &Literal,
    resolved_def: Option<&Definition>,
    config: &Config,
) -> Option<TokenStream> {
    match literal {
        Literal::Bool { flag } => Some(quote! { #flag }),
        Literal::Int { number } => {
            let Some(Shape::Primitive {
                scalar,
                numeric_bounds,
                string_rules: _,
            }) = resolved_def.map(|d| &d.shape)
            else {
                return None;
            };
            if matches!(scalar, Scalar::Float | Scalar::Number) {
                let raw = format!("{number}.0_f64");
                syn::parse_str::<syn::Expr>(&raw)
                    .ok()
                    .map(|e| quote! { #e })
            } else {
                let ty = choose_int_name(*scalar, numeric_bounds.as_ref(), config.int_default);
                let raw = format!("{number}_{ty}");
                syn::parse_str::<syn::Expr>(&raw)
                    .ok()
                    .map(|e| quote! { #e })
            }
        }
        Literal::Uint { number } => {
            let Some(Shape::Primitive {
                scalar,
                numeric_bounds,
                string_rules: _,
            }) = resolved_def.map(|d| &d.shape)
            else {
                return None;
            };
            if matches!(scalar, Scalar::Float | Scalar::Number) {
                let raw = format!("{number}.0_f64");
                syn::parse_str::<syn::Expr>(&raw)
                    .ok()
                    .map(|e| quote! { #e })
            } else {
                let ty = choose_int_name(*scalar, numeric_bounds.as_ref(), config.int_default);
                let raw = format!("{number}_{ty}");
                syn::parse_str::<syn::Expr>(&raw)
                    .ok()
                    .map(|e| quote! { #e })
            }
        }
        Literal::Float { decimal } => decimal
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite())
            .and_then(|val| {
                let raw =
                    if val.fract() == 0.0 { format!("{val:.1}_f64") } else { format!("{val}_f64") };
                syn::parse_str::<syn::Expr>(&raw)
                    .ok()
                    .map(|e| quote! { #e })
            }),
        Literal::Null | Literal::String { text: _ } | Literal::Bytes { bytes: _ } => None,
    }
}

/// Registers a cross-module `Partial<Child>` import when `target_id` lives in a
/// sibling module.
pub(crate) fn record_partial_cross_import(
    target_id: &SchemaId,
    current_module_stem: &str,
    root_owners: &BTreeMap<SchemaId, String>,
    type_names: &BTreeMap<SchemaId, String>,
    cross_imports: &mut BTreeMap<String, BTreeSet<String>>,
) {
    if let Some(owner) = root_owners.get(target_id)
        && owner != current_module_stem
        && let Some(type_name) = type_names.get(target_id)
    {
        cross_imports
            .entry(owner.clone())
            .or_default()
            .insert(format!("Partial{type_name}"));
    }
}

fn classify_field_default(
    config: &Config,
    input: &BokFieldInput<'_>,
    direct_bool: DirectBool,
    bool_mode: BoolMode,
    nested_default: NestedDefault,
    explicit_newtype: ExplicitNewtype,
    resolved_def: Option<&Definition>,
) -> Result<BokFieldDefault, EmitError> {
    let field = input.field;
    if let Some(override_def) = input.field_attr.default_override.as_ref() {
        return match override_def {
            AttrDefault::TraitDefault => Ok(if field.optional || field.nullable {
                BokFieldDefault::Implicit
            } else {
                BokFieldDefault::BareDefault
            }),
            AttrDefault::FunctionPath(path) => {
                let parsed: syn::Path =
                    syn::parse_str(path).map_err(|err| EmitError::InvalidOverride {
                        path: format!("{}.{}", input.parent_id.as_str(), field.name),
                        detail: format!("invalid default function path `{path}`: {err}"),
                        span: field.span.clone(),
                    })?;
                Ok(BokFieldDefault::Expr(quote! { #parsed() }))
            }
        };
    }

    let result = match (
        field.optional,
        field.nullable,
        direct_bool,
        bool_mode,
        config.emit_defaults,
    ) {
        (true, _, _, _, _) | (false, false, DirectBool::Yes, BoolMode::Flag, false) => {
            BokFieldDefault::Implicit
        }
        (false, true, _, _, true) => match &field.default_literal {
            Some(Literal::Null) => BokFieldDefault::Implicit,
            Some(_) => input
                .default_expr
                .clone()
                .map_or(BokFieldDefault::Implicit, BokFieldDefault::Expr),
            None => BokFieldDefault::ExplicitRequired,
        },
        (false, true, _, _, false) => BokFieldDefault::ExplicitRequired,
        (false, false, DirectBool::Yes, BoolMode::Flag, true) => match &field.default_literal {
            Some(Literal::Bool { flag: true }) => BokFieldDefault::Expr(quote! { true }),
            _ => BokFieldDefault::Implicit,
        },
        (false, false, _, _, true) => classify_required_field_default(
            config,
            input,
            nested_default,
            explicit_newtype,
            resolved_def,
        ),
        (false, false, _, _, false) => BokFieldDefault::Required,
    };
    Ok(result)
}

fn classify_required_field_default(
    config: &Config,
    input: &BokFieldInput<'_>,
    nested_default: NestedDefault,
    explicit_newtype: ExplicitNewtype,
    resolved_def: Option<&Definition>,
) -> BokFieldDefault {
    if let Some(ref lit) = input.field.default_literal {
        let from_literal = if input.is_trait_default {
            Some(BokFieldDefault::BareDefault)
        } else if input.indirection.is_none()
            && input.validated_newtype.is_none()
            && matches!(explicit_newtype, ExplicitNewtype::No)
        {
            inline_scalar_default_expr(lit, resolved_def, config)
                .or_else(|| input.default_expr.clone())
                .map(BokFieldDefault::Expr)
        } else {
            input.default_expr.clone().map(BokFieldDefault::Expr)
        };
        if let Some(default) = from_literal {
            return default;
        }
    }
    if (input.target_enum_has_default && input.field_attr.type_override.is_none())
        || matches!(nested_default, NestedDefault::AllDefaulted)
    {
        BokFieldDefault::BareDefault
    } else {
        BokFieldDefault::Required
    }
}

fn struct_is_all_defaulted(
    schema: &Schema,
    parent_id: &SchemaId,
    st: &StructShape,
    config: &Config,
    pkg_attr: &RustAttr,
    cycles: &CycleSet,
    all_defaulted: &BTreeSet<SchemaId>,
) -> bool {
    st.fields.iter().all(|field| {
        let field_attr =
            parse_rust_attributes(AttrScope::Field, &field.attributes).unwrap_or_default();
        match (
            field_attr.skip || field.optional || field_attr.default_override.is_some(),
            field.nullable,
        ) {
            (true, _) => true,
            (false, true) => config.emit_defaults && field.default_literal.is_some(),
            (false, false) => {
                let (resolved_def, newtype_inner) =
                    resolve_default_target(schema, &field.schema_id);
                let indirection = if field_attr.indirection.is_some()
                    || cycles.is_cyclic_edge(parent_id, &field.schema_id)
                {
                    EffectiveIndirection::Boxed
                } else {
                    EffectiveIndirection::Direct
                };
                let bool_mode = effective_bool_mode(&field_attr, pkg_attr, config);
                let is_flag_bool = field_attr.type_override.is_none()
                    && matches!(indirection, EffectiveIndirection::Direct)
                    && newtype_inner.is_none()
                    && matches!(bool_mode, BoolMode::Flag)
                    && matches!(
                        resolved_def.map(|d| &d.shape),
                        Some(Shape::Primitive {
                            scalar: Scalar::Bool,
                            numeric_bounds: _,
                            string_rules: _,
                        })
                    );
                is_flag_bool
                    || (config.emit_defaults
                        && (field.default_literal.is_some()
                            || (newtype_inner.is_none()
                                && target_supplies_default(
                                    resolved_def,
                                    &field_attr,
                                    indirection,
                                    all_defaulted,
                                ))))
            }
        }
    })
}

fn target_supplies_default(
    resolved_def: Option<&Definition>,
    field_attr: &RustAttr,
    indirection: EffectiveIndirection,
    all_defaulted: &BTreeSet<SchemaId>,
) -> bool {
    let Some(target_def) = resolved_def else {
        return false;
    };
    if field_attr.type_override.is_some() {
        return false;
    }
    match &target_def.shape {
        Shape::Disjunction(disj) => {
            matches!(
                disj.form,
                DisjunctionForm::StringEnum | DisjunctionForm::LiteralEnum
            ) && disj.branches.iter().any(|b| b.is_default)
        }
        Shape::Struct(_) => {
            matches!(indirection, EffectiveIndirection::Direct)
                && all_defaulted.contains(&target_def.id)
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
        | Shape::Alias {
            target: _,
            newtype: _,
        }
        | Shape::Ref { target: _ }
        | Shape::Any
        | Shape::Constrained { inner: _, rules: _ } => false,
    }
}

fn effective_bool_mode(field_attr: &RustAttr, pkg_attr: &RustAttr, config: &Config) -> BoolMode {
    field_attr
        .bool_mode
        .or(pkg_attr.bool_mode)
        .unwrap_or(config.bool_mode)
}

const fn direct_value_position(field: &StructField, indirection: Option<FieldIndirection>) -> bool {
    !field.optional && !field.nullable && indirection.is_none()
}

fn single_option_struct(field: &StructField, config: &Config) -> bool {
    match (field.optional, field.nullable, config.nullable_optional) {
        (true, true, NullableOptional::DoubleOption) | (false, false, _) => false,
        (true, _, _) | (false, true, _) => true,
    }
}
