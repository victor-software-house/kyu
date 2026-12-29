//! Base-10 string `serde` codecs for `i128` and `u128`.
//!
//! Tagged enums in `serde` do not decode raw 128-bit ints, and JSON numbers
//! lose precision past 53 bits. String form keeps exact `CUE` ints in `no_std`.

#[cfg(feature = "serde")]
use core::fmt;

#[cfg(feature = "serde")]
use serde::{
    Deserializer, Serializer,
    de::{Error as DeError, Visitor},
};

#[cfg(feature = "serde")]
pub(crate) mod signed {
    use super::{DeError, Deserializer, Serializer, Visitor, fmt};

    pub(crate) fn serialize<S: Serializer>(value: &i128, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(value)
    }

    pub(crate) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<i128, D::Error> {
        struct SignedVisitor;

        impl Visitor<'_> for SignedVisitor {
            type Value = i128;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a base-10 signed 128-bit integer")
            }

            fn visit_str<E: DeError>(self, v: &str) -> Result<Self::Value, E> {
                v.parse::<i128>().map_err(E::custom)
            }

            fn visit_i64<E: DeError>(self, v: i64) -> Result<Self::Value, E> {
                Ok(i128::from(v))
            }

            fn visit_u64<E: DeError>(self, v: u64) -> Result<Self::Value, E> {
                Ok(i128::from(v))
            }
        }

        deserializer.deserialize_any(SignedVisitor)
    }
}

#[cfg(all(feature = "serde", feature = "alloc"))]
pub(crate) mod unsigned {
    use super::{DeError, Deserializer, Serializer, Visitor, fmt};

    pub(crate) fn serialize<S: Serializer>(value: &u128, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(value)
    }

    pub(crate) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<u128, D::Error> {
        struct UnsignedVisitor;

        impl Visitor<'_> for UnsignedVisitor {
            type Value = u128;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a base-10 unsigned 128-bit integer")
            }

            fn visit_str<E: DeError>(self, v: &str) -> Result<Self::Value, E> {
                v.parse::<u128>().map_err(E::custom)
            }

            fn visit_u64<E: DeError>(self, v: u64) -> Result<Self::Value, E> {
                Ok(u128::from(v))
            }

            fn visit_i64<E: DeError>(self, v: i64) -> Result<Self::Value, E> {
                u128::try_from(v).map_err(E::custom)
            }
        }

        deserializer.deserialize_any(UnsignedVisitor)
    }
}
