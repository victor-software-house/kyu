//! Parses `CUE` numbers, predeclared bounds, and Rust names.

use kyu_ir::{BoundEdge, IntBound, NumericBounds, Scalar};

/// Sign for parsing a `CUE` integer literal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Sign {
    Positive,
    Negative,
}

/// Parses a `CUE` integer (decimal, hex, octal, binary, or `SI`/`IEC` scale)
/// into `i128`.
pub(crate) fn parse_signed_int(raw: &str, sign: Sign) -> Option<i128> {
    let cleaned = raw.replace('_', "");
    let unsigned = parse_unsigned_magnitude(&cleaned)?;
    match sign {
        Sign::Negative => {
            if unsigned == 1u128 << 127 {
                return Some(i128::MIN);
            }
            i128::try_from(unsigned).ok().and_then(i128::checked_neg)
        }
        Sign::Positive => i128::try_from(unsigned).ok(),
    }
}

/// Parses a non-negative `CUE` integer literal into `u128`.
pub(crate) fn parse_unsigned_int(raw: &str) -> Option<u128> {
    let cleaned = raw.replace('_', "");
    parse_unsigned_magnitude(&cleaned)
}

fn parse_unsigned_magnitude(cleaned: &str) -> Option<u128> {
    cleaned
        .strip_prefix("0x")
        .or_else(|| cleaned.strip_prefix("0X"))
        .and_then(|hex| u128::from_str_radix(hex, 16).ok())
        .or_else(|| {
            cleaned
                .strip_prefix("0o")
                .or_else(|| cleaned.strip_prefix("0O"))
                .and_then(|oct| u128::from_str_radix(oct, 8).ok())
        })
        .or_else(|| {
            cleaned
                .strip_prefix("0b")
                .or_else(|| cleaned.strip_prefix("0B"))
                .and_then(|bin| u128::from_str_radix(bin, 2).ok())
        })
        .or_else(|| {
            split_si_multiplier(cleaned)
                .and_then(|(digits, mult)| apply_decimal_multiplier(digits, mult))
        })
        .or_else(|| cleaned.parse::<u128>().ok())
}

fn split_si_multiplier(text: &str) -> Option<(&str, u128)> {
    const SUFFIXES: &[(&str, u128)] = &[
        ("Pi", 1u128 << 50),
        ("Ti", 1u128 << 40),
        ("Gi", 1u128 << 30),
        ("Mi", 1u128 << 20),
        ("Ki", 1u128 << 10),
        ("P", 1_000_000_000_000_000),
        ("T", 1_000_000_000_000),
        ("G", 1_000_000_000),
        ("M", 1_000_000),
        ("K", 1_000),
    ];
    SUFFIXES
        .iter()
        .find_map(|&(suffix, mult)| text.strip_suffix(suffix).map(|head| (head, mult)))
}

fn apply_decimal_multiplier(digits: &str, mult: u128) -> Option<u128> {
    match digits.split_once('.') {
        None => digits.parse::<u128>().ok()?.checked_mul(mult),
        Some((whole_str, frac_str)) => {
            let whole =
                if whole_str.is_empty() { 0u128 } else { whole_str.parse::<u128>().ok()? };
            let frac_digits = u32::try_from(frac_str.len()).ok()?;
            let denom = 10u128.checked_pow(frac_digits)?;
            let frac = if frac_str.is_empty() { 0u128 } else { frac_str.parse::<u128>().ok()? };
            let whole_scaled = whole.checked_mul(mult)?;
            let frac_num = frac.checked_mul(mult)?;
            (frac_num % denom == 0)
                .then(|| whole_scaled.checked_add(frac_num / denom))
                .flatten()
        }
    }
}

/// Maps `CUE` predeclared scalar names to `(Scalar, Option<NumericBounds>)`.
pub(crate) fn predeclared_scalar(name: &str) -> Option<(Scalar, Option<NumericBounds>)> {
    match name {
        "bool" => Some((Scalar::Bool, None)),
        "null" => Some((Scalar::Null, None)),
        "string" => Some((Scalar::String, None)),
        "bytes" => Some((Scalar::Bytes, None)),
        "int" => Some((Scalar::Int, None)),
        "uint" | "uint128" => Some((Scalar::Uint, Some(int_range(Some(0), None)))),
        "float" | "float64" | "float32" => Some((Scalar::Float, None)),
        "number" => Some((Scalar::Number, None)),
        "int8" => Some((
            Scalar::Int,
            Some(int_range(
                Some(i128::from(i8::MIN)),
                Some(i128::from(i8::MAX)),
            )),
        )),
        "int16" => Some((
            Scalar::Int,
            Some(int_range(
                Some(i128::from(i16::MIN)),
                Some(i128::from(i16::MAX)),
            )),
        )),
        "int32" => Some((
            Scalar::Int,
            Some(int_range(
                Some(i128::from(i32::MIN)),
                Some(i128::from(i32::MAX)),
            )),
        )),
        "int64" => Some((
            Scalar::Int,
            Some(int_range(
                Some(i128::from(i64::MIN)),
                Some(i128::from(i64::MAX)),
            )),
        )),
        "int128" => Some((
            Scalar::Int,
            Some(int_range(Some(i128::MIN), Some(i128::MAX))),
        )),
        "uint8" => Some((
            Scalar::Uint,
            Some(int_range(Some(0), Some(i128::from(u8::MAX)))),
        )),
        "uint16" => Some((
            Scalar::Uint,
            Some(int_range(Some(0), Some(i128::from(u16::MAX)))),
        )),
        "uint32" => Some((
            Scalar::Uint,
            Some(int_range(Some(0), Some(i128::from(u32::MAX)))),
        )),
        "uint64" => Some((
            Scalar::Uint,
            Some(int_range(Some(0), Some(i128::from(u64::MAX)))),
        )),
        "rune" => Some((Scalar::Uint, Some(int_range(Some(0), Some(0x10_ffff))))),
        _ => None,
    }
}

fn int_range(min: Option<i128>, max: Option<i128>) -> NumericBounds {
    NumericBounds {
        int_min: min.map(|limit| IntBound {
            limit,
            edge: BoundEdge::Inclusive,
        }),
        int_max: max.map(|limit| IntBound {
            limit,
            edge: BoundEdge::Inclusive,
        }),
        float_min: None,
        float_max: None,
    }
}

/// Turns a `CUE` path into a `UpperCamelCase` Rust name.
pub(crate) fn to_rust_stem(cue_name: &str) -> String {
    let mut out = String::new();
    for segment in cue_name.split(['.', '_', '-']) {
        let trimmed = segment.trim_start_matches('#');
        let mut chars = trimmed.chars();
        if let Some(first) = chars.next() {
            for upper in first.to_uppercase() {
                out.push(upper);
            }
            out.extend(chars);
        }
    }
    if out.is_empty() { String::from("Anonymous") } else { out }
}
