//! Turns concrete `CUE` files into JSON (for `.cue` configs).

use std::{collections::BTreeSet, fmt::Write as _};

use rscue_core::{FileId, Span, Spanned as _, VecDiagnosticSink};
use rscue_parser::{
    AstArena, Decl, DeclId, Expr, ExprId, FieldConstraint, FieldLabelKind, UnaryOp,
};

use crate::{
    PureExtractError, collect_diagnostics,
    literal::{Sign, parse_signed_int, parse_unsigned_int},
    span::LineIndex,
};

/// Evaluates a concrete `CUE` file into a JSON object string.
///
/// Supports structs, lists, strings, numbers, booleans, and `null`.
/// Dynamic code returns [`PureExtractError::UnsupportedDynamic`].
///
/// # Errors
///
/// Fails on syntax errors or dynamic code that needs `kyu-go`.
pub fn eval_concrete_json(file: &str, source: &str) -> Result<String, PureExtractError> {
    let mut sink = VecDiagnosticSink::new();
    let (parsed, arena) = rscue_parser::parse_file(FileId::new(0), source, &mut sink);
    let _ = collect_diagnostics(file, source, sink.into_diagnostics())?;

    let lines = LineIndex::new(file, source);
    if !arena.import_decls(parsed.imports).is_empty() {
        return Err(PureExtractError::UnsupportedDynamic {
            file: file.to_owned(),
            detail: String::from("imports in CUE config files require the `go` backend"),
            span: Some(lines.source_span(parsed.span)),
        });
    }

    let mut out = String::new();
    write_decls_object(
        file,
        &arena,
        &lines,
        arena.decl_list(parsed.decls),
        &mut out,
    )?;
    Ok(out)
}

fn write_decls_object(
    file: &str,
    arena: &AstArena,
    lines: &LineIndex<'_>,
    decls: &[DeclId],
    out: &mut String,
) -> Result<(), PureExtractError> {
    out.push('{');
    let mut first = true;
    let mut seen = BTreeSet::new();
    for &decl_id in decls {
        match arena.decl(decl_id) {
            Decl::Field(field_id) => {
                let field = arena.field(*field_id);
                let Some(key) = resolve_concrete_key(file, arena, lines, field, &mut seen)? else {
                    continue;
                };
                if !first {
                    out.push(',');
                }
                first = false;
                write_json_string(key, out);
                out.push(':');
                write_expr(file, arena, lines, field.value, out)?;
            }
            Decl::Attr(_) => {}
            Decl::Ellipsis(decl) => {
                return Err(dynamic(file, lines, decl.span, "open ellipsis in data"));
            }
            Decl::Let(decl) => {
                return Err(dynamic(file, lines, decl.span, "`let` binding in data"));
            }
            Decl::Embedding(decl) => {
                return Err(dynamic(file, lines, decl.span, "embedding in data"));
            }
            Decl::Bad(span) => {
                return Err(PureExtractError::Parse {
                    file: file.to_owned(),
                    message: String::from("invalid declaration"),
                    span: Some(lines.source_span(*span)),
                });
            }
        }
    }
    out.push('}');
    Ok(())
}

fn resolve_concrete_key<'a>(
    file: &str,
    arena: &'a AstArena,
    lines: &LineIndex<'_>,
    field: &rscue_parser::Field,
    seen: &mut BTreeSet<&'a str>,
) -> Result<Option<&'a str>, PureExtractError> {
    let labels = arena.field_labels(field.labels);
    let label = match labels {
        [] => return Ok(None),
        [only] => only,
        _ => return Err(dynamic(file, lines, field.span, "nested shorthand label")),
    };
    if matches!(
        label.constraint,
        FieldConstraint::Optional | FieldConstraint::Required
    ) {
        return Err(dynamic(
            file,
            lines,
            label.span,
            "optional or required field constraint in concrete data",
        ));
    }
    let key = match label.kind {
        FieldLabelKind::Ident(ident) => arena.str(ident.name),
        FieldLabelKind::String(lit) => arena.str(lit.value),
        FieldLabelKind::Interpolation(_)
        | FieldLabelKind::Dynamic(_)
        | FieldLabelKind::Pattern(_) => {
            return Err(dynamic(file, lines, label.span, "dynamic field label"));
        }
    };
    if matches!(label.kind, FieldLabelKind::Ident(_))
        && (key.starts_with('#') || key.starts_with('_'))
    {
        Ok(None)
    } else if seen.insert(key) {
        Ok(Some(key))
    } else {
        Err(dynamic(
            file,
            lines,
            field.span,
            "repeated field requires unification",
        ))
    }
}

fn write_expr(
    file: &str,
    arena: &AstArena,
    lines: &LineIndex<'_>,
    expr_id: ExprId,
    out: &mut String,
) -> Result<(), PureExtractError> {
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "only concrete JSON-compatible CUE expressions are valid here"
    )]
    match arena.expr(expr_id) {
        Expr::Null(_) => {
            out.push_str("null");
            Ok(())
        }
        Expr::Bool { value, span: _ } => {
            out.push_str(if *value { "true" } else { "false" });
            Ok(())
        }
        Expr::Int(lit) => {
            let num = parse_unsigned_int(arena.str(lit.raw))
                .ok_or_else(|| dynamic(file, lines, lit.span, "unsupported integer literal"))?;
            let _ = write!(out, "{num}");
            Ok(())
        }
        Expr::Float(lit) => {
            out.push_str(&normalize_json_float(arena.str(lit.raw)));
            Ok(())
        }
        Expr::String(lit) => {
            write_json_string(arena.str(lit.value), out);
            Ok(())
        }
        Expr::Unary {
            op: UnaryOp::Neg,
            expr,
            op_span: _,
            span,
        } => write_negated_literal(file, arena, lines, *expr, *span, out),
        Expr::Unary {
            op: UnaryOp::Plus | UnaryOp::Default,
            expr,
            op_span: _,
            span: _,
        } => write_expr(file, arena, lines, *expr, out),
        Expr::Paren { inner, span: _ } => write_expr(file, arena, lines, *inner, out),
        Expr::List(list) => {
            if list.ellipsis.is_some() {
                return Err(dynamic(
                    file,
                    lines,
                    list.span,
                    "open list ellipsis in data",
                ));
            }
            out.push('[');
            for (idx, &elem) in arena.expr_list(list.elems).iter().enumerate() {
                if idx > 0 {
                    out.push(',');
                }
                write_expr(file, arena, lines, elem, out)?;
            }
            out.push(']');
            Ok(())
        }
        Expr::Struct(st) => write_decls_object(file, arena, lines, arena.decl_list(st.decls), out),
        other => Err(dynamic(
            file,
            lines,
            other.span(),
            "dynamic expression in CUE data",
        )),
    }
}

fn write_negated_literal(
    file: &str,
    arena: &AstArena,
    lines: &LineIndex<'_>,
    expr: ExprId,
    span: Span,
    out: &mut String,
) -> Result<(), PureExtractError> {
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "only numeric literals are valid operands for unary negation in concrete data"
    )]
    match arena.expr(expr) {
        Expr::Int(lit) => {
            let num = parse_signed_int(arena.str(lit.raw), Sign::Negative)
                .ok_or_else(|| dynamic(file, lines, span, "unsupported signed integer"))?;
            let _ = write!(out, "{num}");
            Ok(())
        }
        Expr::Float(lit) => {
            out.push('-');
            out.push_str(&normalize_json_float(arena.str(lit.raw)));
            Ok(())
        }
        _ => Err(dynamic(file, lines, span, "non-literal unary expression")),
    }
}

fn normalize_json_float(raw: &str) -> String {
    let cleaned = raw.replace('_', "");
    let (mantissa, exp_sep, exp) = cleaned.split_once('e').map_or_else(
        || {
            cleaned
                .split_once('E')
                .map_or((cleaned.as_str(), "", ""), |(m, e)| (m, "E", e))
        },
        |(m, e)| (m, "e", e),
    );
    let mut out = String::with_capacity(cleaned.len() + 2);
    let trimmed = mantissa.trim_start_matches('0');
    if trimmed.is_empty() || trimmed.starts_with('.') {
        out.push('0');
    }
    out.push_str(trimmed);
    if trimmed.ends_with('.') {
        out.push('0');
    }
    out.push_str(exp_sep);
    out.push_str(exp);
    out
}

fn write_json_string(raw: &str, out: &mut String) {
    out.push('"');
    for ch in raw.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if u32::from(c) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

fn dynamic(file: &str, lines: &LineIndex<'_>, span: Span, detail: &str) -> PureExtractError {
    PureExtractError::UnsupportedDynamic {
        file: file.to_owned(),
        detail: detail.to_owned(),
        span: Some(lines.source_span(span)),
    }
}
