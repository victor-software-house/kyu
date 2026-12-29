//! Name casing and keyword escapes for Rust code.

use core::mem;

use kyu_ir::SourceSpan;
use proc_macro2::{Ident, Span};

use crate::EmitError;

const UNESCAPABLE_KEYWORDS: &[&str] = &["self", "Self", "super", "crate"];

const RUST_2024_KEYWORDS: &[&str] = &[
    "abstract", "as", "async", "await", "become", "box", "break", "const", "continue", "do", "dyn",
    "else", "enum", "extern", "false", "final", "fn", "for", "gen", "if", "impl", "in", "let",
    "loop", "macro", "match", "mod", "move", "mut", "override", "priv", "pub", "ref", "return",
    "static", "struct", "trait", "true", "try", "type", "typeof", "unsafe", "unsized", "use",
    "virtual", "where", "while", "yield",
];

/// Converts a `CUE` name into `UpperCamelCase`.
#[must_use]
pub(crate) fn to_pascal_case(raw: &str) -> String {
    let words = split_words(raw);
    let mut out = String::new();
    for word in words {
        let mut chars = word.chars();
        if let Some(first) = chars.next() {
            for upper in first.to_uppercase() {
                out.push(upper);
            }
            for ch in chars {
                for lower in ch.to_lowercase() {
                    out.push(lower);
                }
            }
        }
    }
    if out.is_empty() {
        return String::from("Anonymous");
    }
    if out.chars().next().is_some_and(|ch| ch.is_ascii_digit()) {
        out.insert(0, 'V');
    }
    out
}

/// Converts a `CUE` name into `snake_case`.
#[must_use]
pub(crate) fn to_snake_case(raw: &str) -> String {
    let words = split_words(raw);
    let mut out = String::new();
    for (idx, word) in words.iter().enumerate() {
        if idx > 0 {
            out.push('_');
        }
        for ch in word.chars() {
            for lower in ch.to_lowercase() {
                out.push(lower);
            }
        }
    }
    if out.is_empty() {
        return String::from("field");
    }
    if out.chars().next().is_some_and(|ch| ch.is_ascii_digit()) {
        out.insert(0, '_');
    }
    out
}

/// Converts a name into `kebab-case`.
#[must_use]
pub(crate) fn to_kebab_case(raw: &str) -> String {
    to_snake_case(raw).replace('_', "-")
}

/// Returns a safe Rust type name.
pub(crate) fn make_type_ident(
    raw: &str,
    path: &str,
    span: Option<&SourceSpan>,
) -> Result<Ident, EmitError> {
    let sanitized = if UNESCAPABLE_KEYWORDS.contains(&raw) {
        format!("{raw}_")
    } else {
        raw.to_owned()
    };
    parse_ident(&sanitized, path, span)
}

/// Returns a safe Rust field or module name.
pub(crate) fn make_field_ident(
    raw: &str,
    path: &str,
    span: Option<&SourceSpan>,
) -> Result<Ident, EmitError> {
    if UNESCAPABLE_KEYWORDS.contains(&raw) {
        parse_ident(&format!("{raw}_"), path, span)
    } else if RUST_2024_KEYWORDS.contains(&raw) {
        Ok(Ident::new_raw(raw, Span::call_site()))
    } else {
        parse_ident(raw, path, span)
    }
}

/// Builds `default_<type>_<field>`.
#[must_use]
pub(crate) fn default_fn_name(type_name: &str, field_name: &str) -> String {
    let ty = to_snake_case(type_name);
    let field = to_snake_case(field_name);
    format!("default_{ty}_{field}")
}

/// Returns the `.rs` file name for a stem.
#[must_use]
pub(crate) fn module_file_name(stem: &str) -> String {
    let snake = to_snake_case(stem);
    let safe = if UNESCAPABLE_KEYWORDS.contains(&snake.as_str())
        || RUST_2024_KEYWORDS.contains(&snake.as_str())
    {
        format!("{snake}_mod")
    } else {
        snake
    };
    format!("{safe}.rs")
}

/// Returns the module name for a stem.
pub(crate) fn module_ident(stem: &str) -> Result<Ident, EmitError> {
    let file = module_file_name(stem);
    let name = file.strip_suffix(".rs").unwrap_or(&file);
    parse_ident(name, stem, None)
}

/// Returns the raw name without any `r#` prefix.
#[must_use]
pub(crate) fn raw_ident_name(ident: &Ident) -> String {
    let text = ident.to_string();
    text.strip_prefix("r#").unwrap_or(&text).to_owned()
}

fn parse_ident(name: &str, path: &str, span: Option<&SourceSpan>) -> Result<Ident, EmitError> {
    syn::parse_str::<Ident>(name).map_err(|err| EmitError::InvalidOverride {
        path: path.to_owned(),
        detail: format!("`{name}` is not a valid Rust identifier: {err}"),
        span: span.cloned(),
    })
}

fn split_words(raw: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut current = String::new();
    let chars: Vec<char> = raw.chars().collect();
    for (idx, &ch) in chars.iter().enumerate() {
        if !ch.is_alphanumeric() {
            flush_word(&mut words, &mut current);
            continue;
        }
        let prev = idx.checked_sub(1).and_then(|i| chars.get(i)).copied();
        let next = chars.get(idx + 1).copied();
        let starts_new = ch.is_uppercase()
            && prev.is_some_and(|p| {
                p.is_lowercase()
                    || p.is_ascii_digit()
                    || (p.is_uppercase() && next.is_some_and(char::is_lowercase))
            });
        if starts_new {
            flush_word(&mut words, &mut current);
        }
        current.push(ch);
    }
    flush_word(&mut words, &mut current);
    words
}

fn flush_word(words: &mut Vec<String>, current: &mut String) {
    if !current.is_empty() {
        words.push(mem::take(current));
    }
}
