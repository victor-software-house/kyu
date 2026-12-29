use std::collections::BTreeMap;

use insta::{Settings, assert_snapshot};
use kyu_ir::{ByteRange, RawAttribute, SourceSpan};
use rstest::{Context, rstest};

use crate::{
    AttrDefault, AttrScope, BoolMode, EnumTagStyle, FieldIndirection, Visibility, parse_rust_attr,
    parse_rust_attributes,
};

fn case_settings(ctx: &Context) -> Settings {
    let mut settings = Settings::clone_current();
    if let Some(desc) = ctx.description {
        settings.set_snapshot_suffix(desc);
    }
    settings.set_prepend_module_to_snapshot(false);
    settings
}

#[rstest]
fn parses_valid_definition_rust_attribute() {
    let raw = RawAttribute {
        name: String::from("rust"),
        body: String::from(
            r#"name = "WireFormat", vis = "pub(crate)", derive(Hash, PartialOrd), enum_style = "adjacent", tag = "kind", content = "data", aliases(yaml = "yml", json = ["jsn", "j"]), non_exhaustive, newtype"#,
        ),
        span: None,
    };
    let parsed = parse_rust_attr(AttrScope::Definition, &raw).expect("definition attr parses");
    assert_eq!(parsed.name.as_deref(), Some("WireFormat"));
    assert_eq!(parsed.vis, Some(Visibility::PubCrate));
    assert_eq!(parsed.derives, ["Hash", "PartialOrd"]);
    assert_eq!(parsed.enum_style, Some(EnumTagStyle::Adjacent));
    assert_eq!(parsed.tag.as_deref(), Some("kind"));
    assert_eq!(parsed.content.as_deref(), Some("data"));
    assert_eq!(
        parsed.aliases,
        BTreeMap::from([
            (String::from("yaml"), vec![String::from("yml")]),
            (
                String::from("json"),
                vec![String::from("jsn"), String::from("j")]
            ),
        ])
    );
    assert!(parsed.non_exhaustive);
    assert!(parsed.newtype);
}

#[rstest]
fn parses_valid_field_rust_attributes() {
    let attrs = [
        RawAttribute {
            name: String::from("json"),
            body: String::from("ignored"),
            span: None,
        },
        RawAttribute {
            name: String::from("rust"),
            body: String::from(
                r#"type = "url::Url", bool_mode = "param", default = "default_url", box"#,
            ),
            span: None,
        },
    ];
    let parsed = parse_rust_attributes(AttrScope::Field, &attrs).expect("field attrs parse");
    assert_eq!(parsed.type_override.as_deref(), Some("url::Url"));
    assert_eq!(parsed.bool_mode, Some(BoolMode::Param));
    assert_eq!(
        parsed.default_override,
        Some(AttrDefault::FunctionPath(String::from("default_url")))
    );
    assert_eq!(parsed.indirection, Some(FieldIndirection::Box));
}

#[rstest]
fn merges_multiple_definition_rust_attributes() {
    let attrs = [
        RawAttribute {
            name: String::from("rust"),
            body: String::from(r#"name = "Item", vis = "pub", derive(Eq)"#),
            span: None,
        },
        RawAttribute {
            name: String::from("rust"),
            body: String::from(
                r#"derive(Hash), enum_style = "adjacent", tag = "t", content = "c", aliases(a = "x"), non_exhaustive, newtype"#,
            ),
            span: None,
        },
    ];
    let merged = parse_rust_attributes(AttrScope::Definition, &attrs).expect("valid merge");
    assert_eq!(merged.name.as_deref(), Some("Item"));
    assert_eq!(merged.vis, Some(Visibility::Pub));
    assert_eq!(merged.derives, ["Eq", "Hash"]);
    assert_eq!(merged.enum_style, Some(EnumTagStyle::Adjacent));
    assert!(merged.non_exhaustive && merged.newtype);
}

#[rstest]
fn merges_multiple_field_rust_attributes() {
    let attrs = [
        RawAttribute {
            name: String::from("rust"),
            body: String::from("default, arc"),
            span: None,
        },
        RawAttribute {
            name: String::from("rust"),
            body: String::from("skip"),
            span: None,
        },
    ];
    let merged = parse_rust_attributes(AttrScope::Field, &attrs).expect("field attrs merge");
    assert_eq!(merged.default_override, Some(AttrDefault::TraitDefault));
    assert_eq!(merged.indirection, Some(FieldIndirection::Arc));
    assert!(merged.skip);
}

#[rstest]
#[case::content_after_style(r#"enum_style = "adjacent", tag = "t""#, r#"content = "c""#)]
#[case::content_before_style(r#"content = "c""#, r#"enum_style = "adjacent", tag = "t""#)]
fn merges_split_adjacent_enum_rust_attributes(#[case] first: &str, #[case] second: &str) {
    let attrs = [
        RawAttribute {
            name: String::from("rust"),
            body: first.to_owned(),
            span: None,
        },
        RawAttribute {
            name: String::from("rust"),
            body: second.to_owned(),
            span: None,
        },
    ];
    let merged = parse_rust_attributes(AttrScope::Definition, &attrs)
        .expect("split adjacent attributes must validate after merge");
    assert_eq!(merged.enum_style, Some(EnumTagStyle::Adjacent));
    assert_eq!(merged.tag.as_deref(), Some("t"));
    assert_eq!(merged.content.as_deref(), Some("c"));
}

#[rstest]
fn parses_escaped_quotes_inside_rust_attribute_string() {
    let raw = RawAttribute {
        name: String::from("rust"),
        body: r#"name = "Foo\"Bar""#.to_owned(),
        span: None,
    };
    let parsed = parse_rust_attr(AttrScope::Definition, &raw).expect("escaped quote parses");
    assert_eq!(parsed.name.as_deref(), Some(r#"Foo"Bar"#));
}

#[rstest]
#[case::unknown_key(AttrScope::Definition, r#"visz = "pub""#, "kyu.attr.unknown_key")]
#[case::legacy_bool_param(AttrScope::Field, "bool_param", "kyu.attr.conflict")]
#[case::box_and_arc(AttrScope::Field, "box, arc", "kyu.attr.conflict")]
#[case::untagged_with_tag(
    AttrScope::Definition,
    r#"enum_style = "untagged", tag = "kind""#,
    "kyu.attr.conflict"
)]
#[case::internal_with_content(
    AttrScope::Definition,
    r#"enum_style = "internal", content = "body""#,
    "kyu.attr.conflict"
)]
#[case::content_without_adjacent(AttrScope::Definition, r#"content = "body""#, "kyu.attr.conflict")]
#[case::skip_with_type(AttrScope::Field, r#"skip, type = "String""#, "kyu.attr.conflict")]
#[case::wrong_scope(AttrScope::Package, "skip", "kyu.attr.conflict")]
#[case::unclosed_delimiter(AttrScope::Definition, "derive(Hash", "kyu.attr.syntax")]
fn invalid_rust_attributes_report_span_and_stable_code(
    #[context] ctx: Context,
    #[case] scope: AttrScope,
    #[case] body: &str,
    #[case] expected_code: &str,
) {
    let span = SourceSpan {
        file: String::from("schemas/service.cue"),
        range: ByteRange::new(10, 4, 100, 120),
    };
    let raw = RawAttribute {
        name: String::from("rust"),
        body: body.to_owned(),
        span: Some(span.clone()),
    };
    let err = parse_rust_attr(scope, &raw).expect_err("invalid attribute must fail");
    assert_eq!(err.code(), expected_code);
    assert_eq!(err.span(), Some(&span));
    case_settings(&ctx).bind(|| assert_snapshot!(err.to_string()));
}

#[rstest]
#[case::bad_vis(AttrScope::Definition, r#"vis = "world""#, "kyu.attr.syntax")]
#[case::bad_style(AttrScope::Definition, r#"enum_style = "magic""#, "kyu.attr.syntax")]
#[case::bad_bool(AttrScope::Field, r#"bool_mode = "yes""#, "kyu.attr.syntax")]
#[case::external_with_tag(
    AttrScope::Definition,
    r#"enum_style = "external", tag = "k""#,
    "kyu.attr.conflict"
)]
#[case::unknown_call(AttrScope::Definition, "unknown_call(x)", "kyu.attr.unknown_key")]
#[case::malformed_alias(AttrScope::Definition, "aliases(missing_eq)", "kyu.attr.syntax")]
#[case::unquoted_string(AttrScope::Definition, "name = bare", "kyu.attr.syntax")]
#[case::interior_quote(AttrScope::Definition, r#"name = "Foo""Bar""#, "kyu.attr.syntax")]
#[case::known_kv_as_flag(AttrScope::Definition, "name", "kyu.attr.syntax")]
#[case::known_flag_as_kv(AttrScope::Field, r#"skip = "true""#, "kyu.attr.syntax")]
#[case::known_call_as_kv(AttrScope::Definition, r#"derive = "Hash""#, "kyu.attr.syntax")]
#[case::known_kv_as_call(AttrScope::Definition, "name(Foo)", "kyu.attr.syntax")]
fn rejects_extra_invalid_rust_attribute_cases(
    #[case] scope: AttrScope,
    #[case] body: &str,
    #[case] expected_code: &str,
) {
    let err = parse_rust_attr(
        scope,
        &RawAttribute {
            name: String::from("rust"),
            body: body.to_owned(),
            span: None,
        },
    )
    .expect_err("invalid attribute must fail");
    assert_eq!(err.code(), expected_code);
}

#[rstest]
fn known_key_in_wrong_form_reports_syntax_not_typo_hint() {
    let err = parse_rust_attr(
        AttrScope::Definition,
        &RawAttribute {
            name: String::from("rust"),
            body: String::from("name"),
            span: None,
        },
    )
    .expect_err("known key in wrong form must fail");
    assert_eq!(err.code(), "kyu.attr.syntax");
    assert_snapshot!(
        err.to_string(),
        @"invalid `@rust(...)` syntax: `name` is used in an unsupported form"
    );
}
