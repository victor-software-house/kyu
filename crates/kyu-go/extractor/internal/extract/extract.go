package extract

import (
	"context"
	"fmt"
	"path/filepath"
	"runtime/debug"
	"strings"
	"sync"

	"cuelang.org/go/cue"
	"cuelang.org/go/cue/ast"
	"cuelang.org/go/cue/build"
	"cuelang.org/go/cue/cuecontext"
	cueerrors "cuelang.org/go/cue/errors"
	"cuelang.org/go/cue/load"
	"cuelang.org/go/cue/parser"

	"github.com/victor-software-house/kyu/crates/kyu-go/extractor/internal/ir"
)

const fallbackCueVersion = "v0.18.1"

var cueModuleVersion = sync.OnceValue(func() string {
	info, ok := debug.ReadBuildInfo()
	if !ok {
		return fallbackCueVersion
	}
	for _, dep := range info.Deps {
		if dep.Path == "cuelang.org/go" && dep.Version != "" && dep.Version != "(devel)" {
			return dep.Version
		}
	}
	return fallbackCueVersion
})

// Source parses inline `CUE` text into schema `IR`.
func Source(ctx context.Context, file, source string) (ir.Schema, error) {
	if err := checkDeadline(ctx); err != nil {
		return ir.Schema{}, err
	}
	if file == "" {
		file = "schema.cue"
	}
	parsed, err := parser.ParseFile(file, source, parser.ParseComments)
	if err != nil {
		return ir.Schema{}, cueErr("kyu.go.parse_error", err)
	}

	cctx := cuecontext.New()
	val := cctx.BuildFile(parsed)
	if err := checkDeadline(ctx); err != nil {
		return ir.Schema{}, err
	}
	if err := val.Err(); err != nil {
		return ir.Schema{}, cueErr("kyu.go.eval_error", err)
	}

	l := newLowerer(ctx, parsed.PackageName(), cueModuleVersion())
	if pkgName := parsed.PackageName(); pkgName != "" {
		l.schema.Packages = []ir.PackageRecord{{
			Name:       pkgName,
			ImportPath: pkgName,
			Docs:       packageDocs(parsed),
			Attributes: fileAttrs(parsed),
		}}
	}
	if err := l.lowerRoot(val); err != nil {
		return ir.Schema{}, err
	}
	if strings.TrimSpace(source) == "" {
		l.schema.Diagnostics = append(l.schema.Diagnostics, ir.DiagnosticEntry{
			Code:     "kyu.go.empty_source",
			Severity: ir.SeverityWarning,
			Message:  "source file contains no definitions",
			Span: &ir.SourceSpan{
				File:   file,
				Line:   1,
				Column: 1,
			},
		})
	}
	return l.schema, nil
}

// Dir loads a `CUE` folder with module and import support.
func Dir(ctx context.Context, dir, pkg string) (ir.Schema, error) {
	if err := checkDeadline(ctx); err != nil {
		return ir.Schema{}, err
	}
	cctx := cuecontext.New()
	inst, val, err := loadInstance(cctx, dir, pkg)
	if err != nil {
		return ir.Schema{}, err
	}
	if err := checkDeadline(ctx); err != nil {
		return ir.Schema{}, err
	}

	l := newLowerer(ctx, inst.PkgName, cueModuleVersion())
	if inst.Module != "" {
		l.schema.ModulePath = inst.Module
	}
	if inst.PkgName != "" {
		importPath := inst.ImportPath
		if importPath == "" {
			importPath = inst.PkgName
		}
		l.schema.Packages = []ir.PackageRecord{{
			Name:       inst.PkgName,
			ImportPath: importPath,
		}}
	}
	if err := l.lowerRoot(val); err != nil {
		return ir.Schema{}, err
	}
	return l.schema, nil
}

// EvalJSON turns concrete `CUE` text or a folder into JSON.
func EvalJSON(ctx context.Context, file, source, dir string) (string, error) {
	if err := checkDeadline(ctx); err != nil {
		return "", err
	}
	cctx := cuecontext.New()
	val, err := loadOrCompile(cctx, dir, "", file, "config.cue", source)
	if err != nil {
		return "", err
	}
	if err := checkDeadline(ctx); err != nil {
		return "", err
	}
	if err := val.Validate(cue.Concrete(true)); err != nil {
		return "", cueErr("kyu.go.eval_error", err)
	}
	if err := checkDeadline(ctx); err != nil {
		return "", err
	}
	encoded, err := val.MarshalJSON()
	if err != nil {
		return "", cueErr("kyu.go.eval_error", err)
	}
	if err := checkDeadline(ctx); err != nil {
		return "", err
	}
	return string(encoded), nil
}

// Vet checks a JSON payload against a `CUE` schema.
func Vet(ctx context.Context, req *VetRequest) error {
	if err := checkDeadline(ctx); err != nil {
		return err
	}
	cctx := cuecontext.New()
	schemaVal, err := loadOrCompile(cctx, req.SchemaDir, "", req.SchemaFile, "schema.cue", req.SchemaSource)
	if err != nil {
		return err
	}
	if err := checkDeadline(ctx); err != nil {
		return err
	}

	if req.Definition != "" {
		schemaVal = schemaVal.LookupPath(cue.ParsePath(req.Definition))
		if !schemaVal.Exists() {
			return &Error{
				Code:    "kyu.go.vet_error",
				Message: fmt.Sprintf("definition %q not found in schema", req.Definition),
			}
		}
	}

	payloadVal := cctx.CompileString(req.PayloadJSON, cue.Filename("payload.json"))
	if err := checkDeadline(ctx); err != nil {
		return err
	}
	if err := payloadVal.Err(); err != nil {
		return cueErr("kyu.go.vet_error", err)
	}

	unified := schemaVal.Unify(payloadVal)
	if err := checkDeadline(ctx); err != nil {
		return err
	}
	if err := unified.Validate(cue.Concrete(true)); err != nil {
		return cueErr("kyu.go.vet_error", err)
	}
	return checkDeadline(ctx)
}

func loadOrCompile(cctx *cue.Context, dir, pkg, file, defaultFile, source string) (cue.Value, error) {
	if dir != "" {
		_, val, err := loadInstance(cctx, dir, pkg)
		return val, err
	}
	if file == "" {
		file = defaultFile
	}
	val := cctx.CompileString(source, cue.Filename(file))
	if err := val.Err(); err != nil {
		return cue.Value{}, cueErr("kyu.go.eval_error", err)
	}
	return val, nil
}

func loadInstance(cctx *cue.Context, dir, pkg string) (*build.Instance, cue.Value, error) {
	absDir, err := filepath.Abs(dir)
	if err != nil {
		return nil, cue.Value{}, &Error{
			Code:    "kyu.go.load_error",
			Message: fmt.Sprintf("invalid directory %q: %v", dir, err),
			Err:     err,
		}
	}
	instances := load.Instances([]string{"."}, &load.Config{
		Dir:     absDir,
		Package: pkg,
	})
	if len(instances) == 0 {
		return nil, cue.Value{}, &Error{
			Code:    "kyu.go.load_error",
			Message: fmt.Sprintf("no CUE instances found in %q", dir),
		}
	}
	inst := instances[0]
	if inst.Err != nil {
		return nil, cue.Value{}, cueErr("kyu.go.load_error", inst.Err)
	}
	val := cctx.BuildInstance(inst)
	if err := val.Err(); err != nil {
		return nil, cue.Value{}, cueErr("kyu.go.eval_error", err)
	}
	return inst, val, nil
}

func cueErr(code string, err error) error {
	if err == nil {
		return &Error{Code: code, Message: "unknown CUE error"}
	}
	var span *ir.SourceSpan
	for _, pos := range cueerrors.Positions(err) {
		if converted := spanFromPos(pos); converted != nil {
			span = converted
			break
		}
	}
	return &Error{
		Code:    code,
		Message: strings.TrimSpace(cueerrors.Details(err, nil)),
		Span:    span,
		Err:     err,
	}
}

func packageDocs(file *ast.File) []string {
	for _, decl := range file.Decls {
		if pkg, ok := decl.(*ast.Package); ok {
			return docsFromGroups(ast.Comments(pkg))
		}
	}
	return nil
}

func fileAttrs(file *ast.File) []ir.RawAttribute {
	var out []ir.RawAttribute
	for _, decl := range file.Decls {
		attr, ok := decl.(*ast.Attribute)
		if !ok {
			continue
		}
		name, body := splitRawAttr(attr.Text)
		if name != "" {
			out = append(out, ir.RawAttribute{
				Name: name,
				Body: body,
				Span: spanFromPos(attr.Pos()),
			})
		}
	}
	return out
}

func splitRawAttr(raw string) (string, string) {
	trimmed := strings.TrimPrefix(strings.TrimSpace(raw), "@")
	open := strings.IndexByte(trimmed, '(')
	if open <= 0 || !strings.HasSuffix(trimmed, ")") {
		return "", ""
	}
	return trimmed[:open], trimmed[open+1 : len(trimmed)-1]
}
