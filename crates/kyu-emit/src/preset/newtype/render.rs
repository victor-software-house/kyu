//! Token emission helpers for checked `TryFrom` newtype wrappers.

use std::collections::BTreeSet;

use kyu_config::Config;
use kyu_ir::Definition;
use proc_macro2::TokenStream;
use quote::quote;

use super::NewtypeCopy;
use crate::{
    EmitError,
    naming::make_type_ident,
    preset::is_schemars,
    rust_syntax::{TraitCaps, UsedImport, doc_attr_tokens},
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

/// Shared metadata for rendering a validated newtype struct and its error type.
pub(super) struct NewtypeRenderSpec<'a> {
    pub(super) def: &'a Definition,
    pub(super) type_name: &'a str,
    pub(super) inner_str: &'a str,
    pub(super) inner_ty: &'a TokenStream,
    pub(super) vis: &'a TokenStream,
    pub(super) docs_lines: &'a [String],
    pub(super) summary: &'a str,
    pub(super) cond: &'a TokenStream,
    pub(super) cross_module_default: CrossModuleDefault,
    pub(super) config: &'a Config,
}

/// Renders a `Copy` numeric newtype wrapper with `TryFrom`, `From`, `Display`,
/// and `Error`.
pub(super) fn render_copy_scalar_newtype(
    spec: &NewtypeRenderSpec<'_>,
    ord: ScalarOrd,
    imports: &mut BTreeSet<UsedImport>,
) -> Result<Vec<TokenStream>, EmitError> {
    let ident = make_type_ident(spec.type_name, &spec.def.cue_path, spec.def.span.as_ref())?;
    let err_name = format!("{}Error", spec.type_name);
    let err_ident = make_type_ident(&err_name, &spec.def.cue_path, spec.def.span.as_ref())?;
    let docs = doc_attr_tokens(
        spec.docs_lines,
        &format!("Validated `{}` (`{}`).", spec.type_name, spec.summary),
        spec.config,
    );
    let err_doc = format!(" Validation error for [`{}`].", spec.type_name);
    let display_fmt = format!("{} {{}} violates {}", spec.type_name, spec.summary);
    imports.insert(UsedImport::Fmt);
    imports.insert(UsedImport::StdError);
    let derives = wrapper_derives(ord, NewtypeCopy::Copy, spec.config, imports);
    let err_derives = match ord {
        ScalarOrd::Total => quote! { #[derive(Clone, Copy, Debug, PartialEq, Eq)] },
        ScalarOrd::Float => quote! { #[derive(Clone, Copy, Debug, PartialEq)] },
    };
    let serde_attr = serde_try_from_attr(spec.inner_str);
    let vis = spec.vis;
    let inner_ty = spec.inner_ty;
    let cond = spec.cond;

    let super_ctor = matches!(
        spec.cross_module_default,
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

    Ok(vec![
        quote! {
            #docs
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
    ])
}

/// Renders an owned string newtype wrapper with `as_str`, `into_inner`,
/// `TryFrom`, `From`, `Display`, and `Error`.
pub(super) fn render_string_newtype(
    spec: &NewtypeRenderSpec<'_>,
    imports: &mut BTreeSet<UsedImport>,
) -> Result<Vec<TokenStream>, EmitError> {
    let ident = make_type_ident(spec.type_name, &spec.def.cue_path, spec.def.span.as_ref())?;
    let err_name = format!("{}Error", spec.type_name);
    let err_ident = make_type_ident(&err_name, &spec.def.cue_path, spec.def.span.as_ref())?;
    let docs = doc_attr_tokens(
        spec.docs_lines,
        &format!("Validated `{}` (`{}`).", spec.type_name, spec.summary),
        spec.config,
    );
    let err_doc = format!(" Validation error for [`{}`].", spec.type_name);
    let display_fmt = format!("{} length {{}} violates {}", spec.type_name, spec.summary);
    imports.insert(UsedImport::Fmt);
    imports.insert(UsedImport::StdError);
    let derives = wrapper_derives(ScalarOrd::Total, NewtypeCopy::Owned, spec.config, imports);
    let serde_attr = serde_try_from_attr(spec.inner_str);
    let vis = spec.vis;
    let inner_ty = spec.inner_ty;
    let cond = spec.cond;

    let super_ctor = matches!(
        spec.cross_module_default,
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

    Ok(vec![
        quote! {
            #docs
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
    ])
}

/// Renders an owned list newtype wrapper with `as_slice`, `into_inner`,
/// `TryFrom`, `From`, `Display`, and `Error`.
pub(super) fn render_list_newtype(
    spec: &NewtypeRenderSpec<'_>,
    elem_ty: &TokenStream,
    elem_caps: TraitCaps,
    imports: &mut BTreeSet<UsedImport>,
) -> Result<Vec<TokenStream>, EmitError> {
    let ident = make_type_ident(spec.type_name, &spec.def.cue_path, spec.def.span.as_ref())?;
    let err_name = format!("{}Error", spec.type_name);
    let err_ident = make_type_ident(&err_name, &spec.def.cue_path, spec.def.span.as_ref())?;
    let docs = doc_attr_tokens(
        spec.docs_lines,
        &format!("Validated `{}` (`{}`).", spec.type_name, spec.summary),
        spec.config,
    );
    let err_doc = format!(" Validation error for [`{}`].", spec.type_name);
    let display_fmt = format!("{} (len {{}}) violates {}", spec.type_name, spec.summary);
    imports.insert(UsedImport::Fmt);
    imports.insert(UsedImport::StdError);
    let derives = list_wrapper_derives(elem_caps, spec.config, imports);
    let serde_attr = serde_try_from_attr(spec.inner_str);
    let vis = spec.vis;
    let inner_ty = spec.inner_ty;
    let cond = spec.cond;

    let super_ctor = matches!(
        spec.cross_module_default,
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

    Ok(vec![
        quote! {
            #docs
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
    ])
}

fn serde_try_from_attr(inner_str: &str) -> TokenStream {
    if cfg!(feature = "serde") {
        quote! { #[serde(try_from = #inner_str, into = #inner_str)] }
    } else {
        quote! {}
    }
}

fn wrapper_derives(
    ord: ScalarOrd,
    copy: NewtypeCopy,
    config: &Config,
    imports: &mut BTreeSet<UsedImport>,
) -> TokenStream {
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
    if is_schemars(config) {
        derives.push(quote! { schemars::JsonSchema });
    }
    quote! { #[derive(#(#derives),*)] }
}

fn list_wrapper_derives(
    elem_caps: TraitCaps,
    config: &Config,
    imports: &mut BTreeSet<UsedImport>,
) -> TokenStream {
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
    if is_schemars(config) {
        derives.push(quote! { schemars::JsonSchema });
    }
    quote! { #[derive(#(#derives),*)] }
}
