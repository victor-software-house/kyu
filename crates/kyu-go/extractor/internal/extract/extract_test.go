package extract_test

import (
	"context"
	"encoding/json/v2"
	"errors"
	"os"
	"path/filepath"
	"strings"
	"testing"
	"testing/synctest"
	"time"

	"github.com/MakeNowJust/heredoc/v2"
	"github.com/google/go-cmp/cmp"

	"github.com/victor-software-house/kyu/crates/kyu-go/extractor/internal/extract"
	"github.com/victor-software-house/kyu/crates/kyu-go/extractor/internal/ir"
)

func TestExtractSource(t *testing.T) {
	t.Parallel()

	t.Run("declarative service schema", func(t *testing.T) {
		t.Parallel()
		src := heredoc.Doc(`
			// Service runtime definitions.
			package service

			// HTTP service configuration.
			#Service: {
				// Listening port.
				port: *8080 | (int & >=1 & <=65535)
				// Optional host name.
				host?: string & !="" & =~"^[a-z][a-z0-9-]*$"
				// Nullable upstream proxy.
				proxy!: null | string
				// Attached tags.
				tags: [...string]
				// Static key-value metadata.
				labels: {[string]: string}
				// Output format.
				format: *"json" | "yaml" @rust(aliases(yaml = "yml"))
			} @deprecated("use #ServiceV2")
		`)
		schema, err := extract.Source(t.Context(), "schemas/service.cue", src)
		if err != nil {
			t.Fatalf("Source failed: %v", err)
		}
		if schema.IRVersion != ir.Version {
			t.Fatalf("IRVersion = %d, want %d", schema.IRVersion, ir.Version)
		}
		if diff := cmp.Diff([]string{"service.#Service"}, schema.Roots); diff != "" {
			t.Fatalf("roots mismatch (-want +got):\n%s", diff)
		}
		def, ok := schema.Definitions["service.#Service"]
		if !ok {
			t.Fatalf("missing definition service.#Service")
		}
		if def.RustStem != "Service" {
			t.Fatalf("RustStem = %q, want %q", def.RustStem, "Service")
		}
		if diff := cmp.Diff([]string{"HTTP service configuration."}, def.Docs); diff != "" {
			t.Fatalf("docs mismatch (-want +got):\n%s", diff)
		}
		st, ok := def.Shape.(ir.StructShape)
		if !ok {
			t.Fatalf("shape = %T, want ir.StructShape", def.Shape)
		}
		if st.Openness != ir.OpennessClosed {
			t.Fatalf("openness = %q, want %q", st.Openness, ir.OpennessClosed)
		}
		if len(st.Fields) != 6 {
			t.Fatalf("len(fields) = %d, want 6", len(st.Fields))
		}
		if !st.Fields[1].Optional || st.Fields[1].Nullable {
			t.Fatalf("host field optional=%v nullable=%v, want optional=true nullable=false", st.Fields[1].Optional, st.Fields[1].Nullable)
		}
		if !st.Fields[2].Required || !st.Fields[2].Nullable {
			t.Fatalf("proxy field required=%v nullable=%v, want required=true nullable=true", st.Fields[2].Required, st.Fields[2].Nullable)
		}
	})

	t.Run("dynamic imports and comprehensions", func(t *testing.T) {
		t.Parallel()
		src := heredoc.Doc(`
			package dyn

			import "strings"

			let prefix = "svc"

			#Dynamic: {
				name: string & strings.MinRunes(3) & strings.MaxRunes(32)
				label: "\(prefix)-api"
				items: [for x in ["a", "b"] { x }]
			}
		`)
		schema, err := extract.Source(t.Context(), "dyn.cue", src)
		if err != nil {
			t.Fatalf("Source failed on dynamic CUE: %v", err)
		}
		def, ok := schema.Definitions["dyn.#Dynamic"]
		if !ok {
			t.Fatalf("missing dyn.#Dynamic")
		}
		st, ok := def.Shape.(ir.StructShape)
		if !ok {
			t.Fatalf("expected StructShape, got %T", def.Shape)
		}
		if len(st.Fields) != 3 {
			t.Fatalf("len(fields) = %d, want 3", len(st.Fields))
		}
		nameDef := schema.Definitions[st.Fields[0].SchemaID]
		prim, ok := nameDef.Shape.(ir.PrimitiveShape)
		if !ok || prim.StringRules == nil {
			t.Fatalf("expected primitive with StringRules for name, got %#v", nameDef.Shape)
		}
		wantRules := &ir.StringRules{
			MinChars: new(uint64(3)),
			MaxChars: new(uint64(32)),
		}
		if diff := cmp.Diff(wantRules, prim.StringRules); diff != "" {
			t.Fatalf("StringRules mismatch (-want +got):\n%s", diff)
		}
	})

	disjCases := []struct {
		name     string
		src      string
		wantForm ir.DisjunctionForm
		wantTag  string
	}{
		{
			name:     "string enum",
			src:      `#Kind: *"json" | "yaml" | "toml"`,
			wantForm: ir.FormStringEnum,
		},
		{
			name:     "literal enum",
			src:      `#Code: 200 | 404 | 500`,
			wantForm: ir.FormLiteralEnum,
		},
		{
			name:     "tagged struct",
			src:      `#Event: { kind: "start", id: int } | { kind: "stop", code: int }`,
			wantForm: ir.FormTaggedStruct,
			wantTag:  "kind",
		},
		{
			name:     "untagged struct",
			src:      `#Shape: { radius: number } | { width: number, height: number }`,
			wantForm: ir.FormUntagged,
		},
	}

	for _, tc := range disjCases {
		t.Run("disjunction/"+tc.name, func(t *testing.T) {
			t.Parallel()
			schema, err := extract.Source(t.Context(), "disj.cue", tc.src)
			if err != nil {
				t.Fatalf("Source failed: %v", err)
			}
			def := schema.Definitions[schema.Roots[0]]
			disj, ok := def.Shape.(ir.DisjunctionShape)
			if !ok {
				t.Fatalf("shape = %T, want DisjunctionShape", def.Shape)
			}
			if disj.Form != tc.wantForm || disj.TagField != tc.wantTag {
				t.Fatalf("got form=%q tag=%q, want form=%q tag=%q", disj.Form, disj.TagField, tc.wantForm, tc.wantTag)
			}
		})
	}
}

func TestExtractDir(t *testing.T) {
	t.Parallel()
	dir := t.TempDir()
	files := map[string]string{
		"base.cue": heredoc.Doc(`
			package app
			#Base: { host: string, ... }
		`),
		"svc.cue": heredoc.Doc(`
			package app
			#Svc: #Base & { port: int }
		`),
	}
	for name, content := range files {
		if err := os.WriteFile(filepath.Join(dir, name), []byte(content), 0o600); err != nil {
			t.Fatal(err)
		}
	}

	schema, err := extract.Dir(t.Context(), dir, "app")
	if err != nil {
		t.Fatalf("Dir failed: %v", err)
	}
	if _, ok := schema.Definitions["app.#Svc"]; !ok {
		t.Fatalf("missing app.#Svc in %v", schema.Roots)
	}
}

func TestEvalJSON(t *testing.T) {
	t.Parallel()
	src := heredoc.Doc(`
		package kyu
		let chosen = "bok"
		preset: chosen
		schemars: true
	`)
	raw, err := extract.EvalJSON(t.Context(), "kyu.cue", src, "")
	if err != nil {
		t.Fatalf("EvalJSON failed: %v", err)
	}
	var got map[string]any
	if err := json.Unmarshal([]byte(raw), &got); err != nil {
		t.Fatalf("unmarshal output: %v", err)
	}
	want := map[string]any{
		"preset":   "bok",
		"schemars": true,
	}
	if diff := cmp.Diff(want, got); diff != "" {
		t.Fatalf("EvalJSON mismatch (-want +got):\n%s", diff)
	}
}

func TestVet(t *testing.T) {
	t.Parallel()
	schemaSrc := heredoc.Doc(`
		package service
		#Service: {
			port: int & >=1 & <=65535
			name: string & !=""
		}
	`)
	cases := []struct {
		name    string
		payload string
		wantOK  bool
	}{
		{name: "valid payload", payload: `{"port":8080,"name":"api"}`, wantOK: true},
		{name: "port out of range", payload: `{"port":70000,"name":"api"}`, wantOK: false},
		{name: "unknown field rejected on closed def", payload: `{"port":8080,"name":"api","extra":1}`, wantOK: false},
	}

	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			t.Parallel()
			err := extract.Vet(t.Context(), &extract.VetRequest{
				SchemaFile:   "service.cue",
				SchemaSource: schemaSrc,
				Definition:   "#Service",
				PayloadJSON:  tc.payload,
			})
			if tc.wantOK && err != nil {
				t.Fatalf("expected valid payload, got error: %v", err)
			}
			if !tc.wantOK && err == nil {
				t.Fatalf("expected vet failure for %s", tc.payload)
			}
		})
	}
}

func TestDispatchBoundsAndErrors(t *testing.T) {
	t.Parallel()

	t.Run("rejects unknown request fields", func(t *testing.T) {
		t.Parallel()
		out := extract.Dispatch([]byte(`{"mode":"extract-source","bogus":true}`))
		var resp extract.Response
		if err := json.Unmarshal(out, &resp); err != nil {
			t.Fatalf("unmarshal response: %v", err)
		}
		if resp.OK || resp.Error == nil || resp.Error.Code != "kyu.go.invalid_request" {
			t.Fatalf("unexpected response: %+v", resp)
		}
	})

	t.Run("enforces max response bytes", func(t *testing.T) {
		t.Parallel()
		reqBytes, err := json.Marshal(extract.Request{
			Mode: extract.ModeExtractSource,
			File: "a.cue",
			Source: heredoc.Doc(`
				package a
				#A: { x: int }
			`),
			MaxResponseBytes: 32,
		})
		if err != nil {
			t.Fatal(err)
		}
		out := extract.Dispatch(reqBytes)
		var resp extract.Response
		if err := json.Unmarshal(out, &resp); err != nil {
			t.Fatalf("unmarshal response: %v", err)
		}
		if resp.OK || resp.Error == nil || resp.Error.Code != "kyu.extract.response_too_large" {
			t.Fatalf("expected response_too_large, got: %+v", resp)
		}
	})

	t.Run("bytes literal encodes as JSON octet array", func(t *testing.T) {
		t.Parallel()
		reqBytes, err := json.Marshal(extract.Request{
			Mode:   extract.ModeExtractSource,
			File:   "b.cue",
			Source: `#B: '\x01\x02'`,
		})
		if err != nil {
			t.Fatal(err)
		}
		out := string(extract.Dispatch(reqBytes))
		if !strings.Contains(out, `"bytes":[1,2]`) {
			t.Fatalf("expected JSON integer byte array, got %s", out)
		}
	})

	t.Run("panic recovery formats stable error envelope", func(t *testing.T) {
		t.Parallel()
		out := extract.PanicResponse("kyu_extract", "simulated boom")
		var resp extract.Response
		if err := json.Unmarshal(out, &resp); err != nil {
			t.Fatalf("unmarshal panic response: %v", err)
		}
		if resp.OK || resp.Error == nil || resp.Error.Code != "kyu.go.panic" {
			t.Fatalf("unexpected panic response: %+v", resp)
		}
	})

	t.Run("expired deadline returns timeout error", func(t *testing.T) {
		t.Parallel()
		synctest.Test(t, func(t *testing.T) {
			ctx, cancel := context.WithTimeoutCause(
				t.Context(),
				time.Hour,
				errors.New("synthetic extraction timeout"),
			)
			defer cancel()
			time.Sleep(time.Hour)
			synctest.Wait()

			_, err := extract.Source(ctx, "slow.cue", heredoc.Doc(`
				package slow
				#A: { x: int }
			`))
			extErr, ok := errors.AsType[*extract.Error](err)
			if !ok || extErr.Code != "kyu.extract.timeout" {
				t.Fatalf("expected timeout *extract.Error, got %v", err)
			}
		})
	})
}
