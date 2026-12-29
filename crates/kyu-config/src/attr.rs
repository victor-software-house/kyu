//! Strict `@rust(...)` attribute parsing, scope checks, and conflict detection.

use std::collections::BTreeMap;

use kyu_ir::{RawAttribute, SourceSpan};

use crate::{BoolMode, ConfigError, Visibility, error::closest_key};

const KNOWN_ATTR_KEYS: &[&str] = &[
    "name",
    "vis",
    "derive",
    "enum_style",
    "tag",
    "content",
    "aliases",
    "non_exhaustive",
    "newtype",
    "skip",
    "type",
    "bool_mode",
    "default",
    "box",
    "arc",
];

/// Attachment scope of a `@rust(...)` attribute.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AttrScope {
    /// Package-level `@rust(...)` declaration.
    Package,
    /// Top-level or nested `#Def` definition.
    Definition,
    /// Individual struct field or disjunction branch.
    Field,
}

/// Serde representation selected via `@rust(enum_style = "...")`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, bok::EnumStr)]
#[cfg_attr(feature = "serde", bok(serde))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "schema", schemars(rename_all = "kebab-case"))]
pub enum EnumTagStyle {
    /// Externally tagged enum (Serde default).
    External,
    /// Internally tagged enum (`#[serde(tag = "...")]`).
    Internal,
    /// Adjacently tagged enum (`#[serde(tag = "...", content = "...")]`).
    Adjacent,
    /// Untagged enum (`#[serde(untagged)]`).
    Untagged,
}

/// Default override parsed from `@rust(default)` or `@rust(default = "fn")`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AttrDefault {
    /// Use `Default::default()`.
    TraitDefault,
    /// Call a named zero-argument function path.
    FunctionPath(String),
}

/// Indirection wrapper selected via `@rust(box)` or `@rust(arc)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FieldIndirection {
    /// Wrap field type in `Box<T>`.
    Box,
    /// Wrap field type in `Arc<T>`.
    Arc,
}

/// Parsed `@rust(...)` overrides attached to a package, definition, or field.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RustAttr {
    /// Explicit Rust identifier override (`@rust(name = "...")`).
    pub name: Option<String>,
    /// Visibility override (`@rust(vis = "pub(crate)")`).
    pub vis: Option<Visibility>,
    /// Extra derives appended via `@rust(derive(Hash, PartialOrd))`.
    pub derives: Vec<String>,
    /// Serde enum tagging style (`@rust(enum_style = "...")`).
    pub enum_style: Option<EnumTagStyle>,
    /// Tag field override (`@rust(tag = "...")`).
    pub tag: Option<String>,
    /// Adjacent content key override (`@rust(content = "...")`).
    pub content: Option<String>,
    /// Variant or field serde/EnumStr aliases (`@rust(aliases(yaml = "yml"))`).
    pub aliases: BTreeMap<String, Vec<String>>,
    /// Emit `#[non_exhaustive]` (`@rust(non_exhaustive)`).
    pub non_exhaustive: bool,
    /// Emit a distinct Rust newtype (`@rust(newtype)`).
    pub newtype: bool,
    /// Omit a field from Rust codegen (`@rust(skip)`).
    pub skip: bool,
    /// Replace field Rust type (`@rust(type = "url::Url")`).
    pub type_override: Option<String>,
    /// Override boolean setter style (`@rust(bool_mode = "param")`).
    pub bool_mode: Option<BoolMode>,
    /// Override default value behavior (`@rust(default)` or `@rust(default =
    /// "fn")`).
    pub default_override: Option<AttrDefault>,
    /// Explicit field indirection (`@rust(box)` or `@rust(arc)`).
    pub indirection: Option<FieldIndirection>,
}

/// Parses one `@rust(...)` [`RawAttribute`] under `scope`.
///
/// # Errors
///
/// Returns [`ConfigError::AttrSyntax`], [`ConfigError::AttrUnknownKey`], or
/// [`ConfigError::AttrConflict`] carrying the attribute's [`SourceSpan`].
pub fn parse_rust_attr(scope: AttrScope, raw: &RawAttribute) -> Result<RustAttr, ConfigError> {
    let mut parsed = RustAttr::default();
    let entries = split_top_level(raw.body.trim(), ',', raw.span.as_ref())?;
    for entry in entries {
        if entry.is_empty() {
            continue;
        }
        apply_entry(scope, entry, raw.span.as_ref(), &mut parsed)?;
    }
    validate_attr(scope, &parsed, raw.span.as_ref())?;
    Ok(parsed)
}

/// Parses and merges every `@rust(...)` attribute in `attrs` under `scope`.
///
/// Non-`rust` attributes are ignored.
///
/// # Errors
///
/// Returns [`ConfigError`] on invalid syntax, unknown keys, or conflicts across
/// merged `@rust(...)` attributes.
pub fn parse_rust_attributes(
    scope: AttrScope,
    attrs: &[RawAttribute],
) -> Result<RustAttr, ConfigError> {
    let mut merged = RustAttr::default();
    let mut last_span: Option<SourceSpan> = None;
    for raw in attrs.iter().filter(|attr| attr.name == "rust") {
        let next = parse_rust_attr(scope, raw)?;
        last_span.clone_from(&raw.span);
        merge_attrs(&mut merged, next, raw.span.as_ref())?;
    }
    validate_attr(scope, &merged, last_span.as_ref())?;
    Ok(merged)
}

fn apply_entry(
    scope: AttrScope,
    entry: &str,
    span: Option<&SourceSpan>,
    out: &mut RustAttr,
) -> Result<(), ConfigError> {
    let trimmed = entry.trim();
    match parse_call_entry(trimmed, span)? {
        Some((key, rest)) => apply_call_entry(scope, key, rest, span, out),
        None => match trimmed.split_once('=') {
            Some((raw_key, raw_val)) => {
                apply_kv_entry(scope, raw_key.trim(), raw_val.trim(), span, out)
            }
            None => apply_flag_entry(scope, trimmed, span, out),
        },
    }
}

fn apply_flag_entry(
    scope: AttrScope,
    key: &str,
    span: Option<&SourceSpan>,
    out: &mut RustAttr,
) -> Result<(), ConfigError> {
    match key {
        "bool_param" => Err(attr_conflict(
            span,
            r#"`bool_param` is removed; use `bool_mode = "param"` instead"#,
        )),
        "non_exhaustive" => {
            require_scope(scope, key, &[AttrScope::Definition], span)?;
            out.non_exhaustive = true;
            Ok(())
        }
        "newtype" => {
            require_scope(scope, key, &[AttrScope::Definition], span)?;
            out.newtype = true;
            Ok(())
        }
        "skip" => {
            require_scope(scope, key, &[AttrScope::Field], span)?;
            out.skip = true;
            Ok(())
        }
        "default" => {
            require_scope(scope, key, &[AttrScope::Field], span)?;
            out.default_override = Some(AttrDefault::TraitDefault);
            Ok(())
        }
        "box" => {
            require_scope(scope, key, &[AttrScope::Field], span)?;
            set_indirection(out, FieldIndirection::Box, span)
        }
        "arc" => {
            require_scope(scope, key, &[AttrScope::Field], span)?;
            set_indirection(out, FieldIndirection::Arc, span)
        }
        other => Err(unknown_attr_key(other, span)),
    }
}

fn apply_kv_entry(
    scope: AttrScope,
    key: &str,
    raw_val: &str,
    span: Option<&SourceSpan>,
    out: &mut RustAttr,
) -> Result<(), ConfigError> {
    let text = parse_quoted_str(raw_val, span)?;
    match key {
        "bool_param" => Err(attr_conflict(
            span,
            r#"`bool_param` is removed; use `bool_mode = "param"` instead"#,
        )),
        "name" => {
            require_scope(scope, key, &[AttrScope::Definition, AttrScope::Field], span)?;
            out.name = Some(text);
            Ok(())
        }
        "vis" => {
            let parsed = text
                .parse::<Visibility>()
                .map_err(|err| attr_syntax(span, format!("invalid `vis` value `{text}`: {err}")))?;
            out.vis = Some(parsed);
            Ok(())
        }
        "enum_style" => {
            require_scope(scope, key, &[AttrScope::Definition], span)?;
            let parsed = text.parse::<EnumTagStyle>().map_err(|err| {
                attr_syntax(span, format!("invalid `enum_style` value `{text}`: {err}"))
            })?;
            out.enum_style = Some(parsed);
            Ok(())
        }
        "tag" => {
            require_scope(scope, key, &[AttrScope::Definition], span)?;
            out.tag = Some(text);
            Ok(())
        }
        "content" => {
            require_scope(scope, key, &[AttrScope::Definition], span)?;
            out.content = Some(text);
            Ok(())
        }
        "type" => {
            require_scope(scope, key, &[AttrScope::Field], span)?;
            out.type_override = Some(text);
            Ok(())
        }
        "bool_mode" => {
            let parsed = text.parse::<BoolMode>().map_err(|err| {
                attr_syntax(span, format!("invalid `bool_mode` value `{text}`: {err}"))
            })?;
            out.bool_mode = Some(parsed);
            Ok(())
        }
        "default" => {
            require_scope(scope, key, &[AttrScope::Field], span)?;
            out.default_override = Some(AttrDefault::FunctionPath(text));
            Ok(())
        }
        other => Err(unknown_attr_key(other, span)),
    }
}

fn apply_call_entry(
    scope: AttrScope,
    key: &str,
    inner: &str,
    span: Option<&SourceSpan>,
    out: &mut RustAttr,
) -> Result<(), ConfigError> {
    match key {
        "derive" => {
            require_scope(
                scope,
                key,
                &[AttrScope::Package, AttrScope::Definition],
                span,
            )?;
            for item in split_top_level(inner, ',', span)? {
                let path = item.trim();
                if path.is_empty() {
                    continue;
                }
                out.derives.push(path.to_owned());
            }
            Ok(())
        }
        "aliases" => {
            require_scope(scope, key, &[AttrScope::Definition, AttrScope::Field], span)?;
            parse_aliases_body(inner, span, &mut out.aliases)
        }
        other => Err(unknown_attr_key(other, span)),
    }
}

fn parse_aliases_body(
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

fn set_indirection(
    out: &mut RustAttr,
    next: FieldIndirection,
    span: Option<&SourceSpan>,
) -> Result<(), ConfigError> {
    match out.indirection {
        Some(prev) if prev != next => Err(attr_conflict(
            span,
            "`box` and `arc` cannot both be set on the same field",
        )),
        _ => {
            out.indirection = Some(next);
            Ok(())
        }
    }
}

fn merge_attrs(
    target: &mut RustAttr,
    next: RustAttr,
    span: Option<&SourceSpan>,
) -> Result<(), ConfigError> {
    if let Some(name) = next.name {
        target.name = Some(name);
    }
    if let Some(vis) = next.vis {
        target.vis = Some(vis);
    }
    target.derives.extend(next.derives);
    if let Some(style) = next.enum_style {
        target.enum_style = Some(style);
    }
    if let Some(tag) = next.tag {
        target.tag = Some(tag);
    }
    if let Some(content) = next.content {
        target.content = Some(content);
    }
    for (variant, aliases) in next.aliases {
        target.aliases.entry(variant).or_default().extend(aliases);
    }
    target.non_exhaustive |= next.non_exhaustive;
    target.newtype |= next.newtype;
    target.skip |= next.skip;
    if let Some(type_override) = next.type_override {
        target.type_override = Some(type_override);
    }
    if let Some(bool_mode) = next.bool_mode {
        target.bool_mode = Some(bool_mode);
    }
    if let Some(default_override) = next.default_override {
        target.default_override = Some(default_override);
    }
    if let Some(indirection) = next.indirection {
        set_indirection(target, indirection, span)?;
    }
    Ok(())
}

fn validate_attr(
    scope: AttrScope,
    attr: &RustAttr,
    span: Option<&SourceSpan>,
) -> Result<(), ConfigError> {
    match (attr.enum_style, attr.tag.is_some(), attr.content.is_some()) {
        (Some(EnumTagStyle::Untagged), true, _) | (Some(EnumTagStyle::Untagged), _, true) => {
            return Err(attr_conflict(
                span,
                r#"`enum_style = "untagged"` cannot combine with `tag` or `content`"#,
            ));
        }
        (Some(EnumTagStyle::External), true, _) | (Some(EnumTagStyle::External), _, true) => {
            return Err(attr_conflict(
                span,
                r#"`enum_style = "external"` cannot combine with `tag` or `content`"#,
            ));
        }
        (Some(EnumTagStyle::Internal), _, true) => {
            return Err(attr_conflict(
                span,
                r#"`enum_style = "internal"` cannot set `content`; use `enum_style = "adjacent"`"#,
            ));
        }
        (None, _, true) => {
            return Err(attr_conflict(
                span,
                r#"`content` requires `enum_style = "adjacent"`"#,
            ));
        }
        _ => {}
    }

    if matches!(scope, AttrScope::Field) && attr.skip && attr.type_override.is_some() {
        return Err(attr_conflict(
            span,
            "`skip` cannot combine with `type` on the same field",
        ));
    }

    Ok(())
}

fn require_scope(
    actual: AttrScope,
    key: &str,
    allowed: &[AttrScope],
    span: Option<&SourceSpan>,
) -> Result<(), ConfigError> {
    allowed
        .contains(&actual)
        .then_some(())
        .ok_or_else(|| attr_conflict(span, format!("`{key}` is not valid on {actual:?} scope")))
}

fn parse_call_entry<'a>(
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

fn parse_quoted_str(raw: &str, span: Option<&SourceSpan>) -> Result<String, ConfigError> {
    let inner = raw
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
        .ok_or_else(|| attr_syntax(span, format!("expected quoted string, found `{raw}`")))?;
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            let escaped = chars
                .next()
                .ok_or_else(|| attr_syntax(span, "dangling backslash escape in string literal"))?;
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
        } else {
            out.push(ch);
        }
    }
    Ok(out)
}

fn split_top_level<'a>(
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

fn unknown_attr_key(key: &str, span: Option<&SourceSpan>) -> ConfigError {
    ConfigError::AttrUnknownKey {
        key: key.to_owned(),
        hint: closest_key(key, KNOWN_ATTR_KEYS).map(str::to_owned),
        span: span.cloned(),
    }
}

fn attr_syntax(span: Option<&SourceSpan>, detail: impl Into<String>) -> ConfigError {
    ConfigError::AttrSyntax {
        detail: detail.into(),
        span: span.cloned(),
    }
}

fn attr_conflict(span: Option<&SourceSpan>, detail: impl Into<String>) -> ConfigError {
    ConfigError::AttrConflict {
        detail: detail.into(),
        span: span.cloned(),
    }
}
