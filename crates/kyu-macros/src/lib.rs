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

use std::{
    env, fs,
    path::{Component, Path, PathBuf},
};

use kyu_config::Config;
use kyu_emit::emit_schema;
use kyu_pure::PureExtractor;
use proc_macro::TokenStream;
use proc_macro2::{Span, TokenStream as TokenStream2};
use quote::quote;
use syn::{
    Error as SynError, Ident, LitStr, Token,
    parse::{Parse, ParseStream},
};

/// Expands declarative `CUE` schema code inline in pure Rust.
///
/// Pass `file = "<path>"` relative to the calling crate's `CARGO_MANIFEST_DIR`.
#[proc_macro]
pub fn cue_include(input: TokenStream) -> TokenStream {
    let expanded = env::var_os("CARGO_MANIFEST_DIR").map_or_else(
        || {
            SynError::new(
                Span::call_site(),
                "`cue_include!` requires `CARGO_MANIFEST_DIR` to resolve schema paths",
            )
            .to_compile_error()
        },
        |dir| expand_cue_include_in(TokenStream2::from(input), Path::new(&dir)),
    );
    expanded.into()
}

struct IncludeSpec {
    file: LitStr,
}

impl Parse for IncludeSpec {
    fn parse(input: ParseStream<'_>) -> syn::Result<Self> {
        if input.is_empty() {
            return Err(SynError::new(
                input.span(),
                r#"`cue_include!` expects `file = "schemas/service.cue"`"#,
            ));
        }

        let mut file: Option<LitStr> = None;
        while !input.is_empty() {
            let key: Ident = input.parse()?;
            let _eq: Token![=] = input.parse()?;
            match key.to_string().as_str() {
                "file" => {
                    if file.is_some() {
                        return Err(SynError::new(key.span(), "duplicate `file` option"));
                    }
                    file = Some(input.parse()?);
                }
                other => {
                    return Err(SynError::new(
                        key.span(),
                        format!("unknown `cue_include!` option `{other}`; expected `file`"),
                    ));
                }
            }
            if input.peek(Token![,]) {
                let _comma: Token![,] = input.parse()?;
            } else if !input.is_empty() {
                return Err(input.error("expected `,` between `cue_include!` options"));
            }
        }

        file.map(|file| Self { file })
            .ok_or_else(|| SynError::new(input.span(), r#"`cue_include!` requires `file = "..."`"#))
    }
}

fn expand_cue_include_in(input: TokenStream2, base_dir: &Path) -> TokenStream2 {
    expand_cue_include_result(input, base_dir).unwrap_or_else(|err| err.to_compile_error())
}

fn expand_cue_include_result(input: TokenStream2, base_dir: &Path) -> syn::Result<TokenStream2> {
    let spec = syn::parse2::<IncludeSpec>(input)?;
    let raw_rel = spec.file.value();
    let span = spec.file.span();
    let resolved = resolve_relative_schema(base_dir, &raw_rel, span)?;
    let source = fs::read_to_string(&resolved)
        .map_err(|err| SynError::new(span, format!("failed to read `{raw_rel}`: {err}")))?;
    let schema = PureExtractor::new()
        .extract_source(&raw_rel, &source)
        .map_err(|err| SynError::new(span, err.to_string()))?;
    let module = emit_schema(&schema, &Config::default())
        .map_err(|err| SynError::new(span, err.to_string()))?;
    let body: TokenStream2 = module.source.parse().map_err(|err| {
        SynError::new(
            span,
            format!("`kyu-macros` failed to tokenize emitted output: {err}"),
        )
    })?;
    let resolved_lit = resolved.display().to_string();
    Ok(quote! {
        const _: &[u8] = include_bytes!(#resolved_lit);
        #body
    })
}

fn resolve_relative_schema(base_dir: &Path, raw_rel: &str, span: Span) -> syn::Result<PathBuf> {
    let rel = Path::new(raw_rel);
    let valid = !raw_rel.is_empty()
        && !rel.is_absolute()
        && rel
            .components()
            .all(|part| matches!(part, Component::Normal(_) | Component::CurDir));
    valid.then(|| base_dir.join(rel)).ok_or_else(|| {
        SynError::new(
            span,
            format!("`file` path `{raw_rel}` must be a non-empty path inside the crate root"),
        )
    })
}

#[cfg(test)]
mod tests;
