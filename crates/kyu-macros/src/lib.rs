//! Pure-Rust proc-macros for `kyu`.
//!
//! `kyu-macros` expands `CUE` schemas inline with `kyu-pure`.
//! It needs no Go toolchain and no foreign-function bridge.
//! Config loads from `Cargo.toml`, config files, and `KYU_*` env vars.
//! Rebuild anchors use `include_bytes!`, and probes keep editor completion
//! working.
//!
//! ## Cargo features
//!
//! - `pure` *(default)*: pure-Rust `CUE` frontend.
//! - `bok`: turn on `bok` preset output.
//! - `garde`: turn on `garde` checks.
//! - `newtype-validation`: turn on `TryFrom` wrappers.
//! - `schemars`: turn on `schemars::JsonSchema` derives.

#![cfg_attr(docsrs, feature(doc_cfg))]

mod model;
mod parse;
mod probes;

use std::{
    collections::BTreeSet,
    env, fs,
    path::{Component, Path, PathBuf},
};

use kyu_config::{CallerScope, EnvPolicy, Layout, discover};
use kyu_emit::emit_schema;
use kyu_ir::DiagnosticSeverity;
use kyu_pure::PureExtractor;
use proc_macro::TokenStream;
use proc_macro2::{Span, TokenStream as TokenStream2};
use quote::quote;
use syn::Error as SynError;

use crate::{model::IncludeSpec, parse::parse_include, probes::emit_probes};

/// Expands `CUE` schema code inline in pure Rust.
///
/// Pass `file = "<path>"` under `CARGO_MANIFEST_DIR`.
/// You can also pass `config`, `preset`, `validation`, `bool_mode`, `vis`,
/// `schemars`, `non_exhaustive`, `emit_docs`, `emit_defaults`, and
/// `unsupported_rule`.
///
/// Options load from `Cargo.toml` metadata, `kyu` config files, and `KYU_*`
/// env vars before inline flags apply.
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

fn expand_cue_include_in(input: TokenStream2, base_dir: &Path) -> TokenStream2 {
    let parsed = parse_include(input);
    let probe_tokens = emit_probes(&parsed.spec);

    if !parsed.errors.is_empty() {
        let errs = parsed.errors.iter().map(SynError::to_compile_error);
        return quote! {
            #probe_tokens
            #(#errs)*
        };
    }

    match expand_spec(&parsed.spec, base_dir) {
        Ok(body) => quote! {
            #probe_tokens
            #body
        },
        Err(err) => {
            let compile_err = err.to_compile_error();
            quote! {
                #probe_tokens
                #compile_err
            }
        }
    }
}

fn expand_spec(spec: &IncludeSpec, base_dir: &Path) -> syn::Result<TokenStream2> {
    let file_lit = spec.file.as_ref().ok_or_else(|| {
        SynError::new(
            spec.invocation_span.unwrap_or_else(Span::call_site),
            r#"`cue_include!` requires `file = "..."`"#,
        )
    })?;
    let raw_rel = file_lit.value();
    let span = file_lit.span();
    let resolved = resolve_relative_path(base_dir, &raw_rel, "file", span)?;
    let explicit_cfg = spec
        .config
        .as_ref()
        .map(|lit| resolve_relative_path(base_dir, &lit.value(), "config", lit.span()))
        .transpose()?;

    let discovered = discover(
        CallerScope::InCode,
        base_dir,
        explicit_cfg.as_deref(),
        EnvPolicy::Include,
    )
    .map_err(|err| SynError::new(span, format!("`kyu` config error: {err}")))?;

    let mut config = discovered.config;
    spec.apply_to(&mut config);
    // Inline macro expansion always renders one single module block.
    config.layout = Layout::SingleFile;

    let source = fs::read_to_string(&resolved)
        .map_err(|err| SynError::new(span, format!("failed to read `{raw_rel}`: {err}")))?;
    let schema = PureExtractor::new()
        .extract_source(&raw_rel, &source)
        .map_err(|err| {
            let guidance = if err.code() == "kyu.pure.unsupported_dynamic" {
                r#"; use `kyu::codegen` or the `kyu` CLI with `backend = "go"` for dynamic CUE"#
            } else {
                ""
            };
            SynError::new(span, format!("[{}] {err}{guidance}", err.code()))
        })?;

    if let Some(diag) = schema.diagnostics.iter().find(|diag| {
        matches!(diag.severity, DiagnosticSeverity::Error) || diag.code == "kyu.pure.empty_source"
    }) {
        let loc = diag.span.as_ref().map_or_else(
            || raw_rel.clone(),
            |s| format!("{}:{}:{}", s.file, s.range.line, s.range.column),
        );
        let guidance = if diag.code == "kyu.pure.unsupported_dynamic" {
            r#"; use `kyu::codegen` or the `kyu` CLI with `backend = "go"` for dynamic CUE"#
        } else {
            ""
        };
        return Err(SynError::new(
            span,
            format!("[{}] `{loc}`: {}{guidance}", diag.code, diag.message),
        ));
    }

    let module =
        emit_schema(&schema, &config).map_err(|err| SynError::new(span, err.to_string()))?;
    let body: TokenStream2 = module.source.parse().map_err(|err| {
        SynError::new(
            span,
            format!("`kyu-macros` failed to tokenize emitted output: {err}"),
        )
    })?;

    let mut tracked_paths = BTreeSet::new();
    tracked_paths.insert(resolved);
    for watched in discovered.watched_paths {
        if watched.is_file() {
            tracked_paths.insert(watched);
        }
    }
    let anchors = tracked_paths.iter().map(|path| {
        let lit = path.display().to_string();
        quote! { const _: &[u8] = include_bytes!(#lit); }
    });

    Ok(quote! {
        #(#anchors)*
        #body
    })
}

fn resolve_relative_path(
    base_dir: &Path,
    raw_rel: &str,
    label: &str,
    span: Span,
) -> syn::Result<PathBuf> {
    let rel = Path::new(raw_rel);
    let valid = !raw_rel.is_empty()
        && !rel.is_absolute()
        && rel
            .components()
            .all(|part| matches!(part, Component::Normal(_) | Component::CurDir));
    valid.then(|| base_dir.join(rel)).ok_or_else(|| {
        SynError::new(
            span,
            format!("`{label}` path `{raw_rel}` must be a non-empty path inside the crate root"),
        )
    })
}

#[cfg(test)]
mod tests;
