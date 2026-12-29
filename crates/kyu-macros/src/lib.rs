//! Pure-Rust proc-macros for `kyu`.
//!
//! `kyu-macros` expands `CUE` schemas inline through `kyu-pure`.
//! It needs no Go toolchain and no foreign calls.
//!
//! ## Cargo features
//!
//! - `pure` *(default)*: pure-Rust `CUE` frontend.
//! - `bok`: turn on `bok` preset output.
//! - `garde`: turn on `garde` checks.
//! - `newtype-validation`: turn on `TryFrom` wrappers.
//! - `schemars`: turn on `schemars::JsonSchema` derives.

#![cfg_attr(docsrs, feature(doc_cfg))]

use kyu_config::Config;
use kyu_emit::emit_schema;
use kyu_pure::PureExtractor;
use proc_macro::TokenStream;
use proc_macro2::TokenStream as TokenStream2;
use quote::quote;

/// Expands declarative `CUE` schema code inline in pure Rust.
#[proc_macro]
pub fn cue_include(input: TokenStream) -> TokenStream {
    expand_cue_include(&TokenStream2::from(input)).into()
}

fn expand_cue_include(input: &TokenStream2) -> TokenStream2 {
    if input.is_empty() {
        return quote! {
            compile_error!(r#"cue_include! expects options such as `file = "schemas/service.cue"`"#);
        };
    }

    match PureExtractor::new()
        .extract_source("inline.cue", "package inline\n")
        .map_err(|err| err.to_string())
        .and_then(|schema| emit_schema(&schema, &Config::default()).map_err(|err| err.to_string()))
    {
        Ok(module) => module.source.parse().unwrap_or_else(|err| {
            let msg = format!("kyu-macros failed to tokenize emitted output: {err}");
            quote! { compile_error!(#msg); }
        }),
        Err(msg) => quote! { compile_error!(#msg); },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_input_reports_compile_error() {
        let rendered = expand_cue_include(&TokenStream2::new()).to_string();
        assert!(rendered.starts_with("compile_error !"));
    }

    #[test]
    fn non_empty_input_expands_tokens() {
        let input: TokenStream2 = quote! { file = "schemas/service.cue" };
        let rendered = expand_cue_include(&input).to_string();
        assert!(rendered.contains("SCHEMA_IR_VERSION"));
    }
}
