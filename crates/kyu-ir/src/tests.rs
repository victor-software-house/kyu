#[cfg(all(feature = "alloc", feature = "serde"))]
use alloc::string::ToString as _;
#[cfg(feature = "alloc")]
use alloc::{string::String, vec};

#[cfg(all(feature = "alloc", feature = "serde"))]
use insta::assert_snapshot;
use rstest::rstest;

use super::*;

#[rstest]
#[case::non_empty(3, 4, 12, 20, 8)]
#[case::empty(1, 1, 0, 0, 0)]
fn byte_range_computes_length(
    #[case] line: u32,
    #[case] column: u32,
    #[case] start: usize,
    #[case] end: usize,
    #[case] expected: usize,
) {
    let range = ByteRange::new(line, column, start, end);
    assert_eq!(range.byte_len(), expected);
}

#[rstest]
fn default_limits_have_expected_bounds() {
    let limits = ExtractLimits::default();
    assert_eq!(limits.deadline, Duration::from_secs(30));
    assert_eq!(limits.max_response_bytes, 32 * 1024 * 1024);
}

#[cfg(feature = "alloc")]
fn sample_port_def(id: SchemaId) -> Definition {
    Definition {
        id,
        cue_path: String::from("service.#Service.port"),
        rust_stem: String::from("ServicePort"),
        docs: vec![String::from("Listening TCP port.")],
        span: Some(SourceSpan {
            file: String::from("schemas/service.cue"),
            range: ByteRange::new(5, 2, 42, 74),
        }),
        attributes: vec![],
        deprecated: None,
        rules: vec![],
        shape: Shape::Primitive {
            scalar: Scalar::Int,
            numeric_bounds: Some(NumericBounds {
                int_min: Some(IntBound {
                    limit: 1,
                    edge: BoundEdge::Inclusive,
                }),
                int_max: Some(IntBound {
                    limit: 65_535,
                    edge: BoundEdge::Inclusive,
                }),
                float_min: None,
                float_max: None,
            }),
            string_rules: None,
        },
    }
}

#[cfg(feature = "alloc")]
fn sample_string_def(id: SchemaId) -> Definition {
    Definition {
        id,
        cue_path: String::from("string"),
        rust_stem: String::from("String"),
        docs: vec![],
        span: None,
        attributes: vec![],
        deprecated: None,
        rules: vec![],
        shape: Shape::Primitive {
            scalar: Scalar::String,
            numeric_bounds: None,
            string_rules: Some(StringRules {
                min_chars: Some(1),
                max_chars: None,
                non_empty: true,
                patterns: vec![String::from("^[a-z][a-z0-9-]*$")],
                negated_patterns: vec![],
            }),
        },
    }
}

#[cfg(feature = "alloc")]
fn sample_format_def(id: SchemaId) -> Definition {
    Definition {
        id,
        cue_path: String::from("service.#Format"),
        rust_stem: String::from("Format"),
        docs: vec![String::from("Output wire format.")],
        span: None,
        attributes: vec![RawAttribute {
            name: String::from("rust"),
            body: String::from(r#"aliases(yaml = "yml")"#),
            span: None,
        }],
        deprecated: None,
        rules: vec![],
        shape: Shape::Disjunction(DisjunctionShape {
            form: DisjunctionForm::StringEnum,
            tag_field: None,
            branches: vec![
                DisjunctionBranch {
                    schema_id: SchemaId::new("service.#Format.0"),
                    is_default: true,
                    literal: Some(Literal::String {
                        text: String::from("json"),
                    }),
                    docs: vec![],
                    attributes: vec![],
                },
                DisjunctionBranch {
                    schema_id: SchemaId::new("service.#Format.1"),
                    is_default: false,
                    literal: Some(Literal::String {
                        text: String::from("yaml"),
                    }),
                    docs: vec![],
                    attributes: vec![],
                },
            ],
        }),
    }
}

#[cfg(feature = "alloc")]
fn sample_service_def(
    id: SchemaId,
    port_id: SchemaId,
    str_id: SchemaId,
    format_id: SchemaId,
) -> Definition {
    Definition {
        id,
        cue_path: String::from("service.#Service"),
        rust_stem: String::from("Service"),
        docs: vec![String::from("API service config.")],
        span: None,
        attributes: vec![],
        deprecated: None,
        rules: vec![],
        shape: Shape::Struct(StructShape {
            openness: StructOpenness::Closed,
            fields: vec![
                StructField {
                    name: String::from("port"),
                    schema_id: port_id,
                    optional: false,
                    required: true,
                    nullable: false,
                    default_literal: Some(Literal::Int { number: 8080 }),
                    docs: vec![String::from("TCP port.")],
                    span: None,
                    attributes: vec![],
                },
                StructField {
                    name: String::from("host"),
                    schema_id: str_id.clone(),
                    optional: true,
                    required: false,
                    nullable: false,
                    default_literal: None,
                    docs: vec![String::from("Optional host override.")],
                    span: None,
                    attributes: vec![],
                },
                StructField {
                    name: String::from("proxy"),
                    schema_id: str_id,
                    optional: false,
                    required: true,
                    nullable: true,
                    default_literal: None,
                    docs: vec![String::from("Required nullable proxy.")],
                    span: None,
                    attributes: vec![],
                },
                StructField {
                    name: String::from("format"),
                    schema_id: format_id,
                    optional: false,
                    required: true,
                    nullable: false,
                    default_literal: None,
                    docs: vec![],
                    span: None,
                    attributes: vec![],
                },
            ],
            patterns: vec![],
            embeddings: vec![],
        }),
    }
}

#[cfg(feature = "alloc")]
fn sample_schema() -> Schema {
    let mut schema = Schema::empty("v0.18.1");
    schema.module_path = Some(String::from("example.com/service"));
    schema.packages.push(PackageRecord {
        name: String::from("service"),
        import_path: String::from("example.com/service"),
        docs: vec![String::from("Service runtime schema.")],
        attributes: vec![],
    });

    let port_id = SchemaId::new("service.#Service.port");
    let str_id = SchemaId::new("builtin.string");
    let format_id = SchemaId::new("service.#Format");
    let svc_id = SchemaId::new("service.#Service");

    schema.insert_definition(sample_port_def(port_id.clone()));
    schema.insert_definition(sample_string_def(str_id.clone()));
    schema.insert_definition(sample_format_def(format_id.clone()));
    schema.insert_definition(sample_service_def(
        svc_id.clone(),
        port_id,
        str_id,
        format_id,
    ));
    schema.roots.push(svc_id);
    schema
}

#[cfg(feature = "alloc")]
#[rstest]
fn schema_id_exposes_raw_str() {
    let id = SchemaId::new("service.#Limits");
    assert_eq!(id.as_str(), "service.#Limits");
}

#[cfg(feature = "alloc")]
#[rstest]
#[case::optional_non_nullable("host", true, false)]
#[case::required_nullable("proxy", false, true)]
#[case::required_non_nullable("port", false, false)]
fn struct_field_optionality_and_nullability_stay_distinct(
    #[case] field_name: &str,
    #[case] expected_optional: bool,
    #[case] expected_nullable: bool,
) {
    let schema = sample_schema();
    let svc = schema
        .definition(&SchemaId::new("service.#Service"))
        .expect("service definition should exist");
    let Shape::Struct(def) = &svc.shape else {
        panic!("expected struct shape");
    };
    let field = def
        .fields
        .iter()
        .find(|entry| entry.name == field_name)
        .expect("field should exist");
    assert_eq!(field.optional, expected_optional);
    assert_eq!(field.nullable, expected_nullable);
}

#[cfg(all(feature = "alloc", feature = "serde"))]
#[rstest]
fn schema_round_trips_and_matches_golden_json() {
    let schema = sample_schema();
    let json = serde_json::to_string_pretty(&schema).expect("schema should serialize");
    let decoded: Schema = serde_json::from_str(&json).expect("schema should deserialize");
    assert_eq!(decoded, schema);
    assert_snapshot!("sample_schema_ir", json);
}

#[cfg(all(feature = "alloc", feature = "serde"))]
#[rstest]
#[case::min_i128(Literal::Int { number: i128::MIN })]
#[case::zero_i128(Literal::Int { number: 0 })]
#[case::max_u128(Literal::Uint { number: u128::MAX })]
fn wire_int_literal_round_trips(#[case] literal: Literal) {
    let json = serde_json::to_string(&literal).expect("literal should serialize");
    let decoded: Literal = serde_json::from_str(&json).expect("literal should round-trip");
    assert_eq!(decoded, literal);
}

#[cfg(feature = "serde")]
#[rstest]
#[case::u64_positive(r#"{"limit":65535,"edge":"inclusive"}"#, 65_535, BoundEdge::Inclusive)]
#[case::i64_negative(r#"{"limit":-42,"edge":"exclusive"}"#, -42, BoundEdge::Exclusive)]
#[case::decimal_min(
    r#"{"limit":"-170141183460469231731687303715884105728","edge":"inclusive"}"#,
    i128::MIN,
    BoundEdge::Inclusive
)]
fn int_bound_deserializes_strings_and_json_numbers(
    #[case] raw: &str,
    #[case] expected_limit: i128,
    #[case] expected_edge: BoundEdge,
) {
    let bound: IntBound = serde_json::from_str(raw).expect("bound should deserialize");
    assert_eq!(bound.limit, expected_limit);
    assert_eq!(bound.edge, expected_edge);
}

#[cfg(all(feature = "alloc", feature = "serde"))]
#[rstest]
#[case::json_u64(r#"{"literal":"uint","number":1024}"#, 1024)]
#[case::decimal_max(
    r#"{"literal":"uint","number":"340282366920938463463374607431768211455"}"#,
    u128::MAX
)]
fn uint_literal_deserializes_strings_and_json_numbers(#[case] raw: &str, #[case] expected: u128) {
    let decoded: Literal = serde_json::from_str(raw).expect("uint literal should deserialize");
    assert_eq!(decoded, Literal::Uint { number: expected });
}

#[cfg(feature = "serde")]
#[rstest]
#[case::non_numeric(r#"{"limit":"nope","edge":"inclusive"}"#)]
#[case::overflow(r#"{"limit":"9999999999999999999999999999999999999999","edge":"inclusive"}"#)]
fn int_bound_rejects_malformed_inputs(#[case] raw: &str) {
    let err = serde_json::from_str::<IntBound>(raw).expect_err("malformed bound must fail");
    assert!(err.is_data());
}

#[cfg(all(feature = "alloc", feature = "serde"))]
#[rstest]
#[case::non_numeric(r#"{"literal":"uint","number":"nope"}"#)]
#[case::negative_number(r#"{"literal":"uint","number":-1}"#)]
fn uint_literal_rejects_malformed_inputs(#[case] raw: &str) {
    let err = serde_json::from_str::<Literal>(raw).expect_err("malformed uint literal must fail");
    assert!(err.is_data());
}

#[cfg(all(feature = "alloc", feature = "serde"))]
#[rstest]
fn schema_deserialization_rejects_mismatched_definition_key() {
    let raw = r#"{"ir_version":1,"cue_version":"v0.18.1","definitions":{"A":{"id":"B","cue_path":"A","rust_stem":"A","shape":{"shape":"any"}}},"roots":[],"diagnostics":[]}"#;
    let err = serde_json::from_str::<Schema>(raw).expect_err("mismatched key/id must fail");
    assert_snapshot!(
        err.to_string(),
        @"definition map key `A` does not match nested definition id `B` at line 1 column 125"
    );
}
