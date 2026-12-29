use rstest::rstest;

use super::*;

#[rstest]
fn byte_range_computes_length() {
    let range = ByteRange::new(1, 1, 4, 10);
    assert_eq!(range.byte_len(), 6);
}

#[rstest]
fn default_limits_have_expected_bounds() {
    let limits = ExtractLimits::default();
    assert_eq!(limits.deadline, Duration::from_secs(30));
    assert_eq!(limits.max_response_bytes, 32 * 1024 * 1024);
}

#[cfg(feature = "alloc")]
#[rstest]
fn empty_schema_uses_current_ir_version() {
    let schema = Schema::empty("v0.18.1");
    let id = SchemaId::new("#Service");
    assert_eq!(schema.ir_version, IR_VERSION);
    assert_eq!(id.as_str(), "#Service");
}

#[cfg(all(feature = "alloc", feature = "serde"))]
#[rstest]
fn schema_round_trips_through_json() {
    let mut schema = Schema::empty("pure");
    schema.roots.push(SchemaId::new("#Config"));
    let json = serde_json::to_string(&schema).expect("schema should serialize");
    let decoded: Schema = serde_json::from_str(&json).expect("schema should deserialize");
    assert_eq!(decoded, schema);
}
