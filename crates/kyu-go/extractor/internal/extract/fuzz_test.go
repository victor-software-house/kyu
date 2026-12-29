package extract_test

import (
	"encoding/json/v2"
	"testing"

	"github.com/MakeNowJust/heredoc/v2"

	"github.com/victor-software-house/kyu/crates/kyu-go/extractor/internal/extract"
)

func FuzzSource(f *testing.F) {
	f.Add(heredoc.Doc(`
		package demo
		#Cfg: { port: *8080 | (int & >=1 & <=65535) }
	`))
	f.Add(`#Node: { value: string, next?: #Node }`)
	f.Add(`#Choice: *"json" | "yaml" | "toml"`)
	f.Add(`#Broken: { port:`)
	f.Add(`#Null: *null | string`)
	f.Add(`#Float: >=1.5 & >=0.5 & <=10.5`)

	f.Fuzz(func(t *testing.T, src string) {
		schema, err := extract.Source(t.Context(), "fuzz.cue", src)
		if err != nil {
			return
		}
		if schema.IRVersion == 0 {
			t.Fatalf("unexpected zero IRVersion for valid extraction")
		}
	})
}

func FuzzDispatch(f *testing.F) {
	f.Add([]byte(`{"mode":"extract-source","file":"a.cue","source":"#A: { x: int }"}`))
	f.Add([]byte(`{"mode":"eval-json","file":"a.cue","source":"a: 1"}`))
	f.Add([]byte(`{"mode":"unknown"}`))
	f.Add([]byte(`{not json`))

	f.Fuzz(func(t *testing.T, payload []byte) {
		out := extract.Dispatch(payload)
		var env struct {
			OK    bool               `json:"ok"`
			Error *extract.ErrorBody `json:"error"`
		}
		if err := json.Unmarshal(out, &env); err != nil {
			t.Fatalf("Dispatch returned invalid JSON %q: %v", out, err)
		}
		if !env.OK && (env.Error == nil || env.Error.Code == "") {
			t.Fatalf("error envelope missing code: %s", out)
		}
	})
}
