use indoc::indoc;
use rstest::rstest;

use super::*;

#[rstest]
fn parses_declarative_cue_source() {
    let extractor = PureExtractor::new();
    let src = indoc! {"
        package service
        #Config: { port: *8080 | int }
    "};
    let schema = extractor
        .extract_source("service.cue", src)
        .expect("valid CUE should parse");
    assert_eq!(schema.ir_version, kyu_ir::IR_VERSION);
    assert_eq!(schema.diagnostics, []);
}

#[rstest]
fn warns_on_empty_source() {
    let schema = PureExtractor::new()
        .extract_source("empty.cue", "   ")
        .expect("empty source should parse with warning");
    assert_eq!(schema.diagnostics.len(), 1);
}

#[rstest]
fn rejects_invalid_cue_syntax() {
    let extractor = PureExtractor::new();
    let src = indoc! {"
        package broken
        #Config: { port:
    "};
    let err = extractor
        .extract_source("broken.cue", src)
        .expect_err("broken syntax must fail");
    assert_eq!(err.code(), "kyu.pure.parse_error");
}

#[rstest]
fn enforces_input_byte_limit() {
    let limits = ExtractLimits {
        deadline: Duration::from_secs(5),
        max_response_bytes: 4,
    };
    let extractor = PureExtractor::new().with_limits(limits);
    assert_eq!(extractor.limits(), limits);
    let err = extractor
        .extract_source("big.cue", "package big")
        .expect_err("oversized input must fail");
    assert_eq!(err.code(), "kyu.extract.response_too_large");
}

#[rstest]
fn enforces_deadline_limit() {
    let limits = ExtractLimits {
        deadline: Duration::ZERO,
        max_response_bytes: 1024,
    };
    let err = PureExtractor::new()
        .with_limits(limits)
        .extract_source("slow.cue", "package slow\n")
        .expect_err("zero deadline must time out");
    assert_eq!(err.code(), "kyu.extract.timeout");
}

#[rstest]
fn forwards_warnings_and_notes_without_failing() {
    let source = indoc! {"
        package demo
        #Cfg: {}
    "};
    let file_id = FileId::new(0);
    let diagnostics = vec![
        Diagnostic::warning(Span::new(file_id, 13, 17), "unused alias")
            .with_code("W001")
            .with_note("remove unused alias"),
        Diagnostic::note(Span::dummy(), "context note"),
    ];
    let mapped =
        collect_diagnostics("demo.cue", source, diagnostics).expect("non-errors must not fail");
    assert_eq!(mapped.len(), 2);
    assert_eq!(mapped[0].severity, DiagnosticSeverity::Warning);
    assert_eq!(mapped[0].code, "kyu.pure.W001");
    assert_eq!(
        mapped[0].span,
        Some(SourceSpan {
            file: String::from("demo.cue"),
            range: ByteRange::new(2, 1, 13, 17),
        })
    );
    assert_eq!(mapped[0].hint.as_deref(), Some("remove unused alias"));
    assert_eq!(mapped[1].severity, DiagnosticSeverity::Note);
    assert_eq!(mapped[1].span, None);
}

#[rstest]
fn fails_when_error_follows_warning() {
    let file_id = FileId::new(0);
    let diagnostics = vec![
        Diagnostic::warning(Span::new(file_id, 0, 1), "minor warning"),
        Diagnostic::error(Span::new(file_id, 2, 4), "unexpected token"),
    ];
    let err = collect_diagnostics("demo.cue", "ab cd", diagnostics)
        .expect_err("error diagnostic must fail extraction");
    assert_eq!(err.code(), "kyu.pure.parse_error");
}

#[rstest]
fn unsupported_dynamic_code_is_stable() {
    let err = PureExtractError::UnsupportedDynamic {
        file: String::from("dyn.cue"),
        detail: String::from("for comprehension"),
    };
    assert_eq!(err.code(), "kyu.pure.unsupported_dynamic");
}
