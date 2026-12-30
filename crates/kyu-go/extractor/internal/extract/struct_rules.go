package extract

import (
	"errors"
	"fmt"
	"strings"

	"cuelang.org/go/cue"

	"github.com/victor-software-house/kyu/crates/kyu-go/extractor/internal/ir"
)

type structFieldBounds struct {
	minFields *uint64
	maxFields *uint64
}

func (b *structFieldBounds) merge(other *structFieldBounds) {
	if other == nil {
		return
	}
	if other.minFields != nil && (b.minFields == nil || *other.minFields > *b.minFields) {
		b.minFields = other.minFields
	}
	if other.maxFields != nil && (b.maxFields == nil || *other.maxFields < *b.maxFields) {
		b.maxFields = other.maxFields
	}
}

func (b *structFieldBounds) toRules() []ir.ConstraintRule {
	var rules []ir.ConstraintRule
	if b.minFields != nil {
		rules = append(rules, ir.MinFieldsRule{Kind: "min-fields", Count: *b.minFields})
	}
	if b.maxFields != nil {
		rules = append(rules, ir.MaxFieldsRule{Kind: "max-fields", Count: *b.maxFields})
	}
	return rules
}

func (l *lowerer) tryLowerStructConjunction(pathID string, whole cue.Value, args []cue.Value) (loweredValue, bool, error) {
	terms, err := l.flattenStructTerms(args, 0, make(map[string]struct{}))
	if err != nil {
		return loweredValue{}, true, err
	}
	var (
		structTerms []cue.Value
		bounds      structFieldBounds
		unsupported []cue.Value
	)
	for _, term := range terms {
		termOp, termArgs := term.Expr()
		if termOp == cue.NoOp && term.IncompleteKind() == cue.TopKind && term.Err() == nil {
			continue
		}
		if rule := tryLowerStdlibStructTerm(termOp, termArgs); rule != nil {
			bounds.merge(rule)
			continue
		}
		if termOp == cue.CallOp && term.Kind() != cue.StructKind && term.IncompleteKind()&cue.StructKind != 0 {
			if err := term.Err(); err != nil {
				return loweredValue{}, true, cueErr("kyu.go.eval_error", err)
			}
			unsupported = append(unsupported, term)
			continue
		}
		if (term.IncompleteKind() == cue.StructKind && term.Err() == nil) ||
			(term.Validate(cue.Concrete(false)) == nil && canLowerAsStruct(term)) {
			structTerms = append(structTerms, term)
			continue
		}
		return loweredValue{}, false, nil
	}
	rules := bounds.toRules()
	if len(rules) == 0 && len(unsupported) == 0 {
		return loweredValue{}, false, nil
	}
	if len(structTerms) == 0 && len(rules) == 0 && !anyExactStructKind(unsupported) {
		return loweredValue{}, false, nil
	}
	if bounds.minFields != nil && bounds.maxFields != nil && *bounds.minFields > *bounds.maxFields {
		return loweredValue{}, true, cueErr("kyu.go.eval_error", fmt.Errorf(
			"conflicting struct bounds: struct.MinFields(%d) & struct.MaxFields(%d)",
			*bounds.minFields, *bounds.maxFields,
		))
	}
	if whole.IsClosed() && !l.forceClosed {
		l.forceClosed = true
		defer func() { l.forceClosed = false }()
	}
	innerShape, err := l.lowerConjunctionStructs(pathID, whole, structTerms, bounds)
	if err != nil {
		return loweredValue{}, true, err
	}
	for _, term := range unsupported {
		l.warnUnsupportedConstraint(term)
	}
	if len(rules) == 0 {
		return loweredValue{shape: innerShape}, true, nil
	}
	innerID := l.registerOrRef(pathID+".$inner", "Inner", innerShape)
	return loweredValue{
		shape: ir.ConstrainedShape{
			Kind:  "constrained",
			Inner: innerID,
			Rules: rules,
		},
	}, true, nil
}

func (l *lowerer) lowerConjunctionStructs(
	pathID string,
	whole cue.Value,
	structTerms []cue.Value,
	bounds structFieldBounds,
) (ir.Shape, error) {
	if len(structTerms) == 0 {
		openness := ir.OpennessOpen
		if whole.IsClosed() || l.forceClosed {
			openness = ir.OpennessClosed
		}
		return ir.StructShape{
			Kind:     "struct",
			Openness: openness,
			Fields:   []ir.StructField{},
		}, nil
	}

	var plainTerms, disjTerms []cue.Value
	for _, term := range structTerms {
		if disj, ok := unwrapStructDisjunction(term); ok {
			disjTerms = append(disjTerms, disj)
		} else {
			plainTerms = append(plainTerms, term)
		}
	}

	var base cue.Value
	hasBase := len(plainTerms) > 0
	if hasBase {
		base = plainTerms[0]
		for _, term := range plainTerms[1:] {
			unified := base.Unify(term)
			if err := unified.Err(); err != nil && unified.Validate(cue.Concrete(false)) != nil {
				return nil, cueErr("kyu.go.eval_error", err)
			}
			base = unified
		}
	}

	if len(disjTerms) == 0 {
		unresolved := base.Err() != nil && base.Validate(cue.Concrete(false)) == nil
		if err := validateStructBounds(base, whole.IsClosed() || l.forceClosed, unresolved, bounds); err != nil {
			return nil, cueErr("kyu.go.eval_error", err)
		}
		if unresolved {
			l.warnUnresolvedComprehension(base, base.Err())
		}
		lowered, err := l.lowerStruct(pathID, base)
		if err != nil {
			return nil, err
		}
		return lowered.shape, nil
	}

	return l.lowerDistributedStructDisjunction(pathID, whole, base, hasBase, disjTerms, bounds)
}

func (l *lowerer) lowerDistributedStructDisjunction(
	pathID string,
	whole cue.Value,
	base cue.Value,
	hasBase bool,
	disjTerms []cue.Value,
	bounds structFieldBounds,
) (ir.Shape, error) {
	closed := whole.IsClosed() || l.forceClosed
	var acc []cue.Value
	if hasBase {
		acc = []cue.Value{base}
	}
	for _, disj := range disjTerms {
		_, rawArms := disj.Expr()
		flat := flattenOp(cue.OrOp, rawArms)
		if len(acc) == 0 {
			acc = append(acc, flat...)
			continue
		}
		next := make([]cue.Value, 0, len(acc)*len(flat))
		for _, left := range acc {
			for _, right := range flat {
				next = append(next, left.Unify(right))
			}
		}
		acc = next
	}

	valid := make([]cue.Value, 0, len(acc))
	var firstErr error
	for _, arm := range acc {
		if armErr := arm.Err(); armErr != nil && arm.Validate(cue.Concrete(false)) != nil {
			if firstErr == nil {
				firstErr = armErr
			}
			continue
		}
		unresolved := arm.Err() != nil && arm.Validate(cue.Concrete(false)) == nil
		if boundErr := validateStructBounds(arm, closed, unresolved, bounds); boundErr != nil {
			if firstErr == nil {
				firstErr = boundErr
			}
			continue
		}
		valid = append(valid, arm)
	}
	if len(valid) == 0 {
		if firstErr == nil {
			firstErr = errors.New("no disjunction arm satisfies struct bounds")
		}
		return nil, cueErr("kyu.go.eval_error", firstErr)
	}
	if !hasBase && len(disjTerms) == 1 && len(valid) == len(acc) {
		lowered, err := l.lowerValue(pathID+".$inner", disjTerms[0], collapseStandalone)
		if err != nil {
			return nil, err
		}
		return lowered.shape, nil
	}
	if len(valid) == 1 {
		lowered, err := l.lowerValue(pathID+".$inner", valid[0], collapseStandalone)
		if err != nil {
			return nil, err
		}
		return lowered.shape, nil
	}
	lowered, err := l.lowerDisjunction(pathID+".$inner", whole, valid, collapseStandalone)
	if err != nil {
		return nil, err
	}
	return lowered.shape, nil
}

func anyExactStructKind(values []cue.Value) bool {
	for _, v := range values {
		if v.IncompleteKind() == cue.StructKind {
			return true
		}
	}
	return false
}

func (l *lowerer) flattenStructTerms(args []cue.Value, depth int, visited map[string]struct{}) ([]cue.Value, error) {
	var out []cue.Value
	for _, arg := range args {
		if err := checkDeadline(l.ctx); err != nil {
			return nil, err
		}
		if depth >= maxLowerDepth {
			out = append(out, arg)
			continue
		}
		if arg.IncompleteKind() != cue.BottomKind && arg.IncompleteKind()&cue.StructKind == 0 {
			out = append(out, arg)
			continue
		}
		op, sub := arg.Expr()
		if op == cue.AndOp && len(sub) > 1 {
			nested, err := l.flattenStructTerms(sub, depth+1, visited)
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
					nested, err := l.flattenStructTerms(targetSub, depth+1, visited)
					if err != nil {
						return nil, err
					}
					out = append(out, nested...)
					continue
				}
				if tRoot, tPath := target.ReferencePath(); tRoot.Exists() && len(tPath.Selectors()) > 0 {
					nested, err := l.flattenStructTerms([]cue.Value{target}, depth+1, visited)
					if err != nil {
						return nil, err
					}
					out = append(out, nested...)
					continue
				}
				if tryLowerStdlibStructTerm(targetOp, targetSub) != nil ||
					(targetOp == cue.CallOp && target.Kind() != cue.StructKind && target.IncompleteKind()&cue.StructKind != 0) {
					out = append(out, target)
					continue
				}
			}
		}
		out = append(out, arg)
	}
	return out, nil
}

func tryLowerStdlibStructTerm(op cue.Op, args []cue.Value) *structFieldBounds {
	if op != cue.CallOp || len(args) < 2 {
		return nil
	}
	fnPath := strings.TrimSuffix(strings.TrimSpace(fmt.Sprint(args[0])), "()")
	n, err := args[1].Uint64()
	if err != nil {
		return nil
	}
	switch {
	case strings.HasSuffix(fnPath, "MinFields"):
		return &structFieldBounds{minFields: new(n)}
	case strings.HasSuffix(fnPath, "MaxFields"):
		return &structFieldBounds{maxFields: new(n)}
	default:
		return nil
	}
}

// singleNonTopArg unwraps `X & _` when one non-top term remains.
func singleNonTopArg(args []cue.Value) (cue.Value, bool) {
	var found cue.Value
	count := 0
	for _, arg := range args {
		argOp, _ := arg.Expr()
		if argOp == cue.NoOp && arg.IncompleteKind() == cue.TopKind && arg.Err() == nil {
			continue
		}
		count++
		if count > 1 {
			return cue.Value{}, false
		}
		found = arg
	}
	return found, count == 1
}

// canLowerAsStruct reports whether `v` has fields or a key pattern.
func canLowerAsStruct(v cue.Value) bool {
	iter, err := v.Fields(cue.Definitions(false), cue.Optional(true), cue.Patterns(true))
	if err != nil {
		return false
	}
	return iter.Next() || v.LookupPath(cue.MakePath(cue.AnyString)).Exists()
}

func patternChildID(pathID string, idx int) string {
	if idx == 0 {
		return pathID + ".$entry"
	}
	return fmt.Sprintf("%s.$entry%d", pathID, idx)
}

func unwrapStructDisjunction(v cue.Value) (cue.Value, bool) {
	if op, args := v.Expr(); op == cue.OrOp && len(args) > 1 {
		return v, true
	}
	resolved := cue.Dereference(v)
	if op, args := resolved.Expr(); op == cue.OrOp && len(args) > 1 {
		return resolved, true
	}
	return cue.Value{}, false
}

func validateStructBounds(v cue.Value, closed, unresolved bool, bounds structFieldBounds) error {
	if bounds.minFields == nil && bounds.maxFields == nil {
		return nil
	}
	iter, err := v.Fields(cue.Definitions(false), cue.Optional(true), cue.Patterns(true))
	if err != nil {
		return fmt.Errorf("iterate struct fields for bounds check: %w", err)
	}
	var (
		present    uint64
		total      uint64
		hasPattern bool
	)
	for iter.Next() {
		ct := iter.Selector().ConstraintType()
		if ct == cue.PatternConstraint {
			hasPattern = true
			continue
		}
		total++
		if ct != cue.OptionalConstraint {
			present++
		}
	}
	if !hasPattern && v.LookupPath(cue.MakePath(cue.AnyString)).Exists() {
		hasPattern = true
	}
	if bounds.maxFields != nil && present > *bounds.maxFields {
		return fmt.Errorf(
			"struct declares %d fields, exceeding struct.MaxFields(%d)",
			present, *bounds.maxFields,
		)
	}
	if closed && !hasPattern && !unresolved && bounds.minFields != nil && total < *bounds.minFields {
		return fmt.Errorf(
			"closed struct declares at most %d fields, fewer than struct.MinFields(%d)",
			total, *bounds.minFields,
		)
	}
	return nil
}

func extractKeyPattern(pat cue.Value) (string, bool) {
	op, args := pat.Expr()
	if op == cue.RegexMatchOp && len(args) == 1 {
		if s, err := args[0].String(); err == nil {
			return s, true
		}
	}
	if op == cue.AndOp {
		regex, exact := "", true
		for _, arg := range flattenOp(cue.AndOp, args) {
			next, ok := extractKeyPattern(arg)
			exact = exact && ok
			if next == "" {
				continue
			}
			if regex != "" && regex != next {
				exact = false
				continue
			}
			regex = next
		}
		return regex, exact
	}
	if op == cue.NoOp && pat.IncompleteKind() == cue.TopKind && pat.Err() == nil {
		return "", true
	}
	return "", op == cue.NoOp && pat.IncompleteKind() == cue.StringKind && !pat.IsConcrete()
}
