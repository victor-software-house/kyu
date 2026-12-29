//! Decimal math for `CUE` bounds.

use core::cmp::Ordering;

/// Parsed decimal number.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Decimal {
    negative: bool,
    digits: String,
    exp: i64,
}

impl Decimal {
    pub(crate) fn parse(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        let (negative, rest) = trimmed.strip_prefix('-').map_or_else(
            || (false, trimmed.strip_prefix('+').unwrap_or(trimmed)),
            |stripped| (true, stripped),
        );
        let (mantissa, exp_part) = rest
            .split_once(['e', 'E'])
            .map_or((rest, None), |(m, e)| (m, Some(e)));
        let parsed_exp: i64 = match exp_part {
            Some(raw_exp) => raw_exp.parse().ok()?,
            None => 0,
        };
        let (int_part, frac_part) = mantissa
            .split_once('.')
            .map_or((mantissa, ""), |(i, f)| (i, f));
        let valid_digits = (!int_part.is_empty() || !frac_part.is_empty())
            && int_part.bytes().all(|b| b.is_ascii_digit())
            && frac_part.bytes().all(|b| b.is_ascii_digit());
        valid_digits.then_some(())?;
        let mut combined = String::with_capacity(int_part.len() + frac_part.len());
        combined.push_str(int_part);
        combined.push_str(frac_part);
        let without_leading = combined.trim_start_matches('0');
        let leading_zeros = combined.len().saturating_sub(without_leading.len());
        let trimmed_digits = without_leading.trim_end_matches('0');
        if trimmed_digits.is_empty() {
            Some(Self {
                negative: false,
                digits: String::new(),
                exp: 0,
            })
        } else {
            let int_len = i64::try_from(int_part.len()).ok()?;
            let lead = i64::try_from(leading_zeros).ok()?;
            let exp = int_len.checked_sub(lead)?.checked_add(parsed_exp)?;
            Some(Self {
                negative,
                digits: trimmed_digits.to_owned(),
                exp,
            })
        }
    }

    const fn is_zero(&self) -> bool {
        self.digits.is_empty()
    }
}

impl Ord for Decimal {
    fn cmp(&self, other: &Self) -> Ordering {
        if self.is_zero() && other.is_zero() {
            return Ordering::Equal;
        }
        match (self.negative, other.negative) {
            (true, false) => Ordering::Less,
            (false, true) => Ordering::Greater,
            (neg, _) => {
                let mag = self
                    .exp
                    .cmp(&other.exp)
                    .then_with(|| self.digits.cmp(&other.digits));
                if neg { mag.reverse() } else { mag }
            }
        }
    }
}

impl PartialOrd for Decimal {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

pub(crate) fn cmp_decimal_str(left: &str, right: &str) -> Option<Ordering> {
    Some(Decimal::parse(left)?.cmp(&Decimal::parse(right)?))
}
