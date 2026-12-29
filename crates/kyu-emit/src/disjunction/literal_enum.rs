//! Literal enums and JSON codecs.

use std::collections::BTreeSet;

use kyu_config::{AttrScope, RustAttr, parse_rust_attributes};
use kyu_ir::{Definition, DisjunctionBranch, DisjunctionShape, Literal};
#[cfg(feature = "serde")]
use proc_macro2::Literal as ProcLiteral;
use proc_macro2::{Ident, TokenStream};
use quote::quote;

#[cfg(feature = "serde")]
use crate::rust_syntax::UsedImport;
use crate::{
    EmitError,
    emitter::ModuleEmitter,
    naming::{allocate_unique_name, make_type_ident, to_pascal_case},
    preset::{EnumDefault, EnumDeriveMode, is_schemars, schemars},
    rust_syntax::{deprecated_attr_tokens, doc_attr_tokens},
};

/// Resolves every branch of a literal enum to its final `(branch, literal,
/// ident)`.
pub(crate) fn resolve_literal_enum_variants<'a>(
    def: &Definition,
    disj: &'a DisjunctionShape,
) -> Result<Vec<(&'a DisjunctionBranch, Literal, Ident)>, EmitError> {
    let mut used_names = BTreeSet::new();
    let mut entries = Vec::with_capacity(disj.branches.len());
    for (idx, branch) in disj.branches.iter().enumerate() {
        let lit = branch.literal.clone().unwrap_or(Literal::Null);
        let branch_attr = parse_rust_attributes(AttrScope::Field, &branch.attributes)?;
        let stem = branch_attr
            .name
            .unwrap_or_else(|| literal_variant_stem(&lit, idx));
        let unique_name = allocate_unique_name(&stem, &mut used_names);
        let var_ident = make_type_ident(&unique_name, &def.cue_path, def.span.as_ref())?;
        entries.push((branch, lit, var_ident));
    }
    Ok(entries)
}

impl ModuleEmitter<'_> {
    pub(crate) fn emit_literal_enum(
        &mut self,
        def: &Definition,
        disj: &DisjunctionShape,
        type_name: &str,
        def_attr: &RustAttr,
        rule_notes: &[String],
    ) -> Result<(), EmitError> {
        let ident = make_type_ident(type_name, &def.cue_path, def.span.as_ref())?;
        let vis = self.item_vis_tokens(def_attr);
        let mut docs_lines = def.docs.clone();
        docs_lines.extend(rule_notes.iter().cloned());
        let docs = doc_attr_tokens(
            &docs_lines,
            &format!("Generated `{}` literal enum.", def.cue_path),
            self.config,
        );
        let deprecated = deprecated_attr_tokens(def.deprecated.as_deref());
        let default_derive =
            if self.config.emit_defaults && disj.branches.iter().any(|branch| branch.is_default) {
                EnumDefault::DeriveDefault
            } else {
                EnumDefault::None
            };
        let derives = self.enum_derives(
            def,
            def_attr,
            EnumDeriveMode::CopyCustomCodec,
            default_derive,
        )?;
        let non_exhaustive = self.non_exhaustive_attr(def_attr);
        let entries = resolve_literal_enum_variants(def, disj)?;

        let variant_tokens: Vec<TokenStream> = entries
            .iter()
            .map(|(branch, lit, var_ident)| {
                let fallback = format!("Literal `{}` variant.", literal_summary(lit));
                let var_docs = doc_attr_tokens(&branch.docs, &fallback, self.config);
                let default_attr = if branch.is_default && self.config.emit_defaults {
                    quote! { #[default] }
                } else {
                    quote! {}
                };
                quote! {
                    #var_docs
                    #default_attr
                    #var_ident
                }
            })
            .collect();

        self.declarations.push(quote! {
            #docs
            #deprecated
            #derives
            #non_exhaustive
            #vis enum #ident {
                #(#variant_tokens,)*
            }
        });

        #[cfg(feature = "serde")]
        self.emit_literal_enum_serde(def, &ident, type_name, &entries)?;

        if is_schemars(self.config) {
            let literals: Vec<Literal> = entries.iter().map(|(_, lit, _)| lit.clone()).collect();
            let schema_impl = schemars::emit_literal_enum_json_schema(
                def,
                &ident,
                type_name,
                &literals,
                &mut self.imports,
            )?;
            self.declarations.push(schema_impl);
        }
        Ok(())
    }

    #[cfg(feature = "serde")]
    fn emit_literal_enum_serde(
        &mut self,
        def: &Definition,
        ident: &Ident,
        type_name: &str,
        entries: &[(&DisjunctionBranch, Literal, Ident)],
    ) -> Result<(), EmitError> {
        self.imports.insert(UsedImport::Serde);
        let mut ser_arms = Vec::with_capacity(entries.len());
        for (_, lit, var_ident) in entries {
            let call = serialize_literal_tokens(def, lit)?;
            ser_arms.push(quote! { Self::#var_ident => #call });
        }
        self.declarations.push(quote! {
            impl Serialize for #ident {
                fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
                where
                    S: serde::Serializer,
                {
                    match self {
                        #(#ser_arms,)*
                    }
                }
            }
        });

        let all_i64 = entries.iter().all(
            |(_, lit, _)| matches!(lit, Literal::Int { number } if i64::try_from(*number).is_ok()),
        );
        let de_body = if all_i64 {
            let arms: Vec<TokenStream> = entries
                .iter()
                .filter_map(|(_, lit, var_ident)| {
                    let Literal::Int { number } = lit else {
                        return None;
                    };
                    let val = i64::try_from(*number).ok()?;
                    let pat = ProcLiteral::i64_unsuffixed(val);
                    Some(quote! { #pat => Ok(Self::#var_ident) })
                })
                .collect();
            let err_fmt = format!("unexpected `{type_name}` literal: {{other}}");
            quote! {
                let value = i64::deserialize(deserializer)?;
                match value {
                    #(#arms,)*
                    other => Err(serde::de::Error::custom(format!(#err_fmt))),
                }
            }
        } else {
            self.imports.insert(UsedImport::JsonDynamic);
            let mut checks = Vec::with_capacity(entries.len());
            for (_, lit, var_ident) in entries {
                let cond = json_value_match_expr(def, lit)?;
                checks.push(quote! {
                    if #cond {
                        return Ok(Self::#var_ident);
                    }
                });
            }
            let err_fmt = format!("unexpected `{type_name}` literal: {{value}}");
            quote! {
                let value = JsonValue::deserialize(deserializer)?;
                #(#checks)*
                Err(serde::de::Error::custom(format!(#err_fmt)))
            }
        };
        self.declarations.push(quote! {
            impl<'de> Deserialize<'de> for #ident {
                fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
                where
                    D: serde::Deserializer<'de>,
                {
                    #de_body
                }
            }
        });
        Ok(())
    }
}

pub(crate) fn literal_variant_stem(literal: &Literal, idx: usize) -> String {
    match literal {
        Literal::Null => String::from("Null"),
        Literal::Bool { flag: true } => String::from("True"),
        Literal::Bool { flag: false } => String::from("False"),
        Literal::Int { number } if *number < 0 => format!("Neg{}", number.unsigned_abs()),
        Literal::Int { number } => format!("V{number}"),
        Literal::Uint { number } => format!("V{number}"),
        Literal::Float { decimal } => format!("F{}", to_pascal_case(decimal)),
        Literal::String { text } => to_pascal_case(text),
        Literal::Bytes { bytes: _ } => format!("Bytes{idx}"),
    }
}

fn literal_summary(literal: &Literal) -> String {
    match literal {
        Literal::Null => String::from("null"),
        Literal::Bool { flag } => flag.to_string(),
        Literal::Int { number } => number.to_string(),
        Literal::Uint { number } => number.to_string(),
        Literal::Float { decimal } => decimal.clone(),
        Literal::String { text } => format!(r#""{text}""#),
        Literal::Bytes { bytes } => format!("{} bytes", bytes.len()),
    }
}

#[cfg(feature = "serde")]
fn serialize_literal_tokens(def: &Definition, literal: &Literal) -> Result<TokenStream, EmitError> {
    match literal {
        Literal::Null => Ok(quote! { serializer.serialize_unit() }),
        Literal::Bool { flag } => Ok(quote! { serializer.serialize_bool(#flag) }),
        Literal::Int { number } => Ok(i64::try_from(*number).map_or_else(
            |_| {
                let lit = ProcLiteral::i128_unsuffixed(*number);
                quote! { serializer.serialize_i128(#lit) }
            },
            |val| {
                let lit = ProcLiteral::i64_unsuffixed(val);
                quote! { serializer.serialize_i64(#lit) }
            },
        )),
        Literal::Uint { number } => Ok(u64::try_from(*number).map_or_else(
            |_| {
                let lit = ProcLiteral::u128_unsuffixed(*number);
                quote! { serializer.serialize_u128(#lit) }
            },
            |val| {
                let lit = ProcLiteral::u64_unsuffixed(val);
                quote! { serializer.serialize_u64(#lit) }
            },
        )),
        Literal::Float { decimal } => {
            let val = parse_finite_f64(def, decimal)?;
            let lit = ProcLiteral::f64_unsuffixed(val);
            Ok(quote! { serializer.serialize_f64(#lit) })
        }
        Literal::String { text } => Ok(quote! { serializer.serialize_str(#text) }),
        Literal::Bytes { bytes } => Ok(quote! { serializer.serialize_bytes(&[#(#bytes),*]) }),
    }
}

#[cfg(feature = "serde")]
fn json_value_match_expr(def: &Definition, literal: &Literal) -> Result<TokenStream, EmitError> {
    match literal {
        Literal::Null => Ok(quote! { value.is_null() }),
        Literal::Bool { flag } => Ok(quote! { value.as_bool() == Some(#flag) }),
        Literal::Int { number } => match (i64::try_from(*number), u64::try_from(*number)) {
            (Ok(val), _) => {
                let lit = ProcLiteral::i64_unsuffixed(val);
                Ok(quote! { value.as_i64() == Some(#lit) })
            }
            (Err(_), Ok(val)) => {
                let lit = ProcLiteral::u64_unsuffixed(val);
                Ok(quote! { value.as_u64() == Some(#lit) })
            }
            (Err(_), Err(_)) => Err(EmitError::unsupported_literal(
                def,
                format!("integer literal `{number}` exceeds JSON 64-bit range"),
            )),
        },
        Literal::Uint { number } => match u64::try_from(*number) {
            Ok(val) => {
                let lit = ProcLiteral::u64_unsuffixed(val);
                Ok(quote! { value.as_u64() == Some(#lit) })
            }
            Err(err) => Err(EmitError::unsupported_literal(
                def,
                format!("unsigned literal `{number}` exceeds JSON 64-bit range: {err}"),
            )),
        },
        Literal::Float { decimal } => {
            let val = parse_finite_f64(def, decimal)?;
            let lit = ProcLiteral::f64_unsuffixed(val);
            Ok(quote! { value.as_f64() == Some(#lit) })
        }
        Literal::String { text } => Ok(quote! { value.as_str() == Some(#text) }),
        Literal::Bytes { bytes } => {
            let elems: Vec<TokenStream> = bytes
                .iter()
                .map(|b| {
                    let lit = ProcLiteral::u64_unsuffixed(u64::from(*b));
                    quote! { Some(#lit) }
                })
                .collect();
            let len = bytes.len();
            Ok(quote! {
                value.as_array().is_some_and(|arr| {
                    arr.len() == #len
                        && arr.iter().map(|v| v.as_u64()).eq([#(#elems),*])
                })
            })
        }
    }
}

#[cfg(feature = "serde")]
fn parse_finite_f64(def: &Definition, decimal: &str) -> Result<f64, EmitError> {
    decimal
        .parse::<f64>()
        .ok()
        .filter(|val| val.is_finite())
        .ok_or_else(|| {
            EmitError::unsupported_literal(
                def,
                format!("float literal `{decimal}` is not representable as a finite `f64`"),
            )
        })
}
