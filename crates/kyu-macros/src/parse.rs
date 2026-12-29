//! Error-recovering `syn 3` parser for `kyu::cue_include!`.

use kyu_config::{BoolMode, Preset, UnsupportedRule, ValidationMode, Visibility};
use proc_macro2::{Span, TokenStream as TokenStream2, TokenTree};
use syn::{
    Error as SynError, Ident, LitBool, LitStr, Token,
    parse::{ParseStream, Parser as _},
};

use crate::model::{IncludeSpec, OptionKey, ValueDomain};

/// Output of parsing `cue_include!` options.
pub(crate) struct ParsedInclude {
    /// Parsed options so far.
    pub(crate) spec: IncludeSpec,
    /// Parse errors with token spans.
    pub(crate) errors: Vec<SynError>,
}

/// Parses `cue_include!` options so partial input keeps editor probes working.
pub(crate) fn parse_include(input: TokenStream2) -> ParsedInclude {
    let mut spec = IncludeSpec::default();
    let mut errors = Vec::new();

    let parse_fn = |stream: ParseStream<'_>| -> syn::Result<()> {
        spec.invocation_span = Some(stream.span());
        if stream.is_empty() {
            errors.push(SynError::new(
                stream.span(),
                r#"`cue_include!` expects `file = "schemas/service.cue"`"#,
            ));
            return Ok(());
        }

        while !stream.is_empty() {
            parse_one_entry(stream, &mut spec, &mut errors);
            if stream.peek(Token![,]) {
                let _comma: Result<Token![,], _> = stream.parse();
            } else if !stream.is_empty() {
                errors.push(stream.error("expected `,` between `cue_include!` options"));
                skip_to_comma(stream);
            }
        }

        if spec.file.is_none() && errors.is_empty() {
            errors.push(SynError::new(
                spec.invocation_span.unwrap_or_else(Span::call_site),
                r#"`cue_include!` requires `file = "..."`"#,
            ));
        }
        Ok(())
    };

    if let Err(err) = parse_fn.parse2(input) {
        errors.push(err);
    }

    ParsedInclude { spec, errors }
}

fn parse_one_entry(stream: ParseStream<'_>, spec: &mut IncludeSpec, errors: &mut Vec<SynError>) {
    match stream.parse::<Ident>() {
        Err(_) => {
            errors.push(stream.error("expected option name inside `cue_include!`"));
            skip_to_comma(stream);
        }
        Ok(key) => parse_named_entry(&key, stream, spec, errors),
    }
}

fn parse_named_entry(
    key: &Ident,
    stream: ParseStream<'_>,
    spec: &mut IncludeSpec,
    errors: &mut Vec<SynError>,
) {
    match key.to_string().parse::<OptionKey>() {
        Err(_) => {
            spec.partial_keys.push(key.clone());
            errors.push(SynError::new(
                key.span(),
                format!(
                    "unknown `cue_include!` option `{key}`; expected `file`, `config`, `preset`, `validation`, `bool_mode`, `vis`, `schemars`, `non_exhaustive`, `emit_docs`, `emit_defaults`, or `unsupported_rule`"
                ),
            ));
            skip_to_comma(stream);
        }
        Ok(known) => {
            spec.key_probes.push(key.clone());
            if stream.peek(Token![=]) {
                let _eq: Result<Token![=], _> = stream.parse();
                if let Err(err) = parse_option_arg(known, key, stream, spec) {
                    errors.push(err);
                    skip_to_comma(stream);
                }
            } else {
                errors.push(SynError::new(
                    key.span(),
                    format!("expected `=` after `{key}`"),
                ));
                skip_to_comma(stream);
            }
        }
    }
}

fn parse_option_arg(
    known: OptionKey,
    key: &Ident,
    stream: ParseStream<'_>,
    spec: &mut IncludeSpec,
) -> syn::Result<()> {
    match known {
        OptionKey::File => set_once(&mut spec.file, stream.parse()?, key),
        OptionKey::Config => set_once(&mut spec.config, stream.parse()?, key),
        OptionKey::Preset => {
            let val = parse_keyword_or_str(
                stream,
                ValueDomain::Preset,
                spec,
                |raw| match raw {
                    "serde" => Some(Preset::Serde),
                    "bok" => Some(Preset::Bok),
                    _ => None,
                },
                "`serde` or `bok`",
            )?;
            set_once(&mut spec.preset, val, key)
        }
        OptionKey::Validation => {
            let val = parse_keyword_or_str(
                stream,
                ValueDomain::Validation,
                spec,
                |raw| match raw {
                    "none" => Some(ValidationMode::None),
                    "garde" => Some(ValidationMode::Garde),
                    "newtype" => Some(ValidationMode::Newtype),
                    _ => None,
                },
                "`none`, `garde`, or `newtype`",
            )?;
            set_once(&mut spec.validation, val, key)
        }
        OptionKey::BoolMode => {
            let val = parse_keyword_or_str(
                stream,
                ValueDomain::BoolMode,
                spec,
                |raw| match raw {
                    "flag" => Some(BoolMode::Flag),
                    "param" => Some(BoolMode::Param),
                    _ => None,
                },
                "`flag` or `param`",
            )?;
            set_once(&mut spec.bool_mode, val, key)
        }
        OptionKey::Vis => {
            let val = parse_visibility(stream)?;
            set_once(&mut spec.vis, val, key)
        }
        OptionKey::Schemars => {
            let lit: LitBool = stream.parse()?;
            set_once(&mut spec.schemars, lit.value, key)
        }
        OptionKey::NonExhaustive => {
            let lit: LitBool = stream.parse()?;
            set_once(&mut spec.non_exhaustive, lit.value, key)
        }
        OptionKey::EmitDocs => {
            let lit: LitBool = stream.parse()?;
            set_once(&mut spec.emit_docs, lit.value, key)
        }
        OptionKey::EmitDefaults => {
            let lit: LitBool = stream.parse()?;
            set_once(&mut spec.emit_defaults, lit.value, key)
        }
        OptionKey::UnsupportedRule => {
            let val = parse_keyword_or_str(
                stream,
                ValueDomain::UnsupportedRule,
                spec,
                |raw| match raw {
                    "warn" => Some(UnsupportedRule::Warn),
                    "error" => Some(UnsupportedRule::Error),
                    "comment" => Some(UnsupportedRule::Comment),
                    _ => None,
                },
                "`warn`, `error`, or `comment`",
            )?;
            set_once(&mut spec.unsupported_rule, val, key)
        }
    }
}

fn parse_keyword_or_str<T>(
    stream: ParseStream<'_>,
    domain: ValueDomain,
    spec: &mut IncludeSpec,
    map: impl FnOnce(&str) -> Option<T>,
    expected: &str,
) -> syn::Result<T> {
    if stream.peek(LitStr) {
        let lit: LitStr = stream.parse()?;
        let raw = lit.value();
        map(raw.as_str()).ok_or_else(|| {
            SynError::new(
                lit.span(),
                format!("unknown value `{raw}`; expected {expected}"),
            )
        })
    } else {
        let ident: Ident = stream.parse()?;
        let raw = ident.to_string();
        if let Some(parsed) = map(raw.as_str()) {
            spec.keyword_probes.push((domain, ident));
            Ok(parsed)
        } else {
            spec.partial_keywords.push((domain, ident.clone()));
            Err(SynError::new(
                ident.span(),
                format!("unknown value `{raw}`; expected {expected}"),
            ))
        }
    }
}

fn parse_visibility(stream: ParseStream<'_>) -> syn::Result<Visibility> {
    if stream.peek(LitStr) {
        let lit: LitStr = stream.parse()?;
        let raw = lit.value();
        raw.parse::<Visibility>().map_err(|err| {
            SynError::new(
                lit.span(),
                format!("invalid `vis` `{raw}`: {err}; expected `pub`, `pub(crate)`, or `private`"),
            )
        })
    } else if stream.peek(Token![pub]) {
        let _pub_tok: Token![pub] = stream.parse()?;
        Ok(Visibility::Pub)
    } else {
        let ident: Ident = stream.parse()?;
        let raw = ident.to_string();
        raw.parse::<Visibility>().map_err(|err| {
            SynError::new(
                ident.span(),
                format!(
                    r#"invalid `vis` `{raw}`: {err}; expected `pub`, `"pub(crate)"`, or `private`"#
                ),
            )
        })
    }
}

fn set_once<T>(slot: &mut Option<T>, value: T, key: &Ident) -> syn::Result<()> {
    if slot.is_some() {
        Err(SynError::new(
            key.span(),
            format!("duplicate `{key}` option"),
        ))
    } else {
        *slot = Some(value);
        Ok(())
    }
}

fn skip_to_comma(stream: ParseStream<'_>) {
    while !stream.is_empty() && !stream.peek(Token![,]) {
        if stream.parse::<TokenTree>().is_err() {
            break;
        }
    }
}
