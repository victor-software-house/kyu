//! Zero-runtime-byte IDE completion and hover-doc probes for `cue_include!`.
//!
//! Each recognized option key and keyword value is anchored at its exact caller
//! `Span` against a documented `fn` inside an anonymous `const _: fn()`.
//! Partial or unknown identifiers emit a glob-import recovery probe so
//! `rust-analyzer` offers live completion suggestions without any `#[allow]`.

use proc_macro2::TokenStream as TokenStream2;
use quote::{quote, quote_spanned};

use crate::model::{IncludeSpec, ValueDomain};

/// Emits anonymous dead-code IDE probes anchored on `spec`'s token spans.
pub(crate) fn emit_probes(spec: &IncludeSpec) -> TokenStream2 {
    if spec.key_probes.is_empty()
        && spec.keyword_probes.is_empty()
        && spec.partial_keys.is_empty()
        && spec.partial_keywords.is_empty()
    {
        return TokenStream2::new();
    }

    let key_refs = spec
        .key_probes
        .iter()
        .map(|ident| quote_spanned!(ident.span() => let _: fn() = options::#ident;));
    let keyword_refs = spec.keyword_probes.iter().map(|(domain, ident)| {
        let ns = domain_module(*domain);
        quote_spanned!(ident.span() => let _: fn() = #ns::#ident;)
    });
    let partial_key_refs = spec.partial_keys.iter().map(|ident| {
        quote_spanned!(ident.span() => {
            use options::*;
            let _ = #ident;
        })
    });
    let partial_keyword_refs = spec.partial_keywords.iter().map(|(domain, ident)| {
        let ns = domain_module(*domain);
        quote_spanned!(ident.span() => {
            use #ns::*;
            let _ = #ident;
        })
    });

    quote! {
        const _: fn() = || {
            mod options {
                /// Relative `.cue` schema file path under `CARGO_MANIFEST_DIR`.
                pub const fn file() {}
                /// Explicit relative `kyu` config file path under `CARGO_MANIFEST_DIR`.
                pub const fn config() {}
                /// Base derive preset (`serde` or `bok`).
                pub const fn preset() {}
                /// Runtime constraint preset (`none`, `garde`, or `newtype`).
                pub const fn validation() {}
                /// `bok` boolean setter style (`flag` or `param`).
                pub const fn bool_mode() {}
                /// Visibility for emitted items (`pub`, `"pub(crate)"`, or `private`).
                pub const fn vis() {}
                /// Emit `#[derive(schemars::JsonSchema)]` on generated types.
                pub const fn schemars() {}
                /// Emit `#[non_exhaustive]` on generated structs and enums.
                pub const fn non_exhaustive() {}
                /// Forward `CUE` doc comments into `///` rustdocs.
                pub const fn emit_docs() {}
                /// Emit `Default` / serde defaults from `*default | ...` rules.
                pub const fn emit_defaults() {}
                /// Policy for unmapped `CUE` constraints (`warn`, `error`, or `comment`).
                pub const fn unsupported_rule() {}
            }
            mod presets {
                /// Plain `serde::Serialize` and `serde::Deserialize` derives.
                pub const fn serde() {}
                /// First-class `bok` derives (`EnumStr`, `Builder`, `With`, `Getter`, `Partial`).
                pub const fn bok() {}
            }
            mod validations {
                /// Emit no runtime constraint validators.
                pub const fn none() {}
                /// Emit `#[derive(garde::Validate)]` and `#[garde(...)]` rules.
                pub const fn garde() {}
                /// Emit zero-dependency `TryFrom` validated newtypes.
                pub const fn newtype() {}
            }
            mod bool_modes {
                /// Zero-argument `bok` flag toggles (`.tls()` / `.without_tls()`).
                pub const fn flag() {}
                /// Explicit `bool` parameter setters (`#[bok(bool_param)]`).
                pub const fn param() {}
            }
            mod unsupported_rules {
                /// Record a non-fatal diagnostic for unmapped `CUE` rules.
                pub const fn warn() {}
                /// Fail expansion on any unmapped `CUE` rule.
                pub const fn error() {}
                /// Emit unmapped `CUE` rules as rustdoc notes.
                pub const fn comment() {}
            }
            let _: [fn(); 11] = [
                options::file,
                options::config,
                options::preset,
                options::validation,
                options::bool_mode,
                options::vis,
                options::schemars,
                options::non_exhaustive,
                options::emit_docs,
                options::emit_defaults,
                options::unsupported_rule,
            ];
            let _: [fn(); 2] = [presets::serde, presets::bok];
            let _: [fn(); 3] = [validations::none, validations::garde, validations::newtype];
            let _: [fn(); 2] = [bool_modes::flag, bool_modes::param];
            let _: [fn(); 3] = [
                unsupported_rules::warn,
                unsupported_rules::error,
                unsupported_rules::comment,
            ];
            #(#key_refs)*
            #(#keyword_refs)*
            #(#partial_key_refs)*
            #(#partial_keyword_refs)*
        };
    }
}

fn domain_module(domain: ValueDomain) -> TokenStream2 {
    match domain {
        ValueDomain::Preset => quote! { presets },
        ValueDomain::Validation => quote! { validations },
        ValueDomain::BoolMode => quote! { bool_modes },
        ValueDomain::UnsupportedRule => quote! { unsupported_rules },
    }
}
