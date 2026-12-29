//! Splits tokens and reads strings in `@rust(...)` tags.

use std::collections::BTreeMap;

use kyu_ir::SourceSpan;

use super::attr_syntax;
use crate::ConfigError;

pub(super) fn parse_aliases_body(
    inner: &str,
    span: Option<&SourceSpan>,
    out: &mut BTreeMap<String, Vec<String>>,
) -> Result<(), ConfigError> {
    for part in split_top_level(inner, ',', span)? {
        let trimmed = part.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Some((variant, rhs)) = trimmed.split_once('=') else {
            return Err(attr_syntax(
                span,
                format!(r#"expected `key = "alias"` inside `aliases(...)`, found `{trimmed}`"#),
            ));
        };
        let key = variant.trim().to_owned();
        let aliases = parse_alias_rhs(rhs.trim(), span)?;
        out.entry(key).or_default().extend(aliases);
    }
    Ok(())
}

fn parse_alias_rhs(raw: &str, span: Option<&SourceSpan>) -> Result<Vec<String>, ConfigError> {
    if let Some(inner) = raw.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        return split_top_level(inner, ',', span)?
            .into_iter()
            .filter(|part| !part.trim().is_empty())
            .map(|part| parse_quoted_str(part.trim(), span))
            .collect();
    }
    Ok(vec![parse_quoted_str(raw, span)?])
}

pub(super) fn parse_call_entry<'a>(
    raw: &'a str,
    span: Option<&SourceSpan>,
) -> Result<Option<(&'a str, &'a str)>, ConfigError> {
    raw.split_once('(')
        .filter(|(head, _)| !head.contains('='))
        .map(|(head, after)| {
            after
                .strip_suffix(')')
                .map(|inner| (head.trim(), inner))
                .ok_or_else(|| attr_syntax(span, format!("unclosed `(` in `{raw}`")))
        })
        .transpose()
}

pub(super) fn parse_quoted_str(
    raw: &str,
    span: Option<&SourceSpan>,
) -> Result<String, ConfigError> {
    let inner = raw
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
        .ok_or_else(|| attr_syntax(span, format!("expected quoted string, found `{raw}`")))?;
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(ch) = chars.next() {
        match ch {
            '\\' => {
                let escaped = chars.next().ok_or_else(|| {
                    attr_syntax(span, "dangling backslash escape in string literal")
                })?;
                match escaped {
                    '"' => out.push('"'),
                    '\\' => out.push('\\'),
                    'n' => out.push('\n'),
                    't' => out.push('\t'),
                    other => {
                        return Err(attr_syntax(
                            span,
                            format!("unsupported escape `\\{other}` in string literal"),
                        ));
                    }
                }
            }
            '"' => {
                return Err(attr_syntax(span, r#"unexpected `"` inside string literal"#));
            }
            other => out.push(other),
        }
    }
    Ok(out)
}

pub(super) fn split_top_level<'a>(
    input: &'a str,
    sep: char,
    span: Option<&SourceSpan>,
) -> Result<Vec<&'a str>, ConfigError> {
    let mut parts = Vec::new();
    let mut start = 0usize;
    let mut paren_depth = 0usize;
    let mut bracket_depth = 0usize;
    let mut in_quotes = false;
    let mut escaped = false;

    for (idx, ch) in input.char_indices() {
        if in_quotes {
            match (escaped, ch) {
                (true, _) => escaped = false,
                (false, '\\') => escaped = true,
                (false, '"') => in_quotes = false,
                (false, _) => {}
            }
            continue;
        }
        match ch {
            '"' => in_quotes = true,
            '(' => paren_depth += 1,
            ')' => {
                paren_depth = paren_depth
                    .checked_sub(1)
                    .ok_or_else(|| attr_syntax(span, "unmatched `)`"))?;
            }
            '[' => bracket_depth += 1,
            ']' => {
                bracket_depth = bracket_depth
                    .checked_sub(1)
                    .ok_or_else(|| attr_syntax(span, "unmatched `]`"))?;
            }
            c if c == sep && paren_depth == 0 && bracket_depth == 0 => {
                parts.push(input.get(start..idx).unwrap_or_default().trim());
                start = idx + ch.len_utf8();
            }
            _ => {}
        }
    }

    if in_quotes || paren_depth != 0 || bracket_depth != 0 {
        return Err(attr_syntax(span, "unclosed delimiter in `@rust(...)`"));
    }

    parts.push(input.get(start..).unwrap_or_default().trim());
    Ok(parts)
}
