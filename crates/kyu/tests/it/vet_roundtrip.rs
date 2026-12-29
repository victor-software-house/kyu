//! End-to-end `cue vet` round-trip tests across all `kyu` presets.
//!
//! Each test builds live `kyu::cue_include!` modules, runs values through Go
//! `CUE`, checks bad inputs, and tests `schemars` `$defs` and `garde` output.

use std::{collections::BTreeMap, fs};

use ctl_fixture::{fixtures, suite};
use insta::assert_snapshot;
use kyu::{
    Config, Preset, Validation,
    config::UnsupportedRule,
    emit::emit_schema,
    extract::{ExtractRequest, Extractor as _, GoExtractor, PureExtractor, VetRequest},
};
use rstest::rstest;
use schemars::JsonSchema;
use serde_json::Value as JsonValue;

fn service_cue_source() -> Result<String, String> {
    let tree = fixtures!("vet_roundtrip");
    let suite = suite!();
    let root = suite.scenario("vet_service_src").seed(&tree);
    fs::read_to_string(root.path().join("service.cue")).map_err(|err| err.to_string())
}

mod serde_mod {
    kyu::cue_include! {
        file = "tests/fixtures/vet_roundtrip/service.cue",
        preset = serde,
        validation = none,
    }
}

mod bok_plain_mod {
    kyu::cue_include! {
        file = "tests/fixtures/vet_roundtrip/service.cue",
        preset = bok,
        validation = none,
        bool_mode = flag,
    }
}

mod bok_newtype_mod {
    kyu::cue_include! {
        file = "tests/fixtures/vet_roundtrip/service.cue",
        preset = bok,
        validation = newtype,
        bool_mode = flag,
        schemars = true,
        unsupported_rule = comment,
    }
}

mod other_port_mod {
    kyu::cue_include! {
        file = "tests/fixtures/vet_roundtrip/other_port.cue",
        preset = serde,
        validation = newtype,
        schemars = true,
    }
}

#[derive(JsonSchema)]
#[expect(
    dead_code,
    reason = "compile-time container checking distinct schemars $defs keys"
)]
struct CombinedPorts {
    service_port: bok_newtype_mod::Port,
    other_port: other_port_mod::Port,
}

fn vet_service_json(json_bytes: &[u8]) -> Result<(), String> {
    let req = VetRequest::from_source(
        "tests/fixtures/vet_roundtrip/service.cue",
        service_cue_source()?,
        json_bytes.to_vec(),
    )
    .with_definition("#ServiceConfig");
    GoExtractor::new().vet(&req).map_err(|err| err.to_string())
}

#[rstest]
#[case::minimal_defaults(r#"{"name":"api","labels":{}}"#)]
#[case::full_yaml_alias(
    r#"{"name":"worker","port":9090,"rate":0.75,"tls":false,"format":"yml","host":"worker-1","proxy":"http://proxy:8080","labels":{"env":"prod"}}"#
)]
#[case::null_proxy(
    r#"{"name":"edge","port":443,"rate":1.0,"tls":true,"format":"json","proxy":null,"labels":{"tier":"front"}}"#
)]
fn valid_payloads_round_trip_through_all_compiled_presets_and_cue_vet(#[case] input: &str) {
    // 1. Plain `serde` preset.
    let serde_val: serde_mod::ServiceConfig =
        serde_json::from_str(input).expect("serde preset should parse valid payload");
    let serde_out = serde_json::to_vec(&serde_val).expect("serde preset should serialize");
    vet_service_json(&serde_out).expect("serde round-trip JSON must pass cue vet");

    // 2. Plain `bok` preset (`EnumStr`, `Builder`, `With`, `Getter`,
    //    `Partial`).
    let bok_val: bok_plain_mod::ServiceConfig =
        serde_json::from_str(input).expect("bok preset should parse valid payload");
    let bok_out = serde_json::to_vec(&bok_val).expect("bok preset should serialize");
    vet_service_json(&bok_out).expect("bok round-trip JSON must pass cue vet");

    // 3. `bok` + `newtype` + `schemars` preset.
    let nt_val: bok_newtype_mod::ServiceConfig =
        serde_json::from_str(input).expect("bok+newtype preset should parse valid payload");
    let nt_out = serde_json::to_vec(&nt_val).expect("bok+newtype preset should serialize");
    vet_service_json(&nt_out).expect("bok+newtype round-trip JSON must pass cue vet");

    // All three presets canonicalize the alias `"yml"` to `"yaml"` and agree on
    // the exact emitted JSON document.
    let serde_json_val: JsonValue = serde_json::from_slice(&serde_out).expect("valid json");
    let bok_json_val: JsonValue = serde_json::from_slice(&bok_out).expect("valid json");
    let nt_json_val: JsonValue = serde_json::from_slice(&nt_out).expect("valid json");
    assert_eq!(serde_json_val, bok_json_val);
    assert_eq!(bok_json_val, nt_json_val);
}

#[rstest]
fn bok_builder_with_getter_partial_and_enum_str_round_trip_with_cue_vet() {
    use bok_newtype_mod::{
        Format, Port, ServiceConfig, ServiceConfigHost, ServiceConfigName, ServiceConfigRate,
    };
    use bok_plain_mod::{
        Format as PlainFormat, PartialServiceConfig, ServiceConfig as PlainServiceConfig,
    };

    let mut labels = BTreeMap::new();
    labels.insert(String::from("region"), String::from("us-east"));

    let built = ServiceConfig::builder()
        .name(ServiceConfigName::try_from(String::from("gateway")).expect("non-empty name"))
        .port(Port::try_from(8443_u16).expect("valid port"))
        .rate(ServiceConfigRate::try_from(0.25_f64).expect("valid rate"))
        .without_tls()
        .format(Format::Yaml)
        .host(ServiceConfigHost::try_from(String::from("gw-01")).expect("non-empty host"))
        .labels(labels)
        .build();

    assert_eq!(built.name().as_str(), "gateway");
    assert_eq!(built.port().get(), 8443);
    assert!(!built.tls());
    assert_eq!(built.format(), Format::Yaml);
    assert_eq!(built.format().as_str(), "yaml");

    let updated = built.with_tls();
    assert!(updated.tls());

    let encoded = serde_json::to_vec(&updated).expect("bok+newtype struct should serialize");
    vet_service_json(&encoded).expect("builder-constructed value must pass cue vet");

    // Verify `bok::Partial` overlay merges cleanly on plain `bok` struct.
    let base = PlainServiceConfig::builder()
        .name(String::from("billing"))
        .labels(BTreeMap::<String, String>::new())
        .build();
    let patch = PartialServiceConfig {
        port: Some(9443),
        format: Some(PlainFormat::Yaml),
        ..PartialServiceConfig::default()
    };
    assert!(!patch.is_empty());
    let merged = base.with_partial(patch);
    assert_eq!(*merged.port(), 9443);
    assert_eq!(merged.format(), PlainFormat::Yaml);
    let merged_json = serde_json::to_vec(&merged).expect("merged partial should serialize");
    vet_service_json(&merged_json).expect("partial-merged value must pass cue vet");
}

#[rstest]
#[case::port_zero(r#"{"name":"api","port":0,"labels":{}}"#)]
#[case::port_overflow(r#"{"name":"api","port":70000,"labels":{}}"#)]
#[case::empty_name(r#"{"name":"","labels":{}}"#)]
#[case::rate_negative(r#"{"name":"api","rate":-0.1,"labels":{}}"#)]
#[case::rate_above_one(r#"{"name":"api","rate":1.5,"labels":{}}"#)]
#[case::invalid_format(r#"{"name":"api","format":"xml","labels":{}}"#)]
#[case::unknown_field(r#"{"name":"api","labels":{},"extra":true}"#)]
#[case::missing_name(r#"{"port":8080,"labels":{}}"#)]
#[case::wrong_port_type(r#"{"name":"api","port":"8080","labels":{}}"#)]
fn invalid_payloads_fail_both_newtype_deserializer_and_cue_vet(#[case] payload: &str) {
    let rust_err = serde_json::from_str::<bok_newtype_mod::ServiceConfig>(payload)
        .expect_err("newtype preset must reject invalid payload");
    assert_ne!(rust_err.to_string(), "");

    let vet_err =
        vet_service_json(payload.as_bytes()).expect_err("cue vet must reject invalid payload");
    assert_ne!(vet_err, "");
}

#[rstest]
fn schemars_emits_bounds_and_disambiguates_same_named_types_across_modules() {
    let combined = serde_json::to_value(schemars::schema_for!(CombinedPorts))
        .expect("CombinedPorts schema should serialize");
    let defs = combined
        .get("$defs")
        .and_then(JsonValue::as_object)
        .expect("CombinedPorts must emit $defs for both Port types");
    assert_eq!(
        defs.len(),
        2,
        "two same-named Port types across modules must not collide in $defs: {defs:?}"
    );

    let mut bounds: Vec<(i64, i64)> = defs
        .values()
        .map(|entry| {
            let min = entry
                .get("minimum")
                .and_then(JsonValue::as_i64)
                .expect("Port schema must include minimum");
            let max = entry
                .get("maximum")
                .and_then(JsonValue::as_i64)
                .expect("Port schema must include maximum");
            (min, max)
        })
        .collect();
    bounds.sort_unstable();
    assert_eq!(bounds, vec![(1, 65535), (1024, 49151)]);

    let service_schema =
        serde_json::to_value(schemars::schema_for!(bok_newtype_mod::ServiceConfig))
            .expect("ServiceConfig schema should serialize");
    let pretty_schema =
        serde_json::to_string_pretty(&service_schema).expect("ServiceConfig schema pretty json");
    assert_snapshot!("vet_roundtrip_service_schema_json", pretty_schema);
}

#[rstest]
fn garde_preset_matches_between_pure_and_go_frontends_and_regex_vets_in_cue() {
    let source = service_cue_source().expect("service.cue fixture should load");
    let req = ExtractRequest::from_source("service.cue", source);
    let pure_schema = PureExtractor::new()
        .extract(&req)
        .expect("pure extractor should lower service.cue");
    let go_schema = GoExtractor::new()
        .extract(&req)
        .expect("go extractor should lower service.cue");

    let cfg = Config::default()
        .with_preset(Preset::Bok)
        .with_validation(Validation::Garde)
        .with_unsupported_rule(UnsupportedRule::Comment);
    let pure_emitted = emit_schema(&pure_schema, &cfg).expect("pure garde emission");
    let go_emitted = emit_schema(&go_schema, &cfg).expect("go garde emission");
    assert_eq!(
        pure_emitted.source, go_emitted.source,
        "pure and Go frontends must emit identical garde output for service.cue"
    );
    assert_snapshot!("vet_roundtrip_garde_service", pure_emitted.source);

    // Confirm real Go `CUE` rejects a regex-violating host label matching the
    // emitted `#[garde(pattern("^[a-z][a-z0-9-]*$"))]`.
    let bad_host = br#"{"name":"api","host":"INVALID_HOST!","labels":{}}"#;
    let err = vet_service_json(bad_host).expect_err("cue vet must reject bad regex host");
    assert_ne!(err, "");
}

#[rstest]
#[case::valid_policy(br#"{"tags":["edge","prod"],"quorum":3}"#, true)]
#[case::empty_tags(br#"{"tags":[],"quorum":3}"#, false)]
#[case::duplicate_tags(br#"{"tags":["dup","dup"],"quorum":3}"#, false)]
#[case::quorum_too_high(br#"{"tags":["edge"],"quorum":20}"#, false)]
fn go_backend_dynamic_policy_schema_emits_and_vets_correctly(
    #[case] payload: &[u8],
    #[case] expect_ok: bool,
) {
    let tree = fixtures!("vet_roundtrip");
    let suite = suite!();
    let root = suite.scenario("vet_dynamic_policy").seed(&tree);
    let dir = root.path().join("dynamic");
    let req = ExtractRequest::from_dir(&dir, Some(String::from("policy")));
    let schema = GoExtractor::new()
        .extract(&req)
        .expect("Go extractor must lower dynamic policy schema");
    let emitted = emit_schema(
        &schema,
        &Config::default()
            .with_preset(Preset::Bok)
            .with_validation(Validation::Newtype)
            .with_unsupported_rule(UnsupportedRule::Comment),
    )
    .expect("dynamic policy schema should emit cleanly");
    if expect_ok {
        assert_snapshot!("vet_roundtrip_dynamic_policy", emitted.source);
    }

    let vet_req =
        VetRequest::new(dir.display().to_string(), payload.to_vec()).with_definition("#Policy");
    let res = GoExtractor::new().vet(&vet_req);
    assert_eq!(res.is_ok(), expect_ok, "unexpected cue vet result: {res:?}");
}
