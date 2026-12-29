use ctl_fixture::{fixtures, suite};
use insta::{Settings, assert_snapshot};
use rstest::rstest;

use super::*;

#[rstest]
#[case::empty("empty", quote! {})]
#[case::unknown_key("unknown_key", quote! { bogus = "x" })]
#[case::unknown_value("unknown_value", quote! { file = "a.cue", preset = bogus })]
#[case::duplicate_file("duplicate_file", quote! { file = "a.cue", file = "b.cue" })]
#[case::parent_escape("parent_escape", quote! { file = "../escape.cue" })]
#[case::partial_recovery("partial_recovery", quote! { file = "a.cue", pre })]
fn invalid_invocations_emit_compile_error_and_probes(
    #[case] name: &str,
    #[case] input: TokenStream2,
) {
    let suite = suite!();
    let root = suite.scenario(name);
    let rendered = expand_cue_include_in(input, root.path()).to_string();
    assert_snapshot!(format!("invalid_{name}"), rendered);
}

#[rstest]
fn missing_file_emits_compile_error() {
    let suite = suite!();
    let root = suite.scenario("missing_file");
    let rendered = expand_cue_include_in(quote! { file = "missing.cue" }, root.path()).to_string();
    let mut settings = Settings::clone_current();
    settings.add_filter(r"\(os error \d+\)", "(os error <N>)");
    settings.bind(|| {
        assert_snapshot!("missing_file_expansion", rendered);
    });
}

#[rstest]
fn invalid_cue_file_emits_compile_error() {
    let tree = fixtures!("broken");
    let suite = suite!();
    let root = suite.scenario("broken_cue").seed(&tree);
    let rendered = expand_cue_include_in(quote! { file = "broken.cue" }, root.path()).to_string();
    assert_snapshot!("invalid_cue_file", rendered);
}

#[rstest]
fn dynamic_cue_file_points_to_codegen_and_go_backend() {
    let tree = fixtures!("dynamic");
    let suite = suite!();
    let root = suite.scenario("dynamic_cue").seed(&tree);
    let rendered = expand_cue_include_in(quote! { file = "dynamic.cue" }, root.path()).to_string();
    assert_snapshot!("dynamic_cue_file", rendered);
}

#[rstest]
fn empty_cue_file_emits_compile_error() {
    let tree = fixtures!("empty");
    let suite = suite!();
    let root = suite.scenario("empty_cue").seed(&tree);
    let rendered = expand_cue_include_in(quote! { file = "empty.cue" }, root.path()).to_string();
    assert_snapshot!("empty_cue_file", rendered);
}

#[rstest]
fn valid_fixture_file_expands_with_include_bytes_anchor_and_options() {
    let tree = fixtures!("basic");
    let suite = suite!();
    let root = suite.scenario("valid_fixture").seed(&tree);
    let rendered = expand_cue_include_in(
        quote! { file = "service.cue", preset = serde, validation = none, emit_docs = true },
        root.path(),
    )
    .to_string();
    let mut settings = Settings::clone_current();
    settings.add_filter(&regex_escape(&root.path().display().to_string()), "<ROOT>");
    settings.bind(|| {
        assert_snapshot!("valid_fixture_expansion", rendered);
    });
}

#[rstest]
fn cargo_metadata_cascades_and_anchors_cargo_toml() {
    let tree = fixtures!("cargo_meta");
    let suite = suite!();
    let root = suite.scenario("cargo_meta_cascade").seed(&tree);
    let rendered = expand_cue_include_in(quote! { file = "service.cue" }, root.path()).to_string();
    let mut settings = Settings::clone_current();
    settings.add_filter(&regex_escape(&root.path().display().to_string()), "<ROOT>");
    settings.bind(|| {
        assert_snapshot!("cargo_metadata_expansion", rendered);
    });
}

#[rstest]
#[cfg(all(feature = "bok", feature = "newtype-validation"))]
fn valid_fixture_file_expands_bok_and_newtype_presets() {
    let tree = fixtures!("basic");
    let suite = suite!();
    let root = suite.scenario("valid_fixture_bok").seed(&tree);
    let rendered = expand_cue_include_in(
        quote! { file = "service.cue", preset = bok, validation = newtype },
        root.path(),
    )
    .to_string();
    let mut settings = Settings::clone_current();
    settings.add_filter(&regex_escape(&root.path().display().to_string()), "<ROOT>");
    settings.bind(|| {
        assert_snapshot!("valid_fixture_bok_expansion", rendered);
    });
}

fn regex_escape(raw: &str) -> String {
    let mut escaped = String::with_capacity(raw.len());
    for ch in raw.chars() {
        if matches!(
            ch,
            '\\' | '.' | '+' | '*' | '?' | '(' | ')' | '|' | '[' | ']' | '{' | '}' | '^' | '$'
        ) {
            escaped.push('\\');
        }
        escaped.push(ch);
    }
    escaped
}
