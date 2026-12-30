package extract

import (
	"context"
	"fmt"
	"math/big"
	"strconv"
	"strings"

	"cuelang.org/go/cue"

	"github.com/victor-software-house/kyu/crates/kyu-go/extractor/internal/ir"
)

const maxLowerDepth = 128

type collapseMode uint8

const (
	collapseStandalone collapseMode = iota
	collapseStructField
)

var maxI128 = new(big.Int).Sub(new(big.Int).Lsh(big.NewInt(1), 127), big.NewInt(1))

type loweredValue struct {
	shape          ir.Shape
	defaultLiteral ir.Literal
	nullable       bool
}

type lowerer struct {
	ctx         context.Context
	pkgName     string
	root        cue.Value
	schema      ir.Schema
	rootNames   map[string]struct{}
	depth       int
	forceClosed bool
}

func newLowerer(ctx context.Context, pkgName, cueVersion string) *lowerer {
	return &lowerer{
		ctx:       ctx,
		pkgName:   pkgName,
		schema:    ir.NewEmptySchema(cueVersion),
		rootNames: make(map[string]struct{}),
	}
}

func (l *lowerer) qualifyID(name string) string {
	if l.pkgName == "" {
		return name
	}
	return l.pkgName + "." + name
}

func (l *lowerer) lowerRoot(root cue.Value) error {
	if err := checkDeadline(l.ctx); err != nil {
		return err
	}
	l.root = root
	iter, err := root.Fields(cue.Definitions(true), cue.Optional(true))
	if err != nil {
		return cueErr("kyu.go.eval_error", err)
	}

	type topEntry struct {
		name  string
		isDef bool
		val   cue.Value
	}
	var entries []topEntry
	for iter.Next() {
		sel := iter.Selector()
		name, ok := selectorName(sel)
		if !ok {
			continue
		}
		l.rootNames[name] = struct{}{}
		entries = append(entries, topEntry{
			name:  name,
			isDef: sel.IsDefinition(),
			val:   iter.Value(),
		})
	}

	var defRoots []string
	var fieldRoots []string
	for _, entry := range entries {
		if err := checkDeadline(l.ctx); err != nil {
			return err
		}
		id := l.qualifyID(entry.name)
		attrs := extractAttrs(entry.val, cue.DeclAttr|cue.FieldAttr)
		lowered, err := l.lowerValue(id, entry.val, collapseStandalone)
		if err != nil {
			return err
		}
		l.schema.Definitions[id] = ir.Definition{
			ID:         id,
			CuePath:    id,
			RustStem:   toRustStem(entry.name),
			Docs:       docsFromGroups(entry.val.Doc()),
			Span:       spanFromPos(entry.val.Pos()),
			Attributes: attrs,
			Deprecated: extractDeprecated(attrs),
			Shape:      lowered.shape,
		}
		if entry.isDef {
			defRoots = append(defRoots, id)
		} else {
			fieldRoots = append(fieldRoots, id)
		}
	}

	l.reclassifyDisjunctions()

	if len(defRoots) > 0 {
		l.schema.Roots = defRoots
	} else if len(fieldRoots) > 0 {
		l.schema.Roots = fieldRoots
	}
	return nil
}

func (l *lowerer) reclassifyDisjunctions() {
	for id := range l.schema.Definitions {
		def := l.schema.Definitions[id]
		disj, ok := def.Shape.(ir.DisjunctionShape)
		if !ok {
			continue
		}
		form, tagField := classifyDisjunction(disj.Branches, l.schema.Definitions)
		if disj.Form != form || disj.TagField != tagField {
			disj.Form = form
			disj.TagField = tagField
			def.Shape = disj
			l.schema.Definitions[id] = def
		}
	}
}

func (l *lowerer) refTarget(v cue.Value, pathID string) (string, bool) {
	refRoot, refPath := v.ReferencePath()
	if !refRoot.Exists() || len(refRoot.Path().Selectors()) != 0 {
		return "", false
	}
	if !samePackageRoot(l.root, refRoot) {
		return "", false
	}
	sels := refPath.Selectors()
	if len(sels) != 1 {
		return "", false
	}
	name, ok := selectorName(sels[0])
	if !ok {
		return "", false
	}
	if _, ok := l.rootNames[name]; !ok {
		return "", false
	}
	target := l.qualifyID(name)
	if target == pathID && l.depth == 1 {
		return "", false
	}
	return target, true
}

func samePackageRoot(localRoot, refRoot cue.Value) bool {
	localInst := localRoot.BuildInstance()
	refInst := refRoot.BuildInstance()
	if localInst != nil || refInst != nil {
		return localInst == refInst
	}
	return localRoot.Source() == refRoot.Source()
}

func selectorName(sel cue.Selector) (string, bool) {
	if sel.PkgPath() != "" {
		return "", false
	}
	if sel.IsDefinition() {
		return sel.String(), true
	}
	if sel.LabelType() == cue.StringLabel {
		return sel.Unquoted(), true
	}
	return "", false
}

func (l *lowerer) lowerValue(pathID string, v cue.Value, mode collapseMode) (loweredValue, error) {
	if err := checkDeadline(l.ctx); err != nil {
		return loweredValue{}, err
	}
	if l.depth >= maxLowerDepth {
		return loweredValue{}, &Error{
			Code:    "kyu.go.max_depth",
			Message: fmt.Sprintf("recursion depth exceeded at %q", pathID),
			Span:    spanFromPos(v.Pos()),
		}
	}
	l.depth++
	defer func() { l.depth-- }()

	op, args := v.Expr()
	if op == cue.AndOp && len(args) > 1 {
		if single, ok := singleNonTopArg(args); ok {
			return l.lowerValue(pathID, single, mode)
		}
	}
	if op == cue.OrOp && len(args) > 1 {
		return l.lowerDisjunction(pathID, v, args, mode)
	}

	// Pull any concrete default (`*8080 | #Port`) before checking refs.
	var attachedDefault ir.Literal
	defVal, hasDefault := v.Default()
	if hasDefault {
		if lit, ok := extractConcreteLiteral(defVal); ok {
			attachedDefault = lit
		}
	}

	if op != cue.AndOp {
		if target, ok := l.refTarget(v, pathID); ok {
			return loweredValue{
				shape:          ir.RefShape{Kind: "ref", Target: target},
				defaultLiteral: attachedDefault,
			}, nil
		}
	}

	// List checks (`[...string] & list.MinItems(1)`) and struct checks
	// (`{[string]: string} & struct.MinFields(1)`) fail `v.Err()` on the
	// open-list default `[]` and open-struct default `{}`, so lower them
	// before `v.Err()`.
	if op == cue.AndOp && len(args) > 1 && (v.IncompleteKind() == cue.BottomKind || v.IncompleteKind()&cue.ListKind != 0) {
		if lowered, handled, err := l.tryLowerListConjunction(pathID, args); handled || err != nil {
			if err == nil && lowered.defaultLiteral == nil {
				lowered.defaultLiteral = attachedDefault
			}
			return lowered, err
		}
	}
	if op == cue.AndOp && len(args) > 1 && (v.IncompleteKind() == cue.BottomKind || v.IncompleteKind()&cue.StructKind != 0) {
		if lowered, handled, err := l.tryLowerStructConjunction(pathID, v, args); handled || err != nil {
			if err == nil && lowered.defaultLiteral == nil {
				lowered.defaultLiteral = attachedDefault
			}
			return lowered, err
		}
	}

	if err := v.Err(); err != nil {
		if v.Validate(cue.Concrete(false)) == nil && canLowerAsStruct(v) {
			l.warnUnresolvedComprehension(v, err)
			lowered, structErr := l.lowerStruct(pathID, v)
			if structErr == nil && lowered.defaultLiteral == nil {
				lowered.defaultLiteral = attachedDefault
			}
			return lowered, structErr
		}
		return loweredValue{}, cueErr("kyu.go.eval_error", err)
	}

	if op == cue.AndOp && len(args) > 1 {
		if lowered, handled, err := l.tryLowerConjunction(pathID, v, args); handled || err != nil {
			if err == nil && lowered.defaultLiteral == nil {
				lowered.defaultLiteral = attachedDefault
			}
			return lowered, err
		}
	}

	if shape, ok := tryLowerUnaryOp(op, args); ok {
		return loweredValue{shape: shape, defaultLiteral: attachedDefault}, nil
	}

	if v.IncompleteKind() == cue.ListKind && v.Kind() != cue.ListKind {
		if rule := tryLowerStdlibListTerm(v, op, args); rule != nil {
			anyID := l.registerOrRef(pathID+".$elem", "Item", ir.AnyShape{Kind: "any"})
			return loweredValue{
				shape: ir.ListShape{
					Kind:    "list",
					Element: anyID,
					Rules:   rule,
				},
				defaultLiteral: attachedDefault,
			}, nil
		}
	}
	if v.IncompleteKind() == cue.StructKind && v.Kind() != cue.StructKind {
		if bounds := tryLowerStdlibStructTerm(op, args); bounds != nil {
			innerID := l.registerOrRef(pathID+".$inner", "Inner", ir.StructShape{
				Kind:     "struct",
				Openness: ir.OpennessOpen,
				Fields:   []ir.StructField{},
			})
			return loweredValue{
				shape: ir.ConstrainedShape{
					Kind:  "constrained",
					Inner: innerID,
					Rules: bounds.toRules(),
				},
				defaultLiteral: attachedDefault,
			}, nil
		}
	}
	if op == cue.CallOp {
		switch {
		case v.Kind() != cue.ListKind && v.IncompleteKind()&cue.ListKind != 0:
			l.warnUnsupportedConstraint(v)
			if v.IncompleteKind() == cue.ListKind {
				anyID := l.registerOrRef(pathID+".$elem", "Item", ir.AnyShape{Kind: "any"})
				return loweredValue{
					shape: ir.ListShape{
						Kind:    "list",
						Element: anyID,
					},
					defaultLiteral: attachedDefault,
				}, nil
			}
		case v.Kind() != cue.StructKind && v.IncompleteKind()&cue.StructKind != 0:
			l.warnUnsupportedConstraint(v)
			if v.IncompleteKind() == cue.StructKind {
				return loweredValue{
					shape: ir.StructShape{
						Kind:     "struct",
						Openness: ir.OpennessOpen,
						Fields:   []ir.StructField{},
					},
					defaultLiteral: attachedDefault,
				}, nil
			}
		}
	}

	if !hasDefault {
		if lit, ok := extractConcreteLiteral(v); ok {
			return loweredValue{shape: ir.LiteralShape{Kind: "literal", Literal: lit}}, nil
		}
	}

	lowered, err := l.lowerByKind(pathID, v)
	if err == nil && lowered.defaultLiteral == nil {
		lowered.defaultLiteral = attachedDefault
	}
	return lowered, err
}

func (l *lowerer) lowerByKind(pathID string, v cue.Value) (loweredValue, error) {
	//nolint:exhaustive // cue.Kind is an adt bitmask whose internal composite kinds are unexported.
	switch v.IncompleteKind() {
	case cue.BottomKind:
		return loweredValue{}, cueErr("kyu.go.eval_error", v.Err())
	case cue.TopKind:
		return loweredValue{shape: ir.AnyShape{Kind: "any"}}, nil
	case cue.NullKind:
		return loweredValue{shape: ir.PrimitiveShape{Kind: "primitive", Scalar: ir.ScalarNull}}, nil
	case cue.BoolKind:
		return loweredValue{shape: ir.PrimitiveShape{Kind: "primitive", Scalar: ir.ScalarBool}}, nil
	case cue.IntKind:
		return loweredValue{shape: ir.PrimitiveShape{Kind: "primitive", Scalar: ir.ScalarInt}}, nil
	case cue.FloatKind:
		return loweredValue{shape: ir.PrimitiveShape{Kind: "primitive", Scalar: ir.ScalarFloat}}, nil
	case cue.NumberKind:
		return loweredValue{shape: ir.PrimitiveShape{Kind: "primitive", Scalar: ir.ScalarNumber}}, nil
	case cue.StringKind:
		return loweredValue{shape: ir.PrimitiveShape{Kind: "primitive", Scalar: ir.ScalarString}}, nil
	case cue.BytesKind:
		return loweredValue{shape: ir.PrimitiveShape{Kind: "primitive", Scalar: ir.ScalarBytes}}, nil
	case cue.StructKind:
		return l.lowerStruct(pathID, v)
	case cue.ListKind:
		return l.lowerList(pathID, v)
	default:
		return loweredValue{shape: ir.AnyShape{Kind: "any"}}, nil
	}
}

func (l *lowerer) warnUnsupportedConstraint(term cue.Value) {
	l.schema.Diagnostics = append(l.schema.Diagnostics, ir.DiagnosticEntry{
		Code:     "kyu.go.unsupported_constraint",
		Severity: ir.SeverityWarning,
		Message:  fmt.Sprintf("constraint %v is not represented in IR", term),
		Span:     spanFromPos(term.Pos()),
	})
}

func (l *lowerer) warnUnresolvedComprehension(v cue.Value, err error) {
	l.schema.Diagnostics = append(l.schema.Diagnostics, ir.DiagnosticEntry{
		Code:     "kyu.go.unsupported_constraint",
		Severity: ir.SeverityWarning,
		Message:  fmt.Sprintf("unresolved struct comprehension is not represented in IR: %v", err),
		Span:     spanFromPos(v.Pos()),
	})
}

func (l *lowerer) tryLowerConjunction(pathID string, whole cue.Value, args []cue.Value) (loweredValue, bool, error) {
	if whole.IncompleteKind() == cue.StructKind {
		lowered, err := l.lowerStruct(pathID, whole)
		return lowered, true, err
	}
	if whole.IncompleteKind() == cue.ListKind {
		if whole.Validate(cue.Concrete(true)) != nil || whole.LookupPath(cue.MakePath(cue.AnyIndex)).Exists() {
			terms, err := l.flattenListTerms(args, 0, make(map[string]struct{}))
			if err != nil {
				return loweredValue{}, true, err
			}
			for _, term := range terms {
				termOp, termArgs := term.Expr()
				if term.Kind() == cue.ListKind {
					continue
				}
				if tryLowerStdlibListTerm(term, termOp, termArgs) != nil ||
					(termOp == cue.CallOp && term.IncompleteKind()&cue.ListKind != 0) {
					l.warnUnsupportedConstraint(term)
				}
			}
		}
		return loweredValue{}, false, nil
	}

	terms, err := l.flattenConjunctionTerms(args, 0, make(map[string]struct{}))
	if err != nil {
		return loweredValue{}, true, err
	}
	var (
		hasScalar   bool
		scalar      ir.Scalar
		bounds      *ir.NumericBounds
		strRules    *ir.StringRules
		unsupported []cue.Value
	)
	for _, term := range terms {
		termOp, termArgs := term.Expr()
		if termOp == cue.NoOp && term.IncompleteKind() == cue.TopKind && term.Err() == nil {
			continue
		}
		if prim, ok := tryLowerUnaryPrimitive(termOp, termArgs); ok {
			scalar = mergeScalar(scalar, hasScalar, prim.Scalar)
			hasScalar = true
			bounds = mergeNumericBounds(bounds, prim.NumericBounds)
			strRules = mergeStringRules(strRules, prim.StringRules)
			continue
		}
		if rule := tryLowerStdlibStringTerm(termOp, termArgs); rule != nil {
			scalar = mergeScalar(scalar, hasScalar, ir.ScalarString)
			hasScalar = true
			strRules = mergeStringRules(strRules, rule)
			continue
		}
		if s, ok := scalarFromKind(term.IncompleteKind()); ok {
			scalar = mergeScalar(scalar, hasScalar, s)
			hasScalar = true
		}
		if termOp != cue.NoOp {
			unsupported = append(unsupported, term)
		}
	}

	wholeKind := whole.IncompleteKind()
	_, isWholeScalar := scalarFromKind(wholeKind)
	for _, term := range unsupported {
		if hasScalar || !isWholeScalar || !isPlainKindDisjunction(term, wholeKind, 0) {
			l.warnUnsupportedConstraint(term)
		}
	}

	if hasScalar && (bounds != nil || strRules != nil) {
		return loweredValue{
			shape: ir.PrimitiveShape{
				Kind:          "primitive",
				Scalar:        scalar,
				NumericBounds: bounds,
				StringRules:   strRules,
			},
		}, true, nil
	}
	return loweredValue{}, false, nil
}

func (l *lowerer) flattenConjunctionTerms(args []cue.Value, depth int, visited map[string]struct{}) ([]cue.Value, error) {
	var out []cue.Value
	for _, arg := range args {
		if err := checkDeadline(l.ctx); err != nil {
			return nil, err
		}
		if depth >= maxLowerDepth {
			out = append(out, arg)
			continue
		}
		op, sub := arg.Expr()
		if op == cue.AndOp && len(sub) > 1 {
			nested, err := l.flattenConjunctionTerms(sub, depth+1, visited)
			if err != nil {
				return nil, err
			}
			out = append(out, nested...)
			continue
		}
		if expanded, ok, err := l.expandConjunctionRef(arg, depth, visited); ok || err != nil {
			if err != nil {
				return nil, err
			}
			out = append(out, expanded...)
			continue
		}
		out = append(out, arg)
	}
	return out, nil
}

func (l *lowerer) expandConjunctionRef(arg cue.Value, depth int, visited map[string]struct{}) ([]cue.Value, bool, error) {
	refRoot, refPath := arg.ReferencePath()
	if !refRoot.Exists() || len(refPath.Selectors()) == 0 {
		return nil, false, nil
	}
	key := refVisitKey(refRoot, refPath)
	if _, seen := visited[key]; seen {
		return nil, true, nil
	}
	visited[key] = struct{}{}

	target := cue.Dereference(arg)
	if !target.Exists() {
		target = refRoot.LookupPath(refPath)
	}
	if !target.Exists() {
		return nil, false, nil
	}
	targetOp, targetSub := target.Expr()
	if targetOp == cue.AndOp && len(targetSub) > 1 {
		nested, err := l.flattenConjunctionTerms(targetSub, depth+1, visited)
		return nested, true, err
	}
	if tRoot, tPath := target.ReferencePath(); tRoot.Exists() && len(tPath.Selectors()) > 0 {
		nested, err := l.flattenConjunctionTerms([]cue.Value{target}, depth+1, visited)
		return nested, true, err
	}
	if targetOp == cue.CallOp {
		return []cue.Value{target}, true, nil
	}
	if _, ok := tryLowerUnaryOp(targetOp, targetSub); ok {
		return []cue.Value{target}, true, nil
	}
	return nil, false, nil
}

func (l *lowerer) tryLowerListConjunction(pathID string, args []cue.Value) (loweredValue, bool, error) {
	terms, err := l.flattenListTerms(args, 0, make(map[string]struct{}))
	if err != nil {
		return loweredValue{}, true, err
	}
	var (
		hasList     bool
		listTerm    cue.Value
		listRules   *ir.ListRules
		unsupported []cue.Value
	)
	for _, term := range terms {
		termOp, termArgs := term.Expr()
		if termOp == cue.NoOp && term.IncompleteKind() == cue.TopKind && term.Err() == nil {
			continue
		}
		if rule := tryLowerStdlibListTerm(term, termOp, termArgs); rule != nil {
			listRules = mergeListRules(listRules, rule)
			continue
		}
		if termOp == cue.CallOp && term.Kind() != cue.ListKind && term.IncompleteKind()&cue.ListKind != 0 {
			if err := term.Err(); err != nil {
				return loweredValue{}, true, cueErr("kyu.go.eval_error", err)
			}
			unsupported = append(unsupported, term)
			continue
		}
		if term.IncompleteKind() == cue.ListKind && term.Err() == nil {
			if hasList {
				unified := listTerm.Unify(term)
				if err := unified.Err(); err != nil {
					return loweredValue{}, true, cueErr("kyu.go.eval_error", err)
				}
				listTerm = unified
			} else {
				listTerm = term
				hasList = true
			}
			continue
		}
		return loweredValue{}, false, nil
	}
	if listRules == nil && len(unsupported) == 0 {
		return loweredValue{}, false, nil
	}
	if !hasList && listRules == nil && !anyExactListKind(unsupported) {
		return loweredValue{}, false, nil
	}
	var lowered loweredValue
	if hasList {
		lowered, err = l.lowerList(pathID, listTerm)
		if err != nil {
			return loweredValue{}, true, err
		}
	} else {
		anyID := l.registerOrRef(pathID+".$elem", "Item", ir.AnyShape{Kind: "any"})
		lowered = loweredValue{shape: ir.ListShape{Kind: "list", Element: anyID}}
	}
	ls, ok := lowered.shape.(ir.ListShape)
	if !ok {
		return loweredValue{}, false, nil
	}
	ls.Rules = mergeListRules(ls.Rules, listRules)
	if ls.Rules != nil && ls.Rules.MinLen != nil && ls.Rules.MaxLen != nil && *ls.Rules.MinLen > *ls.Rules.MaxLen {
		return loweredValue{}, true, cueErr("kyu.go.eval_error", fmt.Errorf(
			"conflicting list bounds: list.MinItems(%d) & list.MaxItems(%d)",
			*ls.Rules.MinLen, *ls.Rules.MaxLen,
		))
	}
	for _, term := range unsupported {
		l.warnUnsupportedConstraint(term)
	}
	return loweredValue{shape: ls}, true, nil
}

func anyExactListKind(values []cue.Value) bool {
	for _, v := range values {
		if v.IncompleteKind() == cue.ListKind {
			return true
		}
	}
	return false
}

func (l *lowerer) flattenListTerms(args []cue.Value, depth int, visited map[string]struct{}) ([]cue.Value, error) {
	var out []cue.Value
	for _, arg := range args {
		if err := checkDeadline(l.ctx); err != nil {
			return nil, err
		}
		if depth >= maxLowerDepth {
			out = append(out, arg)
			continue
		}
		if arg.IncompleteKind() != cue.BottomKind && arg.IncompleteKind()&cue.ListKind == 0 {
			out = append(out, arg)
			continue
		}
		op, sub := arg.Expr()
		if op == cue.AndOp && len(sub) > 1 {
			nested, err := l.flattenListTerms(sub, depth+1, visited)
			if err != nil {
				return nil, err
			}
			out = append(out, nested...)
			continue
		}
		if refRoot, refPath := arg.ReferencePath(); refRoot.Exists() && len(refPath.Selectors()) > 0 {
			key := refVisitKey(refRoot, refPath)
			if _, seen := visited[key]; seen {
				continue
			}
			visited[key] = struct{}{}

			target := cue.Dereference(arg)
			if !target.Exists() {
				target = refRoot.LookupPath(refPath)
			}
			if target.Exists() {
				targetOp, targetSub := target.Expr()
				if targetOp == cue.AndOp && len(targetSub) > 1 {
					nested, err := l.flattenListTerms(targetSub, depth+1, visited)
					if err != nil {
						return nil, err
					}
					out = append(out, nested...)
					continue
				}
				if tRoot, tPath := target.ReferencePath(); tRoot.Exists() && len(tPath.Selectors()) > 0 {
					nested, err := l.flattenListTerms([]cue.Value{target}, depth+1, visited)
					if err != nil {
						return nil, err
					}
					out = append(out, nested...)
					continue
				}
				if tryLowerStdlibListTerm(target, targetOp, targetSub) != nil ||
					(targetOp == cue.CallOp && target.Kind() != cue.ListKind && target.IncompleteKind()&cue.ListKind != 0) {
					out = append(out, target)
					continue
				}
			}
		}
		out = append(out, arg)
	}
	return out, nil
}

func refVisitKey(root cue.Value, path cue.Path) string {
	if inst := root.BuildInstance(); inst != nil {
		return fmt.Sprintf("inst:%p:%s", inst, path.String())
	}
	return fmt.Sprintf("src:%p:%s", root.Source(), path.String())
}

func tryLowerStdlibListTerm(term cue.Value, op cue.Op, args []cue.Value) *ir.ListRules {
	if op == cue.CallOp && len(args) >= 1 {
		fnPath := strings.TrimSuffix(strings.TrimSpace(fmt.Sprint(args[0])), "()")
		switch {
		case strings.HasSuffix(fnPath, "UniqueItems"):
			return &ir.ListRules{Unique: true}
		case strings.HasSuffix(fnPath, "MinItems") && len(args) >= 2:
			if n, err := args[1].Uint64(); err == nil {
				return &ir.ListRules{MinLen: new(n)}
			}
			return nil
		case strings.HasSuffix(fnPath, "MaxItems") && len(args) >= 2:
			if n, err := args[1].Uint64(); err == nil {
				return &ir.ListRules{MaxLen: new(n)}
			}
			return nil
		default:
			return nil
		}
	}
	if strings.HasSuffix(strings.TrimSpace(fmt.Sprint(term)), "UniqueItems()") {
		return &ir.ListRules{Unique: true}
	}
	return nil
}

func isPlainKindDisjunction(v cue.Value, wholeKind cue.Kind, depth int) bool {
	if depth >= maxLowerDepth {
		return false
	}
	d := derefOnce(v)
	op, args := d.Expr()
	if op != cue.OrOp || len(args) < 2 {
		return false
	}
	for _, arg := range args {
		if !isPlainKindBranch(arg, wholeKind, depth+1) {
			return false
		}
	}
	return true
}

func isPlainKindBranch(v cue.Value, wholeKind cue.Kind, depth int) bool {
	if depth >= maxLowerDepth {
		return false
	}
	d := derefOnce(v)
	op, args := d.Expr()
	if op == cue.OrOp && len(args) >= 2 {
		for _, arg := range args {
			if !isPlainKindBranch(arg, wholeKind, depth+1) {
				return false
			}
		}
		return true
	}
	if d.IncompleteKind()&wholeKind == cue.BottomKind {
		return true
	}
	if op != cue.NoOp || d.IsConcrete() {
		return false
	}
	_, isScalar := scalarFromKind(d.IncompleteKind())
	return isScalar
}

func derefOnce(v cue.Value) cue.Value {
	visited := make(map[string]struct{})
	for range maxLowerDepth {
		refRoot, refPath := v.ReferencePath()
		if !refRoot.Exists() || len(refPath.Selectors()) == 0 {
			return v
		}
		key := refVisitKey(refRoot, refPath)
		if _, seen := visited[key]; seen {
			return v
		}
		visited[key] = struct{}{}
		target := cue.Dereference(v)
		if !target.Exists() {
			target = refRoot.LookupPath(refPath)
		}
		if !target.Exists() {
			return v
		}
		v = target
	}
	return v
}

func tryLowerUnaryPrimitive(op cue.Op, args []cue.Value) (ir.PrimitiveShape, bool) {
	shape, ok := tryLowerUnaryOp(op, args)
	if !ok {
		return ir.PrimitiveShape{}, false
	}
	prim, ok := shape.(ir.PrimitiveShape)
	return prim, ok
}

func tryLowerStdlibStringTerm(op cue.Op, args []cue.Value) *ir.StringRules {
	if op != cue.CallOp || len(args) < 2 {
		return nil
	}
	return tryLowerStdlibStringCall(args)
}

func tryLowerStdlibStringCall(args []cue.Value) *ir.StringRules {
	fnPath := fmt.Sprint(args[0])
	n, err := args[1].Uint64()
	if err != nil {
		return nil
	}
	switch {
	case strings.HasSuffix(fnPath, "MinRunes"):
		return &ir.StringRules{MinChars: new(n)}
	case strings.HasSuffix(fnPath, "MaxRunes"):
		return &ir.StringRules{MaxChars: new(n)}
	default:
		return nil
	}
}

func tryLowerUnaryOp(op cue.Op, args []cue.Value) (ir.Shape, bool) {
	if len(args) != 1 {
		return nil, false
	}
	arg := args[0]
	switch op {
	case cue.GreaterThanOp, cue.GreaterThanEqualOp, cue.LessThanOp, cue.LessThanEqualOp:
		edge := ir.EdgeExclusive
		if op == cue.GreaterThanEqualOp || op == cue.LessThanEqualOp {
			edge = ir.EdgeInclusive
		}
		isMin := op == cue.GreaterThanOp || op == cue.GreaterThanEqualOp
		return boundShapeFromValue(arg, edge, isMin)
	case cue.RegexMatchOp, cue.NotRegexMatchOp:
		pattern, err := arg.String()
		if err != nil {
			return nil, false
		}
		rules := &ir.StringRules{}
		if op == cue.RegexMatchOp {
			rules.Patterns = []string{pattern}
		} else {
			rules.NegatedPatterns = []string{pattern}
		}
		return ir.PrimitiveShape{
			Kind:        "primitive",
			Scalar:      ir.ScalarString,
			StringRules: rules,
		}, true
	case cue.NotEqualOp:
		if str, err := arg.String(); err == nil && str == "" {
			return ir.PrimitiveShape{
				Kind:        "primitive",
				Scalar:      ir.ScalarString,
				StringRules: &ir.StringRules{NonEmpty: true},
			}, true
		}
		return nil, false
	case cue.NoOp, cue.AndOp, cue.OrOp, cue.SelectorOp, cue.IndexOp, cue.SliceOp, cue.CallOp,
		cue.BooleanAndOp, cue.BooleanOrOp, cue.EqualOp, cue.NotOp, cue.AddOp, cue.SubtractOp,
		cue.MultiplyOp, cue.FloatQuotientOp, cue.InterpolationOp, cue.SpreadOp:
		return nil, false
	default:
		return nil, false
	}
}

func boundShapeFromValue(arg cue.Value, edge ir.BoundEdge, isMin bool) (ir.Shape, bool) {
	//nolint:exhaustive // cue.Kind is an adt bitmask; only concrete numeric kinds carry bounds.
	switch arg.Kind() {
	case cue.IntKind:
		var bi big.Int
		if err := arg.Decode(&bi); err != nil {
			return nil, false
		}
		b := &ir.IntBound{Limit: bi.String(), Edge: edge}
		nb := &ir.NumericBounds{}
		if isMin {
			nb.IntMin = b
		} else {
			nb.IntMax = b
		}
		return ir.PrimitiveShape{
			Kind:          "primitive",
			Scalar:        ir.ScalarNumber,
			NumericBounds: nb,
		}, true
	case cue.FloatKind:
		f, err := arg.Float64()
		if err != nil {
			return nil, false
		}
		b := &ir.FloatBound{Limit: strconv.FormatFloat(f, 'f', -1, 64), Edge: edge}
		nb := &ir.NumericBounds{}
		if isMin {
			nb.FloatMin = b
		} else {
			nb.FloatMax = b
		}
		return ir.PrimitiveShape{
			Kind:          "primitive",
			Scalar:        ir.ScalarNumber,
			NumericBounds: nb,
		}, true
	case cue.BottomKind, cue.NullKind, cue.BoolKind, cue.StringKind, cue.BytesKind, cue.StructKind, cue.ListKind, cue.NumberKind, cue.TopKind:
		return nil, false
	default:
		return nil, false
	}
}

type armRecord struct {
	id        string
	isDefault bool
	raw       cue.Value
	lowered   loweredValue
}

func (l *lowerer) lowerDisjunction(pathID string, whole cue.Value, rawArgs []cue.Value, mode collapseMode) (loweredValue, error) {
	flat := flattenOp(cue.OrOp, rawArgs)
	defVal, hasDefault := whole.Default()
	var defLit ir.Literal
	if hasDefault {
		if lit, ok := extractConcreteLiteral(defVal); ok {
			defLit = lit
		}
	}

	arms := make([]armRecord, 0, len(flat))
	for idx, arm := range flat {
		armID := fmt.Sprintf("%s.%d", pathID, idx)
		lowered, err := l.lowerValue(armID, arm, collapseStandalone)
		if err != nil {
			return loweredValue{}, err
		}
		isDef := hasDefault && arm.Equals(defVal)
		arms = append(arms, armRecord{id: armID, isDefault: isDef, raw: arm, lowered: lowered})
	}

	if mode == collapseStructField {
		switch len(arms) {
		case 2:
			a, b := arms[0], arms[1]
			if collapsed, ok := tryCollapseGoPair(a.isDefault, a.raw, a.lowered, b.raw, b.lowered, defLit); ok {
				return collapsed, nil
			}
			if collapsed, ok := tryCollapseGoPair(b.isDefault, b.raw, b.lowered, a.raw, a.lowered, defLit); ok {
				return collapsed, nil
			}
		case 3:
			if collapsed, ok := tryCollapseGoNullableDefaultTriple(arms, defLit); ok {
				return collapsed, nil
			}
		}
	}

	branches := make([]ir.DisjunctionBranch, 0, len(arms))
	for _, arm := range arms {
		var lit ir.Literal
		if ls, ok := arm.lowered.shape.(ir.LiteralShape); ok {
			lit = ls.Literal
		}
		branchID := l.registerOrRef(arm.id, arm.id, arm.lowered.shape)
		branches = append(branches, ir.DisjunctionBranch{
			SchemaID:  branchID,
			IsDefault: arm.isDefault,
			Literal:   lit,
		})
	}

	form, tagField := classifyDisjunction(branches, l.schema.Definitions)
	return loweredValue{
		shape: ir.DisjunctionShape{
			Kind:     "disjunction",
			Form:     form,
			TagField: tagField,
			Branches: branches,
		},
	}, nil
}

func (l *lowerer) lowerStruct(pathID string, v cue.Value) (loweredValue, error) {
	openness := ir.OpennessOpen
	if v.IsClosed() || l.forceClosed {
		openness = ir.OpennessClosed
	}

	iter, err := v.Fields(cue.Definitions(false), cue.Optional(true), cue.Patterns(true))
	if err != nil {
		return loweredValue{}, cueErr("kyu.go.eval_error", err)
	}

	fields := []ir.StructField{}
	var patterns []ir.PatternConstraint
	for iter.Next() {
		sel := iter.Selector()
		ct := sel.ConstraintType()
		fv := iter.Value()
		if ct == cue.PatternConstraint {
			if fv.IncompleteKind() == cue.BottomKind && fv.Validate(cue.Concrete(false)) != nil {
				l.warnUnsupportedConstraint(sel.Pattern())
				continue
			}
			entryID := patternChildID(pathID, len(patterns))
			lowered, err := l.lowerValue(entryID, fv, collapseStandalone)
			if err != nil {
				return loweredValue{}, err
			}
			keyPattern, exact := extractKeyPattern(sel.Pattern())
			if !exact {
				l.warnUnsupportedConstraint(sel.Pattern())
			}
			entrySchema := l.registerOrRef(entryID, "Entry", lowered.shape)
			patterns = append(patterns, ir.PatternConstraint{
				KeyPattern:  keyPattern,
				EntrySchema: entrySchema,
			})
			continue
		}
		name := sel.Unquoted()
		childID := pathID + "." + name
		lowered, err := l.lowerValue(childID, fv, collapseStructField)
		if err != nil {
			return loweredValue{}, err
		}
		schemaID := l.registerOrRef(childID, name, lowered.shape)
		fields = append(fields, ir.StructField{
			Name:           name,
			SchemaID:       schemaID,
			Optional:       ct == cue.OptionalConstraint,
			Required:       ct == cue.RequiredConstraint,
			Nullable:       lowered.nullable,
			DefaultLiteral: lowered.defaultLiteral,
			Docs:           docsFromGroups(fv.Doc()),
			Span:           spanFromPos(fv.Pos()),
			Attributes:     extractAttrs(fv, cue.FieldAttr),
		})
	}

	if len(patterns) == 0 {
		anyStr := v.LookupPath(cue.MakePath(cue.AnyString))
		if anyStr.Exists() {
			entryID := pathID + ".$entry"
			lowered, err := l.lowerValue(entryID, anyStr, collapseStandalone)
			if err != nil {
				return loweredValue{}, err
			}
			entrySchema := l.registerOrRef(entryID, "Entry", lowered.shape)
			patterns = append(patterns, ir.PatternConstraint{
				EntrySchema: entrySchema,
			})
		}
	}

	if len(fields) == 0 && len(patterns) == 1 {
		return loweredValue{
			shape: ir.MapShape{
				Kind:        "map",
				KeyPattern:  patterns[0].KeyPattern,
				EntrySchema: patterns[0].EntrySchema,
			},
		}, nil
	}

	if openness == ir.OpennessClosed && len(patterns) > 0 {
		openness = ir.OpennessClosedWithPattern
	}

	return loweredValue{
		shape: ir.StructShape{
			Kind:     "struct",
			Openness: openness,
			Fields:   fields,
			Patterns: patterns,
		},
	}, nil
}

func (l *lowerer) lowerList(pathID string, v cue.Value) (loweredValue, error) {
	iter, err := v.List()
	if err != nil {
		return loweredValue{}, cueErr("kyu.go.eval_error", err)
	}
	var elemIDs []string
	idx := 0
	for iter.Next() {
		elemID := fmt.Sprintf("%s.%d", pathID, idx)
		lowered, err := l.lowerValue(elemID, iter.Value(), collapseStandalone)
		if err != nil {
			return loweredValue{}, err
		}
		registered := l.registerOrRef(elemID, fmt.Sprintf("Elem%d", idx), lowered.shape)
		elemIDs = append(elemIDs, registered)
		idx++
	}

	anyElem := v.LookupPath(cue.MakePath(cue.AnyIndex))
	if len(elemIDs) == 0 && anyElem.Exists() {
		elemID := pathID + ".$elem"
		lowered, err := l.lowerValue(elemID, anyElem, collapseStandalone)
		if err != nil {
			return loweredValue{}, err
		}
		element := l.registerOrRef(elemID, "Item", lowered.shape)
		return loweredValue{
			shape: ir.ListShape{
				Kind:    "list",
				Element: element,
			},
		}, nil
	}

	var tail string
	if anyElem.Exists() {
		tailID := pathID + ".$tail"
		lowered, err := l.lowerValue(tailID, anyElem, collapseStandalone)
		if err != nil {
			return loweredValue{}, err
		}
		tail = l.registerOrRef(tailID, "Tail", lowered.shape)
	}
	if elemIDs == nil {
		elemIDs = []string{}
	}
	return loweredValue{
		shape: ir.TupleShape{
			Kind:     "tuple",
			Elements: elemIDs,
			Tail:     tail,
		},
	}, nil
}

func (l *lowerer) registerOrRef(childID, name string, shape ir.Shape) string {
	if ref, ok := shape.(ir.RefShape); ok {
		return ref.Target
	}
	l.schema.Definitions[childID] = ir.Definition{
		ID:       childID,
		CuePath:  childID,
		RustStem: toRustStem(name),
		Shape:    shape,
	}
	return childID
}

func flattenOp(target cue.Op, args []cue.Value) []cue.Value {
	var out []cue.Value
	for _, arg := range args {
		op, sub := arg.Expr()
		if op == target && len(sub) > 1 {
			out = append(out, flattenOp(target, sub)...)
		} else {
			out = append(out, arg)
		}
	}
	return out
}

func extractConcreteLiteral(v cue.Value) (ir.Literal, bool) {
	if !v.IsConcrete() {
		return nil, false
	}
	//nolint:exhaustive // cue.Kind is an adt bitmask; only concrete scalar kinds produce literals.
	switch v.Kind() {
	case cue.NullKind:
		return ir.NullLiteral{Kind: "null"}, true
	case cue.BoolKind:
		b, err := v.Bool()
		if err != nil {
			return nil, false
		}
		return ir.BoolLiteral{Kind: "bool", Flag: b}, true
	case cue.IntKind:
		var bi big.Int
		if err := v.Decode(&bi); err != nil {
			return nil, false
		}
		if bi.Cmp(maxI128) > 0 {
			return ir.UintLiteral{Kind: "uint", Number: bi.String()}, true
		}
		return ir.IntLiteral{Kind: "int", Number: bi.String()}, true
	case cue.FloatKind:
		f, err := v.Float64()
		if err != nil {
			return nil, false
		}
		return ir.FloatLiteral{Kind: "float", Decimal: strconv.FormatFloat(f, 'f', -1, 64)}, true
	case cue.StringKind:
		s, err := v.String()
		if err != nil {
			return nil, false
		}
		return ir.StringLiteral{Kind: "string", Text: s}, true
	case cue.BytesKind:
		bs, err := v.Bytes()
		if err != nil {
			return nil, false
		}
		octets := make([]uint16, len(bs))
		for i, b := range bs {
			octets[i] = uint16(b)
		}
		return ir.BytesLiteral{Kind: "bytes", Bytes: octets}, true
	case cue.BottomKind, cue.StructKind, cue.ListKind, cue.NumberKind, cue.TopKind:
		return nil, false
	default:
		return nil, false
	}
}

func tryCollapseGoPair(
	firstDefault bool,
	firstRaw cue.Value,
	first loweredValue,
	secondRaw cue.Value,
	second loweredValue,
	defLit ir.Literal,
) (loweredValue, bool) {
	if firstDefault && isLiteralShape(first.shape) && !isLiteralShape(second.shape) {
		if isNullShape(first.shape) && !isNullShape(second.shape) {
			return loweredValue{
				shape:          second.shape,
				defaultLiteral: defLit,
				nullable:       true,
			}, true
		}
		if secondRaw.Unify(firstRaw).Err() == nil {
			return loweredValue{
				shape:          second.shape,
				defaultLiteral: defLit,
				nullable:       second.nullable,
			}, true
		}
		return loweredValue{}, false
	}
	if isNullShape(first.shape) && !isNullShape(second.shape) {
		lit := second.defaultLiteral
		if lit == nil && defLit != nil {
			lit = defLit
		}
		return loweredValue{
			shape:          second.shape,
			defaultLiteral: lit,
			nullable:       true,
		}, true
	}
	return loweredValue{}, false
}

func tryCollapseGoNullableDefaultTriple(arms []armRecord, defLit ir.Literal) (loweredValue, bool) {
	if defLit == nil || len(arms) != 3 {
		return loweredValue{}, false
	}
	hasNull := false
	var litArm *armRecord
	var targetArm *armRecord
	for idx := range arms {
		arm := &arms[idx]
		switch {
		case !arm.isDefault && isNullShape(arm.lowered.shape) && !hasNull:
			hasNull = true
		case arm.isDefault && isLiteralShape(arm.lowered.shape) && !isNullShape(arm.lowered.shape) && litArm == nil:
			litArm = arm
		case !arm.isDefault && !isNullShape(arm.lowered.shape) && !isLiteralShape(arm.lowered.shape) && targetArm == nil:
			targetArm = arm
		default:
			return loweredValue{}, false
		}
	}
	if !hasNull || litArm == nil || targetArm == nil {
		return loweredValue{}, false
	}
	if targetArm.raw.Unify(litArm.raw).Err() != nil {
		return loweredValue{}, false
	}
	return loweredValue{
		shape:          targetArm.lowered.shape,
		defaultLiteral: defLit,
		nullable:       true,
	}, true
}

func isLiteralShape(s ir.Shape) bool {
	_, ok := s.(ir.LiteralShape)
	return ok
}

func isNullShape(s ir.Shape) bool {
	switch typed := s.(type) {
	case ir.LiteralShape:
		_, ok := typed.Literal.(ir.NullLiteral)
		return ok
	case ir.PrimitiveShape:
		return typed.Scalar == ir.ScalarNull
	case ir.StructShape, ir.ListShape, ir.TupleShape, ir.MapShape, ir.DisjunctionShape, ir.AliasShape, ir.RefShape, ir.AnyShape, ir.ConstrainedShape:
		return false
	default:
		return false
	}
}

func scalarFromKind(k cue.Kind) (ir.Scalar, bool) {
	//nolint:exhaustive // cue.Kind is an adt bitmask; only scalar kinds map to ir.Scalar.
	switch k {
	case cue.NullKind:
		return ir.ScalarNull, true
	case cue.BoolKind:
		return ir.ScalarBool, true
	case cue.IntKind:
		return ir.ScalarInt, true
	case cue.FloatKind:
		return ir.ScalarFloat, true
	case cue.NumberKind:
		return ir.ScalarNumber, true
	case cue.StringKind:
		return ir.ScalarString, true
	case cue.BytesKind:
		return ir.ScalarBytes, true
	case cue.BottomKind, cue.StructKind, cue.ListKind, cue.TopKind:
		return "", false
	default:
		return "", false
	}
}

func mergeScalar(cur ir.Scalar, has bool, next ir.Scalar) ir.Scalar {
	if !has || cur == ir.ScalarNumber {
		return next
	}
	if next == ir.ScalarNumber {
		return cur
	}
	return cur
}
