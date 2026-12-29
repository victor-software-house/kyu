//! Token emission helpers for checked `TryFrom` newtype wrappers.

use std::collections::BTreeSet;

use kyu_config::RustAttr;
use kyu_ir::BoundEdge;
use proc_macro2::{Ident, Literal as ProcLiteral, TokenStream};
use quote::quote;

use super::{NewtypeCopy, NewtypeEmitContext};
use crate::{
    EmitError,
    naming::make_type_ident,
    preset::{append_extra_derives, is_schemars},
    rust_syntax::{TraitCaps, UsedImport, deprecated_attr_tokens, doc_attr_tokens},
};

/// Ordering capabilities of a scalar inner type.
#[derive(Clone, Copy)]
pub(super) enum ScalarOrd {
    /// Total ordering (`Eq`, `Ord`, `Hash`).
    Total,
    /// Partial ordering only (`f64`).
    Float,
}

/// Whether to emit a `pub(super)` constructor for cross-module defaults.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CrossModuleDefault {
    /// Keep the tuple constructor private to this module.
    PrivateOnly,
    /// Expose `pub(super) fn from_validated_default` for sibling generated
    /// modules.
    SuperDefaultCtor,
}

/// JSON Schema constraint keywords emitted into `schemars::JsonSchema` impls
/// for validated newtypes so schema and `TryFrom` bounds stay in sync.
#[derive(Clone, Debug)]
pub(super) enum SchemaConstraints {
    /// Inclusive integer bounds.
    IntRange {
        min: Option<i128>,
        max: Option<i128>,
    },
    /// Finite float bounds with inclusive/exclusive edge.
    FloatRange {
        min: Option<(f64, BoundEdge)>,
        max: Option<(f64, BoundEdge)>,
    },
    /// String character length bounds.
    StringLen {
        min_chars: Option<usize>,
        max_chars: Option<usize>,
    },
    /// List item count and uniqueness bounds.
    List {
        min_len: Option<usize>,
        max_len: Option<usize>,
        unique: bool,
    },
}

/// Shared metadata for rendering a validated newtype struct and its error type.
pub(super) struct NewtypeRenderSpec<'a> {
    pub(super) ctx: &'a NewtypeEmitContext<'a>,
    pub(super) inner_str: &'a str,
    pub(super) inner_ty: &'a TokenStream,
    pub(super) summary: &'a str,
    pub(super) cond: &'a TokenStream,
    pub(super) schema_constraints: &'a SchemaConstraints,
}

/// Renders a `Copy` numeric newtype wrapper with `TryFrom`, `From`, `Display`,
/// and `Error`.
pub(super) fn render_copy_scalar_newtype(
    spec: &NewtypeRenderSpec<'_>,
    ord: ScalarOrd,
    imports: &mut BTreeSet<UsedImport>,
) -> Result<Vec<TokenStream>, EmitError> {
    let ctx = spec.ctx;
    let ident = make_type_ident(ctx.type_name, &ctx.def.cue_path, ctx.def.span.as_ref())?;
    let err_ident = make_type_ident(ctx.err_name, &ctx.def.cue_path, ctx.def.span.as_ref())?;
    let docs = doc_attr_tokens(
        ctx.docs_lines,
        &format!("Validated `{}` (`{}`).", ctx.type_name, spec.summary),
        ctx.config,
    );
    let deprecated = deprecated_attr_tokens(ctx.def.deprecated.as_deref());
    let err_doc = format!(" Validation error for [`{}`].", ctx.type_name);
    let display_fmt = format!("{} {{}} violates {}", ctx.type_name, spec.summary);
    imports.insert(UsedImport::Fmt);
    imports.insert(UsedImport::StdError);
    let derives = wrapper_derives(ctx, ord, NewtypeCopy::Copy, imports)?;
    let err_derives = match ord {
        ScalarOrd::Total => quote! { #[derive(Clone, Copy, Debug, PartialEq, Eq)] },
        ScalarOrd::Float => quote! { #[derive(Clone, Copy, Debug, PartialEq)] },
    };
    let serde_attr = serde_try_from_attr(spec.inner_str);
    let vis = ctx.vis;
    let inner_ty = spec.inner_ty;
    let cond = spec.cond;

    let super_ctor = matches!(
        ctx.cross_module_default,
        CrossModuleDefault::SuperDefaultCtor
    )
    .then(|| {
        quote! {
            #[must_use]
            pub(super) const fn from_validated_default(value: #inner_ty) -> Self {
                Self(value)
            }
        }
    });

    let mut items = vec![
        quote! {
            #docs
            #deprecated
            #derives
            #serde_attr
            #vis struct #ident(#inner_ty);
        },
        quote! {
            #[doc = #err_doc]
            #err_derives
            #vis struct #err_ident {
                value: #inner_ty,
            }
        },
        quote! {
            impl #ident {
                /// Returns the validated inner value.
                #[must_use]
                pub const fn get(self) -> #inner_ty {
                    self.0
                }
                #super_ctor
            }
        },
        quote! {
            impl TryFrom<#inner_ty> for #ident {
                type Error = #err_ident;

                fn try_from(value: #inner_ty) -> Result<Self, Self::Error> {
                    if #cond {
                        Ok(Self(value))
                    } else {
                        Err(#err_ident { value })
                    }
                }
            }
        },
        quote! {
            impl From<#ident> for #inner_ty {
                fn from(value: #ident) -> Self {
                    value.0
                }
            }
        },
        quote! {
            impl fmt::Display for #err_ident {
                fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                    write!(f, #display_fmt, self.value)
                }
            }
        },
        quote! {
            impl error::Error for #err_ident {}
        },
    ];
    if is_schemars(ctx.config) {
        items.push(emit_constrained_json_schema(spec, &ident, imports));
    }
    Ok(items)
}

/// Renders an owned string newtype wrapper with `as_str`, `into_inner`,
/// `TryFrom`, `From`, `Display`, and `Error`.
pub(super) fn render_string_newtype(
    spec: &NewtypeRenderSpec<'_>,
    imports: &mut BTreeSet<UsedImport>,
) -> Result<Vec<TokenStream>, EmitError> {
    let ctx = spec.ctx;
    let ident = make_type_ident(ctx.type_name, &ctx.def.cue_path, ctx.def.span.as_ref())?;
    let err_ident = make_type_ident(ctx.err_name, &ctx.def.cue_path, ctx.def.span.as_ref())?;
    let docs = doc_attr_tokens(
        ctx.docs_lines,
        &format!("Validated `{}` (`{}`).", ctx.type_name, spec.summary),
        ctx.config,
    );
    let deprecated = deprecated_attr_tokens(ctx.def.deprecated.as_deref());
    let err_doc = format!(" Validation error for [`{}`].", ctx.type_name);
    let display_fmt = format!("{} length {{}} violates {}", ctx.type_name, spec.summary);
    imports.insert(UsedImport::Fmt);
    imports.insert(UsedImport::StdError);
    let derives = wrapper_derives(ctx, ScalarOrd::Total, NewtypeCopy::Owned, imports)?;
    let serde_attr = serde_try_from_attr(spec.inner_str);
    let vis = ctx.vis;
    let inner_ty = spec.inner_ty;
    let cond = spec.cond;

    let super_ctor = matches!(
        ctx.cross_module_default,
        CrossModuleDefault::SuperDefaultCtor
    )
    .then(|| {
        quote! {
            #[must_use]
            pub(super) fn from_validated_default(value: #inner_ty) -> Self {
                Self(value)
            }
        }
    });

    let mut items = vec![
        quote! {
            #docs
            #deprecated
            #derives
            #serde_attr
            #vis struct #ident(#inner_ty);
        },
        quote! {
            #[doc = #err_doc]
            #[derive(Clone, Copy, Debug, PartialEq, Eq)]
            #vis struct #err_ident {
                len: usize,
            }
        },
        quote! {
            impl #ident {
                /// Returns the validated string slice.
                #[must_use]
                pub fn as_str(&self) -> &str {
                    &self.0
                }

                /// Consumes the wrapper and returns the inner string.
                #[must_use]
                pub fn into_inner(self) -> #inner_ty {
                    self.0
                }
                #super_ctor
            }
        },
        quote! {
            impl TryFrom<#inner_ty> for #ident {
                type Error = #err_ident;

                fn try_from(value: #inner_ty) -> Result<Self, Self::Error> {
                    let len = value.chars().count();
                    if #cond {
                        Ok(Self(value))
                    } else {
                        Err(#err_ident { len })
                    }
                }
            }
        },
        quote! {
            impl From<#ident> for #inner_ty {
                fn from(value: #ident) -> Self {
                    value.0
                }
            }
        },
        quote! {
            impl fmt::Display for #err_ident {
                fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                    write!(f, #display_fmt, self.len)
                }
            }
        },
        quote! {
            impl error::Error for #err_ident {}
        },
    ];
    if is_schemars(ctx.config) {
        items.push(emit_constrained_json_schema(spec, &ident, imports));
    }
    Ok(items)
}

/// Renders an owned list newtype wrapper with `as_slice`, `into_inner`,
/// `TryFrom`, `From`, `Display`, and `Error`.
pub(super) fn render_list_newtype(
    spec: &NewtypeRenderSpec<'_>,
    elem_ty: &TokenStream,
    elem_caps: TraitCaps,
    imports: &mut BTreeSet<UsedImport>,
) -> Result<Vec<TokenStream>, EmitError> {
    let ctx = spec.ctx;
    let ident = make_type_ident(ctx.type_name, &ctx.def.cue_path, ctx.def.span.as_ref())?;
    let err_ident = make_type_ident(ctx.err_name, &ctx.def.cue_path, ctx.def.span.as_ref())?;
    let docs = doc_attr_tokens(
        ctx.docs_lines,
        &format!("Validated `{}` (`{}`).", ctx.type_name, spec.summary),
        ctx.config,
    );
    let deprecated = deprecated_attr_tokens(ctx.def.deprecated.as_deref());
    let err_doc = format!(" Validation error for [`{}`].", ctx.type_name);
    let display_fmt = format!("{} (len {{}}) violates {}", ctx.type_name, spec.summary);
    imports.insert(UsedImport::Fmt);
    imports.insert(UsedImport::StdError);
    let derives = list_wrapper_derives(ctx, elem_caps, imports)?;
    let serde_attr = serde_try_from_attr(spec.inner_str);
    let vis = ctx.vis;
    let inner_ty = spec.inner_ty;
    let cond = spec.cond;

    let super_ctor = matches!(
        ctx.cross_module_default,
        CrossModuleDefault::SuperDefaultCtor
    )
    .then(|| {
        quote! {
            #[must_use]
            pub(super) fn from_validated_default(value: #inner_ty) -> Self {
                Self(value)
            }
        }
    });

    let mut items = vec![
        quote! {
            #docs
            #deprecated
            #derives
            #serde_attr
            #vis struct #ident(#inner_ty);
        },
        quote! {
            #[doc = #err_doc]
            #[derive(Clone, Copy, Debug, PartialEq, Eq)]
            #vis struct #err_ident {
                len: usize,
            }
        },
        quote! {
            impl #ident {
                /// Returns the validated slice.
                #[must_use]
                pub fn as_slice(&self) -> &[#elem_ty] {
                    &self.0
                }

                /// Consumes the wrapper and returns the inner collection.
                #[must_use]
                pub fn into_inner(self) -> #inner_ty {
                    self.0
                }
                #super_ctor
            }
        },
        quote! {
            impl TryFrom<#inner_ty> for #ident {
                type Error = #err_ident;

                fn try_from(value: #inner_ty) -> Result<Self, Self::Error> {
                    if #cond {
                        Ok(Self(value))
                    } else {
                        Err(#err_ident { len: value.len() })
                    }
                }
            }
        },
        quote! {
            impl From<#ident> for #inner_ty {
                fn from(value: #ident) -> Self {
                    value.0
                }
            }
        },
        quote! {
            impl fmt::Display for #err_ident {
                fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                    write!(f, #display_fmt, self.len)
                }
            }
        },
        quote! {
            impl error::Error for #err_ident {}
        },
    ];
    if is_schemars(ctx.config) {
        items.push(emit_constrained_json_schema(spec, &ident, imports));
    }
    Ok(items)
}

fn emit_constrained_json_schema(
    spec: &NewtypeRenderSpec<'_>,
    ident: &Ident,
    imports: &mut BTreeSet<UsedImport>,
) -> TokenStream {
    imports.insert(UsedImport::Borrow);
    let type_name = spec.ctx.type_name;
    let inner_ty = spec.inner_ty;
    let mut inserts = Vec::new();
    match spec.schema_constraints {
        SchemaConstraints::IntRange { min, max } => {
            if let Some(val) = min.and_then(json_int_token) {
                inserts.push(quote! { obj.insert(String::from("minimum"), #val.into()); });
            }
            if let Some(val) = max.and_then(json_int_token) {
                inserts.push(quote! { obj.insert(String::from("maximum"), #val.into()); });
            }
        }
        SchemaConstraints::FloatRange { min, max } => {
            if let Some((val, edge)) = min {
                let key = match edge {
                    BoundEdge::Inclusive => "minimum",
                    BoundEdge::Exclusive => "exclusiveMinimum",
                };
                let lit = ProcLiteral::f64_suffixed(*val);
                inserts.push(quote! { obj.insert(String::from(#key), #lit.into()); });
            }
            if let Some((val, edge)) = max {
                let key = match edge {
                    BoundEdge::Inclusive => "maximum",
                    BoundEdge::Exclusive => "exclusiveMaximum",
                };
                let lit = ProcLiteral::f64_suffixed(*val);
                inserts.push(quote! { obj.insert(String::from(#key), #lit.into()); });
            }
        }
        SchemaConstraints::StringLen {
            min_chars,
            max_chars,
        } => {
            if let Some(min_v) = min_chars
                && let Ok(val) = u64::try_from(*min_v)
            {
                let lit = ProcLiteral::u64_suffixed(val);
                inserts.push(quote! { obj.insert(String::from("minLength"), #lit.into()); });
            }
            if let Some(max_v) = max_chars
                && let Ok(val) = u64::try_from(*max_v)
            {
                let lit = ProcLiteral::u64_suffixed(val);
                inserts.push(quote! { obj.insert(String::from("maxLength"), #lit.into()); });
            }
        }
        SchemaConstraints::List {
            min_len,
            max_len,
            unique,
        } => {
            if let Some(min_v) = min_len
                && let Ok(val) = u64::try_from(*min_v)
            {
                let lit = ProcLiteral::u64_suffixed(val);
                inserts.push(quote! { obj.insert(String::from("minItems"), #lit.into()); });
            }
            if let Some(max_v) = max_len
                && let Ok(val) = u64::try_from(*max_v)
            {
                let lit = ProcLiteral::u64_suffixed(val);
                inserts.push(quote! { obj.insert(String::from("maxItems"), #lit.into()); });
            }
            if *unique {
                inserts.push(quote! { obj.insert(String::from("uniqueItems"), true.into()); });
            }
        }
    }

    let body = if inserts.is_empty() {
        quote! {
            <#inner_ty as schemars::JsonSchema>::json_schema(generator)
        }
    } else {
        quote! {
            let mut schema = <#inner_ty as schemars::JsonSchema>::json_schema(generator);
            let obj = schema.ensure_object();
            #(#inserts)*
            schema
        }
    };

    quote! {
        impl schemars::JsonSchema for #ident {
            fn schema_name() -> borrow::Cow<'static, str> {
                borrow::Cow::Borrowed(#type_name)
            }

            fn json_schema(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
                #body
            }
        }
    }
}

fn json_int_token(number: i128) -> Option<TokenStream> {
    match (i64::try_from(number), u64::try_from(number)) {
        (Ok(val), _) => {
            let lit = ProcLiteral::i64_suffixed(val);
            Some(quote! { #lit })
        }
        (Err(_), Ok(val)) => {
            let lit = ProcLiteral::u64_suffixed(val);
            Some(quote! { #lit })
        }
        (Err(_), Err(_)) => None,
    }
}

fn serde_try_from_attr(inner_str: &str) -> TokenStream {
    if cfg!(feature = "serde") {
        quote! { #[serde(try_from = #inner_str, into = #inner_str)] }
    } else {
        quote! {}
    }
}

fn wrapper_derives(
    ctx: &NewtypeEmitContext<'_>,
    ord: ScalarOrd,
    copy: NewtypeCopy,
    imports: &mut BTreeSet<UsedImport>,
) -> Result<TokenStream, EmitError> {
    let mut derives = vec![quote! { Clone }];
    if matches!(copy, NewtypeCopy::Copy) {
        derives.push(quote! { Copy });
    }
    derives.extend([quote! { Debug }, quote! { PartialEq }]);
    if matches!(ord, ScalarOrd::Total) {
        derives.extend([
            quote! { Eq },
            quote! { PartialOrd },
            quote! { Ord },
            quote! { Hash },
        ]);
    } else {
        derives.push(quote! { PartialOrd });
    }
    if cfg!(feature = "serde") {
        imports.insert(UsedImport::Serde);
        derives.extend([quote! { Serialize }, quote! { Deserialize }]);
    }
    let default_attr = RustAttr::default();
    append_extra_derives(
        ctx.def,
        ctx.def_attr.unwrap_or(&default_attr),
        ctx.pkg_attr,
        ctx.config,
        &mut derives,
    )?;
    Ok(quote! { #[derive(#(#derives),*)] })
}

fn list_wrapper_derives(
    ctx: &NewtypeEmitContext<'_>,
    elem_caps: TraitCaps,
    imports: &mut BTreeSet<UsedImport>,
) -> Result<TokenStream, EmitError> {
    let mut derives = vec![quote! { Clone }, quote! { Debug }, quote! { PartialEq }];
    if elem_caps.eq {
        derives.push(quote! { Eq });
    }
    if elem_caps.hash {
        derives.push(quote! { Hash });
    }
    if cfg!(feature = "serde") {
        imports.insert(UsedImport::Serde);
        derives.extend([quote! { Serialize }, quote! { Deserialize }]);
    }
    let default_attr = RustAttr::default();
    append_extra_derives(
        ctx.def,
        ctx.def_attr.unwrap_or(&default_attr),
        ctx.pkg_attr,
        ctx.config,
        &mut derives,
    )?;
    Ok(quote! { #[derive(#(#derives),*)] })
}
