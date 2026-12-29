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

use kyu_config::{Config, Preset, ValidationMode};
use kyu_emit::emit_schema;
use kyu_ir::DiagnosticSeverity;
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
/// Pass `file = "<path>"` relative to `CARGO_MANIFEST_DIR`, with optional
/// `preset = serde | bok` and `validation = none | garde | newtype`.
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
    preset: Option<Preset>,
    validation: Option<ValidationMode>,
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
        let mut preset: Option<Preset> = None;
        let mut validation: Option<ValidationMode> = None;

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
                "preset" => {
                    if preset.is_some() {
                        return Err(SynError::new(key.span(), "duplicate `preset` option"));
                    }
                    preset = Some(parse_preset_option(input)?);
                }
                "validation" => {
                    if validation.is_some() {
                        return Err(SynError::new(key.span(), "duplicate `validation` option"));
                    }
                    validation = Some(parse_validation_option(input)?);
                }
                other => {
                    return Err(SynError::new(
                        key.span(),
                        format!(
                            "unknown `cue_include!` option `{other}`; expected `file`, `preset`, or `validation`"
                        ),
                    ));
                }
            }
            if input.peek(Token![,]) {
                let _comma: Token![,] = input.parse()?;
            } else if !input.is_empty() {
                return Err(input.error("expected `,` between `cue_include!` options"));
            }
        }

        file.map(|file| Self {
            file,
            preset,
            validation,
        })
        .ok_or_else(|| SynError::new(input.span(), r#"`cue_include!` requires `file = "..."`"#))
    }
}

fn parse_word_or_str(input: ParseStream<'_>) -> syn::Result<(String, Span)> {
    if input.peek(LitStr) {
        let lit: LitStr = input.parse()?;
        Ok((lit.value(), lit.span()))
    } else {
        let ident: Ident = input.parse()?;
        Ok((ident.to_string(), ident.span()))
    }
}

fn parse_preset_option(input: ParseStream<'_>) -> syn::Result<Preset> {
    let (raw, span) = parse_word_or_str(input)?;
    match raw.as_str() {
        "serde" => Ok(Preset::Serde),
        "bok" => Ok(Preset::Bok),
        other => Err(SynError::new(
            span,
            format!("unknown `preset` `{other}`; expected `serde` or `bok`"),
        )),
    }
}

fn parse_validation_option(input: ParseStream<'_>) -> syn::Result<ValidationMode> {
    let (raw, span) = parse_word_or_str(input)?;
    match raw.as_str() {
        "none" => Ok(ValidationMode::None),
        "garde" => Ok(ValidationMode::Garde),
        "newtype" => Ok(ValidationMode::Newtype),
        other => Err(SynError::new(
            span,
            format!("unknown `validation` `{other}`; expected `none`, `garde`, or `newtype`"),
        )),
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
    if let Some(diag) = schema.diagnostics.iter().find(|diag| {
        matches!(diag.severity, DiagnosticSeverity::Error) || diag.code == "kyu.pure.empty_source"
    }) {
        return Err(SynError::new(
            span,
            format!("`{raw_rel}`: {}", diag.message),
        ));
    }
    let mut config = Config::default();
    if let Some(preset) = spec.preset {
        config.preset = preset;
    }
    if let Some(validation) = spec.validation {
        config.validation = validation;
    }
    let module =
        emit_schema(&schema, &config).map_err(|err| SynError::new(span, err.to_string()))?;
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
