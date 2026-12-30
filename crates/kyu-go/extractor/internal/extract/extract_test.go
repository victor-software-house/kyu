package extract_test

import (
	"context"
	"encoding/json/v2"
	"errors"
	"math"
	"os"
	"path/filepath"
	"strconv"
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

	t.Run("recursive definition emits ref without overflowing", func(t *testing.T) {
		t.Parallel()
		src := heredoc.Doc(`
			package tree
			#Node: {
				value: string
				next?: #Node
				parent?: null | #Node
			}
		`)
		schema, err := extract.Source(t.Context(), "tree.cue", src)
		if err != nil {
			t.Fatalf("Source failed on recursive definition: %v", err)
		}
		def, ok := schema.Definitions["tree.#Node"]
		if !ok {
			t.Fatalf("missing tree.#Node")
		}
		st, ok := def.Shape.(ir.StructShape)
		if !ok {
			t.Fatalf("expected StructShape, got %T", def.Shape)
		}
		if len(st.Fields) != 3 {
			t.Fatalf("len(fields) = %d, want 3", len(st.Fields))
		}
		if st.Fields[1].SchemaID != "tree.#Node" {
			t.Fatalf("next.SchemaID = %q, want %q", st.Fields[1].SchemaID, "tree.#Node")
		}
		if st.Fields[2].SchemaID != "tree.#Node" || !st.Fields[2].Nullable {
			t.Fatalf("parent = %+v, want SchemaID=tree.#Node Nullable=true", st.Fields[2])
		}
	})

	t.Run("emits warning diagnostic for unsupported conjunction constraint", func(t *testing.T) {
		t.Parallel()
		src := heredoc.Doc(`
			#Port: int & >=0 & !=5
		`)
		schema, err := extract.Source(t.Context(), "port.cue", src)
		if err != nil {
			t.Fatalf("Source failed: %v", err)
		}
		found := false
		for _, diag := range schema.Diagnostics {
			if diag.Code == "kyu.go.unsupported_constraint" {
				found = true
				break
			}
		}
		if !found {
			t.Fatalf("expected kyu.go.unsupported_constraint diagnostic, got %+v", schema.Diagnostics)
		}
	})

	t.Run("null default, quoted underscore fields, and float tightening", func(t *testing.T) {
		t.Parallel()
		src := heredoc.Doc(`
			#Cfg: {
				a: *null | string
				b: string | *null
				c: *"auto" | int
				"_id": string
				_hidden: string
				ratio: >=1.5 & >=0.5 & <=10.5 & <=2.5
				whole: int & >=0.5
			}
			#TopNullable: null | string
			#Event: #Start | #Stop
			#Start: { kind: "start", id: int }
			#Stop: { kind: "stop", code: int }
		`)
		schema, err := extract.Source(t.Context(), "edge.cue", src)
		if err != nil {
			t.Fatalf("Source failed: %v", err)
		}
		cfg, ok := schema.Definitions["#Cfg"].Shape.(ir.StructShape)
		if !ok {
			t.Fatalf("#Cfg shape = %T, want ir.StructShape", schema.Definitions["#Cfg"].Shape)
		}
		if len(cfg.Fields) != 6 {
			t.Fatalf("len(fields) = %d, want 6 (hidden skipped, quoted _id kept)", len(cfg.Fields))
		}
		if !cfg.Fields[0].Nullable || cfg.Fields[0].DefaultLiteral == nil {
			t.Fatalf("field a = %+v, want nullable=true and null default", cfg.Fields[0])
		}
		if !cfg.Fields[1].Nullable || cfg.Fields[1].DefaultLiteral == nil {
			t.Fatalf("field b = %+v, want nullable=true and null default", cfg.Fields[1])
		}
		cDef := schema.Definitions[cfg.Fields[2].SchemaID]
		if _, ok := cDef.Shape.(ir.DisjunctionShape); !ok {
			t.Fatalf("field c (*\"auto\" | int) should stay DisjunctionShape, got %T", cDef.Shape)
		}
		if cfg.Fields[3].Name != "_id" {
			t.Fatalf("expected quoted _id field, got %q", cfg.Fields[3].Name)
		}
		ratioPrim, ok := schema.Definitions[cfg.Fields[4].SchemaID].Shape.(ir.PrimitiveShape)
		if !ok || ratioPrim.NumericBounds == nil || ratioPrim.NumericBounds.FloatMin.Limit != "1.5" || ratioPrim.NumericBounds.FloatMax.Limit != "2.5" {
			t.Fatalf("float bounds not tightened: %+v", schema.Definitions[cfg.Fields[4].SchemaID].Shape)
		}
		wholePrim, ok := schema.Definitions[cfg.Fields[5].SchemaID].Shape.(ir.PrimitiveShape)
		if !ok || wholePrim.Scalar != ir.ScalarInt {
			t.Fatalf("int & >=0.5 shape = %#v, want ScalarInt", schema.Definitions[cfg.Fields[5].SchemaID].Shape)
		}
		topNull := schema.Definitions["#TopNullable"].Shape
		if disj, ok := topNull.(ir.DisjunctionShape); !ok || disj.Form != ir.FormNullable {
			t.Fatalf("#TopNullable should stay nullable DisjunctionShape, got %#v", topNull)
		}
		ev := schema.Definitions["#Event"].Shape
		if disj, ok := ev.(ir.DisjunctionShape); !ok || disj.Form != ir.FormTaggedStruct || disj.TagField != "kind" {
			t.Fatalf("forward #Event should classify as tagged_struct(kind), got %#v", ev)
		}
	})

	t.Run("nullable non-null default triple", func(t *testing.T) {
		t.Parallel()
		src := heredoc.Doc(`
			#Cfg: {
				proxy: *"http://localhost:8080" | null | string
			}
		`)
		schema, err := extract.Source(t.Context(), "triple.cue", src)
		if err != nil {
			t.Fatalf("Source failed: %v", err)
		}
		cfg, ok := schema.Definitions["#Cfg"].Shape.(ir.StructShape)
		if !ok || len(cfg.Fields) != 1 {
			t.Fatalf("unexpected #Cfg shape: %#v", schema.Definitions["#Cfg"].Shape)
		}
		got := cfg.Fields[0]
		if !got.Nullable {
			t.Fatalf("proxy field must be nullable, got %+v", got)
		}
		strLit, ok := got.DefaultLiteral.(ir.StringLiteral)
		if !ok || strLit.Text != "http://localhost:8080" {
			t.Fatalf("proxy default = %#v, want StringLiteral(http://localhost:8080)", got.DefaultLiteral)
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

	t.Run("clamps max uint64 deadline without overflowing", func(t *testing.T) {
		t.Parallel()
		reqBytes, err := json.Marshal(extract.Request{
			Mode:       extract.ModeExtractSource,
			File:       "max.cue",
			Source:     `#A: { x: int }`,
			DeadlineMS: math.MaxUint64,
		})
		if err != nil {
			t.Fatal(err)
		}
		out := extract.Dispatch(reqBytes)
		var resp struct {
			OK    bool               `json:"ok"`
			Error *extract.ErrorBody `json:"error"`
		}
		if err := json.Unmarshal(out, &resp); err != nil {
			t.Fatalf("unmarshal response: %v", err)
		}
		if !resp.OK {
			t.Fatalf("expected OK with MaxUint64 deadline, got error: %+v", resp.Error)
		}
	})

	t.Run("does not alias imported definition to same-named local definition", func(t *testing.T) {
		t.Parallel()
		dir := t.TempDir()
		modDir := filepath.Join(dir, "cue.mod")
		pkgDir := filepath.Join(dir, "sub")
		if err := os.MkdirAll(modDir, 0o750); err != nil {
			t.Fatal(err)
		}
		if err := os.MkdirAll(pkgDir, 0o750); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(filepath.Join(modDir, "module.cue"), []byte(heredoc.Doc(`
			module: "example.com/demo@v0"
			language: {
				version: "v0.18.0"
			}
		`)), 0o600); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(filepath.Join(pkgDir, "sub.cue"), []byte(heredoc.Doc(`
			package sub
			#Service: {
				remote_port: int
			}
		`)), 0o600); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(filepath.Join(dir, "main.cue"), []byte(heredoc.Doc(`
			package app
			import "example.com/demo/sub"
			#Service: {
				local_name: string
			}
			#Holder: {
				ext: sub.#Service
			}
		`)), 0o600); err != nil {
			t.Fatal(err)
		}
		schema, err := extract.Dir(t.Context(), dir, "app")
		if err != nil {
			t.Fatalf("Dir failed: %v", err)
		}
		holder, ok := schema.Definitions["app.#Holder"].Shape.(ir.StructShape)
		if !ok || len(holder.Fields) != 1 {
			t.Fatalf("unexpected #Holder shape: %#v", schema.Definitions["app.#Holder"].Shape)
		}
		if holder.Fields[0].SchemaID == "app.#Service" {
			t.Fatalf("imported sub.#Service must not resolve to local app.#Service")
		}
		extDef, exists := schema.Definitions[holder.Fields[0].SchemaID]
		if !exists {
			t.Fatalf("missing definition for %s", holder.Fields[0].SchemaID)
		}
		extStruct, ok := extDef.Shape.(ir.StructShape)
		if !ok || len(extStruct.Fields) != 1 || extStruct.Fields[0].Name != "remote_port" {
			t.Fatalf("expected imported sub.#Service struct with remote_port, got %#v", extDef.Shape)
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

	t.Run("preserves ref default and stdlib list validators", func(t *testing.T) {
		t.Parallel()
		src := heredoc.Doc(`
			package rules
			import "list"
			#Port: int & >=1 & <=65535
			#Cfg: {
				port: *8080 | #Port
				tags: [...string] & list.MinItems(1) & list.MaxItems(5) & list.UniqueItems()
			}
		`)
		schema, err := extract.Source(t.Context(), "rules.cue", src)
		if err != nil {
			t.Fatalf("Source failed: %v", err)
		}
		cfg, ok := schema.Definitions["rules.#Cfg"].Shape.(ir.StructShape)
		if !ok || len(cfg.Fields) != 2 {
			t.Fatalf("unexpected #Cfg shape: %#v", schema.Definitions["rules.#Cfg"].Shape)
		}
		portField := cfg.Fields[0]
		if portField.SchemaID != "rules.#Port" {
			t.Fatalf("expected port to ref rules.#Port, got %q", portField.SchemaID)
		}
		portLit, ok := portField.DefaultLiteral.(ir.IntLiteral)
		if !ok || portLit.Number != "8080" {
			t.Fatalf("expected port default 8080, got %#v", portField.DefaultLiteral)
		}
		tagsDef := schema.Definitions[cfg.Fields[1].SchemaID]
		tagsList, ok := tagsDef.Shape.(ir.ListShape)
		if !ok || tagsList.Rules == nil {
			t.Fatalf("expected ListShape with rules for tags, got %#v", tagsDef.Shape)
		}
		if tagsList.Rules.MinLen == nil || *tagsList.Rules.MinLen != 1 ||
			tagsList.Rules.MaxLen == nil || *tagsList.Rules.MaxLen != 5 ||
			!tagsList.Rules.Unique {
			t.Fatalf("unexpected tags list rules: %+v", tagsList.Rules)
		}
	})

	t.Run("merges rules from referenced list definitions", func(t *testing.T) {
		t.Parallel()
		src := heredoc.Doc(`
			package rules
			import "list"
			#BaseTags: [...string] & list.MinItems(1)
			#UniqueTags: #BaseTags & list.UniqueItems()
			#AliasTags: #UniqueTags
			#Cfg: {
				tags: #AliasTags & list.MaxItems(5)
			}
		`)
		schema, err := extract.Source(t.Context(), "ref_list.cue", src)
		if err != nil {
			t.Fatalf("Source failed: %v", err)
		}
		cfg, ok := schema.Definitions["rules.#Cfg"].Shape.(ir.StructShape)
		if !ok || len(cfg.Fields) != 1 {
			t.Fatalf("unexpected #Cfg shape: %#v", schema.Definitions["rules.#Cfg"].Shape)
		}
		tagsDef := schema.Definitions[cfg.Fields[0].SchemaID]
		tagsList, ok := tagsDef.Shape.(ir.ListShape)
		if !ok || tagsList.Rules == nil {
			t.Fatalf("expected ListShape with merged rules, got %#v", tagsDef.Shape)
		}
		want := &ir.ListRules{
			MinLen: new(uint64(1)),
			MaxLen: new(uint64(5)),
			Unique: true,
		}
		if diff := cmp.Diff(want, tagsList.Rules); diff != "" {
			t.Fatalf("merged list rules mismatch (-want +got):\n%s", diff)
		}
	})

	t.Run("emits warning for unsupported list validator", func(t *testing.T) {
		t.Parallel()
		cases := []struct {
			name    string
			src     string
			wantMin *uint64
		}{
			{
				name: "optional field with list.Contains alongside MinItems",
				src: heredoc.Doc(`
					package rules
					import "list"
					#Cfg: {
						tags?: [...string] & list.MinItems(1) & list.Contains("x")
					}
				`),
				wantMin: new(uint64(1)),
			},
			{
				name: "optional field with standalone list.Contains",
				src: heredoc.Doc(`
					package rules
					import "list"
					#Cfg: {
						tags?: [...string] & list.Contains("x")
					}
				`),
				wantMin: nil,
			},
			{
				name: "required field with list.IsSortedStrings alongside MinItems",
				src: heredoc.Doc(`
					package rules
					import "list"
					#Cfg: {
						tags: [...string] & list.MinItems(1) & list.IsSortedStrings()
					}
				`),
				wantMin: new(uint64(1)),
			},
			{
				name: "required field with list.MatchN alongside MinItems",
				src: heredoc.Doc(`
					package rules
					import "list"
					#Cfg: {
						tags: [...string] & list.MinItems(1) & list.MatchN(0, "bad")
					}
				`),
				wantMin: new(uint64(1)),
			},
		}
		for _, tc := range cases {
			t.Run(tc.name, func(t *testing.T) {
				t.Parallel()
				schema, err := extract.Source(t.Context(), "unsupported_list.cue", tc.src)
				if err != nil {
					t.Fatalf("Source failed: %v", err)
				}
				found := false
				for _, diag := range schema.Diagnostics {
					if diag.Code == "kyu.go.unsupported_constraint" {
						found = true
						break
					}
				}
				if !found {
					t.Fatalf("expected kyu.go.unsupported_constraint diagnostic, got %+v", schema.Diagnostics)
				}
				cfg, ok := schema.Definitions["rules.#Cfg"].Shape.(ir.StructShape)
				if !ok || len(cfg.Fields) != 1 {
					t.Fatalf("unexpected #Cfg shape: %#v", schema.Definitions["rules.#Cfg"].Shape)
				}
				tagsList, ok := schema.Definitions[cfg.Fields[0].SchemaID].Shape.(ir.ListShape)
				if !ok {
					t.Fatalf("expected ListShape, got %#v", schema.Definitions[cfg.Fields[0].SchemaID].Shape)
				}
				var gotMin *uint64
				if tagsList.Rules != nil {
					gotMin = tagsList.Rules.MinLen
				}
				if diff := cmp.Diff(tc.wantMin, gotMin); diff != "" {
					t.Fatalf("MinLen mismatch (-want +got):\n%s", diff)
				}
			})
		}
	})

	t.Run("rejects conflicting list bounds", func(t *testing.T) {
		t.Parallel()
		cases := []struct {
			name string
			src  string
		}{
			{
				name: "direct conflict",
				src: heredoc.Doc(`
					package rules
					import "list"
					#Cfg: {
						tags: [...string] & list.MinItems(5) & list.MaxItems(2)
					}
				`),
			},
			{
				name: "referenced conflict",
				src: heredoc.Doc(`
					package rules
					import "list"
					#Tags: [...string] & list.MinItems(5)
					#Cfg: {
						tags: #Tags & list.MaxItems(2)
					}
				`),
			},
		}
		for _, tc := range cases {
			t.Run(tc.name, func(t *testing.T) {
				t.Parallel()
				_, err := extract.Source(t.Context(), "bad_bounds.cue", tc.src)
				extErr, ok := errors.AsType[*extract.Error](err)
				if !ok || extErr.Code != "kyu.go.eval_error" {
					t.Fatalf("expected kyu.go.eval_error, got %v", err)
				}
			})
		}
	})

	t.Run("unwraps referenced standalone list validators", func(t *testing.T) {
		t.Parallel()
		cases := []struct {
			name string
			src  string
		}{
			{
				name: "exported validator definitions",
				src: heredoc.Doc(`
					package rules
					import "list"
					#MinOne: list.MinItems(1)
					#Sorted: list.IsSortedStrings()
					#Cfg: {
						tags: [...string] & #MinOne & #Sorted
					}
				`),
			},
			{
				name: "hidden validator definitions",
				src: heredoc.Doc(`
					package rules
					import "list"
					_minOne: list.MinItems(1)
					_sorted: list.IsSortedStrings()
					#Cfg: {
						tags: [...string] & _minOne & _sorted
					}
				`),
			},
		}
		for _, tc := range cases {
			t.Run(tc.name, func(t *testing.T) {
				t.Parallel()
				schema, err := extract.Source(t.Context(), "ref_validators.cue", tc.src)
				if err != nil {
					t.Fatalf("Source failed: %v", err)
				}
				cfg, ok := schema.Definitions["rules.#Cfg"].Shape.(ir.StructShape)
				if !ok || len(cfg.Fields) != 1 {
					t.Fatalf("unexpected #Cfg shape: %#v", schema.Definitions["rules.#Cfg"].Shape)
				}
				tagsList, ok := schema.Definitions[cfg.Fields[0].SchemaID].Shape.(ir.ListShape)
				if !ok || tagsList.Rules == nil || tagsList.Rules.MinLen == nil || *tagsList.Rules.MinLen != 1 {
					t.Fatalf("expected MinLen=1 from referenced validator, got %#v", schema.Definitions[cfg.Fields[0].SchemaID].Shape)
				}
				found := false
				for _, diag := range schema.Diagnostics {
					if diag.Code == "kyu.go.unsupported_constraint" {
						found = true
						break
					}
				}
				if !found {
					t.Fatalf("expected kyu.go.unsupported_constraint warning for referenced validator, got %+v", schema.Diagnostics)
				}
			})
		}
	})

	t.Run("keeps concrete list builtins like list.Repeat structural", func(t *testing.T) {
		t.Parallel()
		src := heredoc.Doc(`
			package rules
			import "list"
			#Cfg: {
				tags: [...string] & list.Repeat(["x"], 3) & list.MinItems(1)
			}
		`)
		schema, err := extract.Source(t.Context(), "repeat_list.cue", src)
		if err != nil {
			t.Fatalf("Source failed: %v", err)
		}
		for _, diag := range schema.Diagnostics {
			if diag.Code == "kyu.go.unsupported_constraint" {
				t.Fatalf("unexpected unsupported_constraint diagnostic for concrete list.Repeat: %+v", diag)
			}
		}
		cfg, ok := schema.Definitions["rules.#Cfg"].Shape.(ir.StructShape)
		if !ok || len(cfg.Fields) != 1 {
			t.Fatalf("unexpected #Cfg shape: %#v", schema.Definitions["rules.#Cfg"].Shape)
		}
		tup, ok := schema.Definitions[cfg.Fields[0].SchemaID].Shape.(ir.TupleShape)
		if !ok || len(tup.Elements) != 3 {
			t.Fatalf("expected 3-element TupleShape from list.Repeat, got %#v", schema.Definitions[cfg.Fields[0].SchemaID].Shape)
		}
	})

	t.Run("deduplicates layered list reference DAG without exponential blowup", func(t *testing.T) {
		t.Parallel()
		var b strings.Builder
		b.WriteString("package dag\nimport \"list\"\n#L0: [...string] & list.MinItems(1)\n")
		for i := 1; i <= 24; i++ {
			b.WriteString("#L")
			b.WriteString(strconv.Itoa(i))
			b.WriteString(": #L")
			b.WriteString(strconv.Itoa(i - 1))
			b.WriteString(" & #L")
			b.WriteString(strconv.Itoa(i - 1))
			b.WriteByte('\n')
		}
		b.WriteString("#Cfg: { tags: #L24 & list.MaxItems(5) }\n")

		schema, err := extract.Source(t.Context(), "dag.cue", b.String())
		if err != nil {
			t.Fatalf("Source failed: %v", err)
		}
		cfg, ok := schema.Definitions["dag.#Cfg"].Shape.(ir.StructShape)
		if !ok || len(cfg.Fields) != 1 {
			t.Fatalf("unexpected #Cfg shape: %#v", schema.Definitions["dag.#Cfg"].Shape)
		}
		tagsList, ok := schema.Definitions[cfg.Fields[0].SchemaID].Shape.(ir.ListShape)
		if !ok || tagsList.Rules == nil {
			t.Fatalf("expected ListShape with rules, got %#v", schema.Definitions[cfg.Fields[0].SchemaID].Shape)
		}
		want := &ir.ListRules{
			MinLen: new(uint64(1)),
			MaxLen: new(uint64(5)),
		}
		if diff := cmp.Diff(want, tagsList.Rules); diff != "" {
			t.Fatalf("merged DAG list rules mismatch (-want +got):\n%s", diff)
		}
	})

	t.Run("multi-kind matchN validator stays AnyShape with warning", func(t *testing.T) {
		t.Parallel()
		src := heredoc.Doc(`
			package rules
			#Cfg: {
				val: matchN(1, [int, string])
			}
		`)
		schema, err := extract.Source(t.Context(), "matchn.cue", src)
		if err != nil {
			t.Fatalf("Source failed: %v", err)
		}
		cfg, ok := schema.Definitions["rules.#Cfg"].Shape.(ir.StructShape)
		if !ok || len(cfg.Fields) != 1 {
			t.Fatalf("unexpected #Cfg shape: %#v", schema.Definitions["rules.#Cfg"].Shape)
		}
		if _, ok := schema.Definitions[cfg.Fields[0].SchemaID].Shape.(ir.AnyShape); !ok {
			t.Fatalf("expected AnyShape for multi-kind matchN, got %#v", schema.Definitions[cfg.Fields[0].SchemaID].Shape)
		}
		found := false
		for _, diag := range schema.Diagnostics {
			if diag.Code == "kyu.go.unsupported_constraint" {
				found = true
				break
			}
		}
		if !found {
			t.Fatalf("expected kyu.go.unsupported_constraint warning for matchN, got %+v", schema.Diagnostics)
		}
	})

	t.Run("emits warning for scalar unsupported constraint without bounds", func(t *testing.T) {
		t.Parallel()
		cases := []struct {
			name string
			src  string
		}{
			{name: "int neq", src: `#N: int & !=5`},
			{
				name: "strings.HasPrefix",
				src: heredoc.Doc(`
					package rules
					import "strings"
					#S: string & strings.HasPrefix("x")
				`),
			},
		}
		for _, tc := range cases {
			t.Run(tc.name, func(t *testing.T) {
				t.Parallel()
				schema, err := extract.Source(t.Context(), "scalar_warn.cue", tc.src)
				if err != nil {
					t.Fatalf("Source failed: %v", err)
				}
				found := false
				for _, diag := range schema.Diagnostics {
					if diag.Code == "kyu.go.unsupported_constraint" {
						found = true
						break
					}
				}
				if !found {
					t.Fatalf("expected kyu.go.unsupported_constraint warning, got %+v", schema.Diagnostics)
				}
			})
		}
	})

	t.Run("handles validator-only list conjunction and warns on open tuple list validator", func(t *testing.T) {
		t.Parallel()
		src := heredoc.Doc(`
			package rules
			import "list"
			#Bounds: list.MinItems(1) & list.MaxItems(5)
			#Cfg: {
				bounded: [...string] & #Bounds
				openTuple: [string, ...string] & list.MaxItems(3)
			}
		`)
		schema, err := extract.Source(t.Context(), "validator_only.cue", src)
		if err != nil {
			t.Fatalf("Source failed: %v", err)
		}
		boundsList, ok := schema.Definitions["rules.#Bounds"].Shape.(ir.ListShape)
		if !ok || boundsList.Rules == nil {
			t.Fatalf("expected ListShape with rules for #Bounds, got %#v", schema.Definitions["rules.#Bounds"].Shape)
		}
		want := &ir.ListRules{MinLen: new(uint64(1)), MaxLen: new(uint64(5))}
		if diff := cmp.Diff(want, boundsList.Rules); diff != "" {
			t.Fatalf("#Bounds rules mismatch (-want +got):\n%s", diff)
		}
		cfg, ok := schema.Definitions["rules.#Cfg"].Shape.(ir.StructShape)
		if !ok || len(cfg.Fields) != 2 {
			t.Fatalf("unexpected #Cfg shape: %#v", schema.Definitions["rules.#Cfg"].Shape)
		}
		if _, ok := schema.Definitions[cfg.Fields[1].SchemaID].Shape.(ir.TupleShape); !ok {
			t.Fatalf("expected TupleShape for openTuple, got %#v", schema.Definitions[cfg.Fields[1].SchemaID].Shape)
		}
		found := false
		for _, diag := range schema.Diagnostics {
			if diag.Code == "kyu.go.unsupported_constraint" {
				found = true
				break
			}
		}
		if !found {
			t.Fatalf("expected kyu.go.unsupported_constraint warning for open tuple list.MaxItems(3), got %+v", schema.Diagnostics)
		}
	})

	t.Run("multi-kind validator conjunctions emit unsupported_constraint diagnostics", func(t *testing.T) {
		t.Parallel()
		cases := []struct {
			name          string
			src           string
			wantAnyShape  bool
			wantWarnCount int
		}{
			{
				name: "direct matchN conjunction",
				src: heredoc.Doc(`
					package rules
					#Cfg: {
						val: matchN(1, [int, string]) & matchN(1, [string, bool])
					}
				`),
				wantAnyShape:  true,
				wantWarnCount: 2,
			},
			{
				name: "referenced matchN conjunction",
				src: heredoc.Doc(`
					package rules
					#M1: matchN(1, [int, string])
					#M2: matchN(1, [string, bool])
					#Cfg: {
						val: #M1 & #M2
					}
				`),
				wantAnyShape:  true,
				wantWarnCount: 4, // #M1, #M2, and both terms inside #Cfg.val
			},
			{
				name: "hidden referenced matchN conjunction",
				src: heredoc.Doc(`
					package rules
					_m1: matchN(1, [int, string])
					_m2: matchN(1, [string, bool])
					#Cfg: {
						val: _m1 & _m2
					}
				`),
				wantAnyShape:  true,
				wantWarnCount: 2,
			},
			{
				name: "mixed matchN and exact-list validator warns once per term",
				src: heredoc.Doc(`
					package rules
					import "list"
					#Cfg: {
						val: matchN(1, [int, string]) & list.IsSortedStrings()
					}
				`),
				wantAnyShape:  false,
				wantWarnCount: 2,
			},
			{
				name: "multi-kind disjunction and matchN validator warns before AnyShape",
				src: heredoc.Doc(`
					package rules
					#Cfg: {
						val: (int | string) & matchN(1, [string, bool])
					}
				`),
				wantAnyShape:  true,
				wantWarnCount: 2,
			},
			{
				name: "disjunction narrowed to single scalar emits no warning",
				src: heredoc.Doc(`
					package rules
					#Cfg: {
						val: (int | string) & (string | bool)
					}
				`),
				wantAnyShape:  false,
				wantWarnCount: 0,
			},
			{
				name: "scalar-narrowed disjunction with matchN warns on matchN only",
				src: heredoc.Doc(`
					package rules
					#Cfg: {
						val: (int | string) & (string | bool) & matchN(1, ["a", "b"])
					}
				`),
				wantAnyShape:  false,
				wantWarnCount: 1,
			},
			{
				name: "referenced plain-kind disjunctions narrowed to scalar emit no warning",
				src: heredoc.Doc(`
					package rules
					#A: int | string
					#B: string | bool
					#Cfg: {
						val: #A & #B
					}
				`),
				wantAnyShape:  false,
				wantWarnCount: 0,
			},
			{
				name: "disjunction with regex constraint narrowed to scalar warns",
				src: heredoc.Doc(`
					package rules
					#Cfg: {
						val: (int | =~"^a") & (string | bool)
					}
				`),
				wantAnyShape:  false,
				wantWarnCount: 1,
			},
			{
				name: "disjunction with literals narrowed to scalar warns",
				src: heredoc.Doc(`
					package rules
					#Cfg: {
						val: ("a" | "b" | int) & (string | bool)
					}
				`),
				wantAnyShape:  false,
				wantWarnCount: 1,
			},
			{
				name: "nullable union narrowed to scalar emits no warning",
				src: heredoc.Doc(`
					package rules
					#Cfg: {
						val: (null | string) & (string | bool)
					}
				`),
				wantAnyShape:  false,
				wantWarnCount: 0,
			},
			{
				name: "nested referenced plain-kind union narrowed to scalar emits no warning",
				src: heredoc.Doc(`
					package rules
					#X: int
					#A: #X | string
					#B: string | bool
					#Cfg: {
						val: #A & #B
					}
				`),
				wantAnyShape:  false,
				wantWarnCount: 0,
			},
		}
		for _, tc := range cases {
			t.Run(tc.name, func(t *testing.T) {
				t.Parallel()
				schema, err := extract.Source(t.Context(), "multikind_conj.cue", tc.src)
				if err != nil {
					t.Fatalf("Source failed: %v", err)
				}
				cfg, ok := schema.Definitions["rules.#Cfg"].Shape.(ir.StructShape)
				if !ok || len(cfg.Fields) != 1 {
					t.Fatalf("unexpected #Cfg shape: %#v", schema.Definitions["rules.#Cfg"].Shape)
				}
				valShape := schema.Definitions[cfg.Fields[0].SchemaID].Shape
				_, isAny := valShape.(ir.AnyShape)
				if isAny != tc.wantAnyShape {
					t.Fatalf("AnyShape = %v, want %v (got %#v)", isAny, tc.wantAnyShape, valShape)
				}
				warnCount := 0
				for _, diag := range schema.Diagnostics {
					if diag.Code == "kyu.go.unsupported_constraint" {
						warnCount++
					}
				}
				if warnCount != tc.wantWarnCount {
					t.Fatalf("unsupported_constraint count = %d, want %d (diagnostics: %+v)", warnCount, tc.wantWarnCount, schema.Diagnostics)
				}
			})
		}
	})

	t.Run("struct MinFields MaxFields and abstract strict comprehension schemas", func(t *testing.T) {
		t.Parallel()
		src := heredoc.Doc(`
			package strict
			import "list"
			import "struct"

			#Parser: "text" | "enum_str" | "toggle"

			#Entry: {
				name!:   string & !=""
				parser!: #Parser
				on?:     string & !=""
				off?:    string & !=""
			}

			#Base: {
				cfgs!: {
					[string & !=""]: string & !=""
				} & struct.MinFields(1)
				entries!: [...#Entry] & list.MinItems(1)
				meta!: {
					[string]: int
				} & struct.MinFields(1) & struct.MaxFields(8)
				onlyMin!: struct.MinFields(2)
			}

			#BaseStrict: #Base & {
				cfgs:       _
				entries:    _
				_cfgNames:  {for k, _ in cfgs {(k): true}}
				_entryKeys: [for e in entries {e.name}]
				_unique:    list.UniqueItems() & _entryKeys
				entries: [...{
					parser: _
					if parser == "toggle" {
						on!:  string & !=""
						off!: string & !=""
					}
				}]
			}
		`)
		schema, err := extract.Source(t.Context(), "strict.cue", src)
		if err != nil {
			t.Fatalf("Source failed: %v", err)
		}
		if len(schema.Diagnostics) == 0 {
			t.Fatalf("expected unsupported_constraint warnings for non-regex map key and unresolved comprehension, got 0")
		}
		for _, diag := range schema.Diagnostics {
			if diag.Code != "kyu.go.unsupported_constraint" || diag.Severity != ir.SeverityWarning {
				t.Fatalf("unexpected diagnostic: %+v", diag)
			}
		}

		for _, defID := range []string{"strict.#Base", "strict.#BaseStrict"} {
			st, ok := schema.Definitions[defID].Shape.(ir.StructShape)
			if !ok {
				t.Fatalf("%s shape = %T, want ir.StructShape", defID, schema.Definitions[defID].Shape)
			}
			fields := make(map[string]ir.StructField, len(st.Fields))
			for _, f := range st.Fields {
				fields[f.Name] = f
			}

			cfgsDef := schema.Definitions[fields["cfgs"].SchemaID]
			constrained, ok := cfgsDef.Shape.(ir.ConstrainedShape)
			if !ok {
				t.Fatalf("%s.cfgs shape = %T, want ir.ConstrainedShape", defID, cfgsDef.Shape)
			}
			wantRules := []ir.ConstraintRule{ir.MinFieldsRule{Kind: "min-fields", Count: 1}}
			if diff := cmp.Diff(wantRules, constrained.Rules); diff != "" {
				t.Fatalf("%s.cfgs rules mismatch (-want +got):\n%s", defID, diff)
			}
			if _, ok := schema.Definitions[constrained.Inner].Shape.(ir.MapShape); !ok {
				t.Fatalf("%s.cfgs inner = %T, want ir.MapShape", defID, schema.Definitions[constrained.Inner].Shape)
			}

			entriesDef := schema.Definitions[fields["entries"].SchemaID]
			listShape, ok := entriesDef.Shape.(ir.ListShape)
			if !ok || listShape.Rules == nil || listShape.Rules.MinLen == nil || *listShape.Rules.MinLen != 1 {
				t.Fatalf("%s.entries = %#v, want ListShape with MinLen=1", defID, entriesDef.Shape)
			}
		}

		// Verify meta carries both MinFields and MaxFields rules.
		base, ok := schema.Definitions["strict.#Base"].Shape.(ir.StructShape)
		if !ok {
			t.Fatalf("strict.#Base shape = %T, want ir.StructShape", schema.Definitions["strict.#Base"].Shape)
		}
		var metaID, onlyMinID string
		for _, f := range base.Fields {
			switch f.Name {
			case "meta":
				metaID = f.SchemaID
			case "onlyMin":
				onlyMinID = f.SchemaID
			}
		}
		metaShape, ok := schema.Definitions[metaID].Shape.(ir.ConstrainedShape)
		if !ok {
			t.Fatalf("meta shape = %T, want ir.ConstrainedShape", schema.Definitions[metaID].Shape)
		}
		wantMeta := []ir.ConstraintRule{
			ir.MinFieldsRule{Kind: "min-fields", Count: 1},
			ir.MaxFieldsRule{Kind: "max-fields", Count: 8},
		}
		if diff := cmp.Diff(wantMeta, metaShape.Rules); diff != "" {
			t.Fatalf("meta rules mismatch (-want +got):\n%s", diff)
		}
		onlyMinShape, ok := schema.Definitions[onlyMinID].Shape.(ir.ConstrainedShape)
		if !ok || len(onlyMinShape.Rules) != 1 {
			t.Fatalf("onlyMin shape = %#v, want ConstrainedShape with 1 rule", schema.Definitions[onlyMinID].Shape)
		}
	})

	t.Run("conflicting struct MinFields and MaxFields fails", func(t *testing.T) {
		t.Parallel()
		cases := []struct {
			name string
			src  string
		}{
			{
				name: "min exceeds max",
				src: heredoc.Doc(`
					package conflict
					import "struct"
					#Bad: {
						m: { [string]: int } & struct.MinFields(5) & struct.MaxFields(2)
					}
				`),
			},
			{
				name: "declared fields exceed max",
				src: heredoc.Doc(`
					package conflict
					import "struct"
					#Bad: {
						m: { a: 1, b: 2 } & struct.MaxFields(1)
					}
				`),
			},
			{
				name: "closed struct fewer fields than min",
				src: heredoc.Doc(`
					package conflict
					import "struct"
					#Bad: { a?: int } & struct.MinFields(2)
				`),
			},
			{
				name: "every disjunction arm exceeds max",
				src: heredoc.Doc(`
					package conflict
					import "struct"
					#Bad: ({ a: 1, b: 2 } | { c: 1, d: 2 }) & struct.MaxFields(1)
				`),
			},
		}
		for _, tc := range cases {
			t.Run(tc.name, func(t *testing.T) {
				t.Parallel()
				if _, err := extract.Source(t.Context(), "conflict.cue", tc.src); err == nil {
					t.Fatalf("expected struct bounds error, got nil")
				}
			})
		}
	})

	t.Run("struct conjunction preserves closedness and handles disjunction operands", func(t *testing.T) {
		t.Parallel()
		src := heredoc.Doc(`
			package rules
			import "struct"

			#ClosedMin: { a?: int, b?: string } & struct.MinFields(1)
			#NestedClosed: { inner: { leaf: int } } & struct.MinFields(1)
			#UnionMin: ({ a!: int } | { b!: string }) & struct.MinFields(1)
			distUnion: ({ a!: int } | { b!: string }) & { c: int } & struct.MinFields(1)
		`)
		schema, err := extract.Source(t.Context(), "struct_conj_edge.cue", src)
		if err != nil {
			t.Fatalf("Source failed: %v", err)
		}
		if len(schema.Diagnostics) != 0 {
			t.Fatalf("expected 0 diagnostics, got %+v", schema.Diagnostics)
		}

		closedMin, ok := schema.Definitions["rules.#ClosedMin"].Shape.(ir.ConstrainedShape)
		if !ok {
			t.Fatalf("#ClosedMin shape = %T, want ir.ConstrainedShape", schema.Definitions["rules.#ClosedMin"].Shape)
		}
		closedInner, ok := schema.Definitions[closedMin.Inner].Shape.(ir.StructShape)
		if !ok {
			t.Fatalf("#ClosedMin inner = %T, want ir.StructShape", schema.Definitions[closedMin.Inner].Shape)
		}
		if closedInner.Openness != ir.OpennessClosed {
			t.Fatalf("#ClosedMin inner openness = %q, want %q", closedInner.Openness, ir.OpennessClosed)
		}

		nestedClosed, ok := schema.Definitions["rules.#NestedClosed"].Shape.(ir.ConstrainedShape)
		if !ok {
			t.Fatalf("#NestedClosed shape = %T, want ir.ConstrainedShape", schema.Definitions["rules.#NestedClosed"].Shape)
		}
		nestedOuter, ok := schema.Definitions[nestedClosed.Inner].Shape.(ir.StructShape)
		if !ok || len(nestedOuter.Fields) != 1 {
			t.Fatalf("#NestedClosed inner = %#v, want 1-field StructShape", schema.Definitions[nestedClosed.Inner].Shape)
		}
		nestedLeaf, ok := schema.Definitions[nestedOuter.Fields[0].SchemaID].Shape.(ir.StructShape)
		if !ok || nestedLeaf.Openness != ir.OpennessClosed {
			t.Fatalf("#NestedClosed.inner = %#v, want closed StructShape", schema.Definitions[nestedOuter.Fields[0].SchemaID].Shape)
		}

		for _, defID := range []string{"rules.#UnionMin", "rules.distUnion"} {
			unionMin, ok := schema.Definitions[defID].Shape.(ir.ConstrainedShape)
			if !ok {
				t.Fatalf("%s shape = %T, want ir.ConstrainedShape", defID, schema.Definitions[defID].Shape)
			}
			disj, ok := schema.Definitions[unionMin.Inner].Shape.(ir.DisjunctionShape)
			if !ok || len(disj.Branches) != 2 {
				t.Fatalf("%s inner = %#v, want 2-branch DisjunctionShape", defID, schema.Definitions[unionMin.Inner].Shape)
			}
			for _, branch := range disj.Branches {
				arm, ok := schema.Definitions[branch.SchemaID].Shape.(ir.StructShape)
				if !ok {
					t.Fatalf("%s branch %s = %#v, want StructShape", defID, branch.SchemaID, schema.Definitions[branch.SchemaID].Shape)
				}
				if defID == "rules.#UnionMin" && arm.Openness != ir.OpennessClosed {
					t.Fatalf("%s branch %s openness = %q, want %q", defID, branch.SchemaID, arm.Openness, ir.OpennessClosed)
				}
				if defID == "rules.distUnion" && len(arm.Fields) != 2 {
					t.Fatalf("%s branch %s fields = %d, want 2 (distributed c field)", defID, branch.SchemaID, len(arm.Fields))
				}
			}
		}
	})

	t.Run("closed struct with unresolved comprehension and MinFields warns instead of rejecting", func(t *testing.T) {
		t.Parallel()
		src := heredoc.Doc(`
			package rules
			import "struct"

			#Guarded: {
				on: bool
				if on {
					x: int
				}
			} & struct.MinFields(2)
		`)
		schema, err := extract.Source(t.Context(), "guarded_min.cue", src)
		if err != nil {
			t.Fatalf("Source failed: %v", err)
		}
		if len(schema.Diagnostics) == 0 || schema.Diagnostics[0].Code != "kyu.go.unsupported_constraint" {
			t.Fatalf("expected unsupported_constraint warning, got %+v", schema.Diagnostics)
		}
		guarded, ok := schema.Definitions["rules.#Guarded"].Shape.(ir.ConstrainedShape)
		if !ok {
			t.Fatalf("#Guarded shape = %T, want ir.ConstrainedShape", schema.Definitions["rules.#Guarded"].Shape)
		}
		st, ok := schema.Definitions[guarded.Inner].Shape.(ir.StructShape)
		if !ok || st.Openness != ir.OpennessClosed {
			t.Fatalf("#Guarded inner = %#v, want closed StructShape", schema.Definitions[guarded.Inner].Shape)
		}
	})

	t.Run("bottom pattern and non-exact key pattern warn instead of aborting or silently dropping", func(t *testing.T) {
		t.Parallel()
		cases := []struct {
			name          string
			src           string
			wantWarnCount int
			wantKeyRegex  string
		}{
			{
				name: "bottom pattern forbids prefix keys",
				src: heredoc.Doc(`
					package pats
					#Obj: {
						name: string
						[=~"^_"]: _|_
					}
				`),
				wantWarnCount: 1,
			},
			{
				name: "regex conjunction loses second regex and warns",
				src: heredoc.Doc(`
					package pats
					#Obj: {
						[=~"^a" & =~"z$"]: int
					}
				`),
				wantWarnCount: 1,
				wantKeyRegex:  "^a",
			},
			{
				name: "disjunction key pattern warns",
				src: heredoc.Doc(`
					package pats
					#Obj: {
						["a" | "b"]: int
					}
				`),
				wantWarnCount: 1,
			},
			{
				name: "exact single regex key pattern emits no warning",
				src: heredoc.Doc(`
					package pats
					#Obj: {
						[=~"^[a-z]+$"]: int
					}
				`),
				wantWarnCount: 0,
				wantKeyRegex:  "^[a-z]+$",
			},
		}
		for _, tc := range cases {
			t.Run(tc.name, func(t *testing.T) {
				t.Parallel()
				schema, err := extract.Source(t.Context(), "pats.cue", tc.src)
				if err != nil {
					t.Fatalf("Source failed: %v", err)
				}
				warnCount := 0
				for _, diag := range schema.Diagnostics {
					if diag.Code == "kyu.go.unsupported_constraint" {
						warnCount++
					}
				}
				if warnCount != tc.wantWarnCount {
					t.Fatalf("unsupported_constraint count = %d, want %d (diagnostics: %+v)", warnCount, tc.wantWarnCount, schema.Diagnostics)
				}
				if tc.wantKeyRegex != "" {
					mp, ok := schema.Definitions["pats.#Obj"].Shape.(ir.MapShape)
					if !ok || mp.KeyPattern != tc.wantKeyRegex {
						t.Fatalf("shape = %#v, want MapShape with KeyPattern=%q", schema.Definitions["pats.#Obj"].Shape, tc.wantKeyRegex)
					}
				}
			})
		}
	})
}
