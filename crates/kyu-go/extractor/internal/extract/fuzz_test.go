package extract_test

import (
	"testing"

	"github.com/MakeNowJust/heredoc/v2"

	"github.com/victor-software-house/kyu/crates/kyu-go/extractor/internal/extract"
)

func FuzzExtractSource(f *testing.F) {
	seeds := []string{
		heredoc.Doc(`
			package demo
			#Cfg: { port: *8080 | int }
		`),
		`#Kind: *"a" | "b"`,
		`#Broken: {`,
		`#Map: {[string]: int}`,
		`#Tuple: [string, ...int]`,
	}
	for _, seed := range seeds {
		f.Add(seed)
	}
	f.Fuzz(func(t *testing.T, source string) {
		if len(source) > 16*1024 {
			return
		}
		_, _ = extract.Source(t.Context(), "fuzz.cue", source)
	})
}

func FuzzEvalJSON(f *testing.F) {
	seeds := []string{
		`preset: "bok"`,
		`{ a: 1, b: [true, null] }`,
		`invalid {`,
	}
	for _, seed := range seeds {
		f.Add(seed)
	}
	f.Fuzz(func(t *testing.T, source string) {
		if len(source) > 16*1024 {
			return
		}
		_, _ = extract.EvalJSON(t.Context(), "fuzz.cue", source, "")
	})
}
