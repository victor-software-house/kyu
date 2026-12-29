package extract

import (
	"math"
	"math/big"
	"slices"
	"strings"
	"unicode"

	"cuelang.org/go/cue"
	"cuelang.org/go/cue/ast"
	"cuelang.org/go/cue/token"

	"github.com/victor-software-house/kyu/crates/kyu-go/extractor/internal/ir"
)

func mergeNumericBounds(left, right *ir.NumericBounds) *ir.NumericBounds {
	if left == nil {
		return right
	}
	if right == nil {
		return left
	}
	return &ir.NumericBounds{
		IntMin:   tightenIntMin(left.IntMin, right.IntMin),
		IntMax:   tightenIntMax(left.IntMax, right.IntMax),
		FloatMin: tightenFloatMin(left.FloatMin, right.FloatMin),
		FloatMax: tightenFloatMax(left.FloatMax, right.FloatMax),
	}
}

func tightenFloatMin(a, b *ir.FloatBound) *ir.FloatBound {
	if a == nil {
		return b
	}
	if b == nil {
		return a
	}
	av, aOK := new(big.Rat).SetString(a.Limit)
	bv, bOK := new(big.Rat).SetString(b.Limit)
	if !aOK || !bOK {
		return b
	}
	switch av.Cmp(bv) {
	case 1:
		return a
	case -1:
		return b
	default:
		return &ir.FloatBound{Limit: a.Limit, Edge: stricterEdge(a.Edge, b.Edge)}
	}
}

func tightenFloatMax(a, b *ir.FloatBound) *ir.FloatBound {
	if a == nil {
		return b
	}
	if b == nil {
		return a
	}
	av, aOK := new(big.Rat).SetString(a.Limit)
	bv, bOK := new(big.Rat).SetString(b.Limit)
	if !aOK || !bOK {
		return b
	}
	switch av.Cmp(bv) {
	case -1:
		return a
	case 1:
		return b
	default:
		return &ir.FloatBound{Limit: a.Limit, Edge: stricterEdge(a.Edge, b.Edge)}
	}
}

func tightenIntMin(a, b *ir.IntBound) *ir.IntBound {
	if a == nil {
		return b
	}
	if b == nil {
		return a
	}
	av, aOK := new(big.Int).SetString(a.Limit, 10)
	bv, bOK := new(big.Int).SetString(b.Limit, 10)
	if !aOK || !bOK {
		return b
	}
	switch av.Cmp(bv) {
	case 1:
		return a
	case -1:
		return b
	default:
		return &ir.IntBound{Limit: a.Limit, Edge: stricterEdge(a.Edge, b.Edge)}
	}
}

func tightenIntMax(a, b *ir.IntBound) *ir.IntBound {
	if a == nil {
		return b
	}
	if b == nil {
		return a
	}
	av, aOK := new(big.Int).SetString(a.Limit, 10)
	bv, bOK := new(big.Int).SetString(b.Limit, 10)
	if !aOK || !bOK {
		return b
	}
	switch av.Cmp(bv) {
	case -1:
		return a
	case 1:
		return b
	default:
		return &ir.IntBound{Limit: a.Limit, Edge: stricterEdge(a.Edge, b.Edge)}
	}
}

func stricterEdge(left, right ir.BoundEdge) ir.BoundEdge {
	if left == ir.EdgeExclusive || right == ir.EdgeExclusive {
		return ir.EdgeExclusive
	}
	return ir.EdgeInclusive
}

func mergeStringRules(left, right *ir.StringRules) *ir.StringRules {
	if left == nil {
		return right
	}
	if right == nil {
		return left
	}
	merged := &ir.StringRules{
		MinChars:        maxUintPtr(left.MinChars, right.MinChars),
		MaxChars:        minUintPtr(left.MaxChars, right.MaxChars),
		NonEmpty:        left.NonEmpty || right.NonEmpty,
		Patterns:        append(slices.Clone(left.Patterns), right.Patterns...),
		NegatedPatterns: append(slices.Clone(left.NegatedPatterns), right.NegatedPatterns...),
	}
	return merged
}

func mergeListRules(left, right *ir.ListRules) *ir.ListRules {
	if left == nil {
		return right
	}
	if right == nil {
		return left
	}
	return &ir.ListRules{
		MinLen: maxUintPtr(left.MinLen, right.MinLen),
		MaxLen: minUintPtr(left.MaxLen, right.MaxLen),
		Unique: left.Unique || right.Unique,
	}
}

func maxUintPtr(a, b *uint64) *uint64 {
	if a == nil {
		return b
	}
	if b == nil {
		return a
	}
	return new(max(*a, *b))
}

func minUintPtr(a, b *uint64) *uint64 {
	if a == nil {
		return b
	}
	if b == nil {
		return a
	}
	return new(min(*a, *b))
}

func classifyDisjunction(branches []ir.DisjunctionBranch, defs map[string]ir.Definition) (ir.DisjunctionForm, string) {
	if len(branches) == 2 {
		for i := range branches {
			if isNullBranch(&branches[i], defs) {
				return ir.FormNullable, ""
			}
		}
	}
	if len(branches) > 0 && allStringLiterals(branches) {
		return ir.FormStringEnum, ""
	}
	if len(branches) > 0 && allLiterals(branches) {
		return ir.FormLiteralEnum, ""
	}
	structs := make([]ir.StructShape, 0, len(branches))
	for _, b := range branches {
		shape, ok := resolveShape(b.SchemaID, defs)
		if !ok {
			continue
		}
		if st, ok := shape.(ir.StructShape); ok {
			structs = append(structs, st)
		}
	}
	if len(structs) == len(branches) && len(structs) > 0 {
		if tag, ok := detectStructTag(structs, defs); ok {
			return ir.FormTaggedStruct, tag
		}
		return ir.FormUntagged, ""
	}
	return ir.FormMixed, ""
}

func resolveShape(id string, defs map[string]ir.Definition) (ir.Shape, bool) {
	seen := make(map[string]struct{}, 4)
	cur := id
	for {
		if _, dup := seen[cur]; dup {
			return nil, false
		}
		seen[cur] = struct{}{}
		def, ok := defs[cur]
		if !ok {
			return nil, false
		}
		ref, isRef := def.Shape.(ir.RefShape)
		if !isRef {
			return def.Shape, true
		}
		cur = ref.Target
	}
}

func isNullBranch(b *ir.DisjunctionBranch, defs map[string]ir.Definition) bool {
	if _, ok := b.Literal.(ir.NullLiteral); ok {
		return true
	}
	shape, ok := resolveShape(b.SchemaID, defs)
	if !ok {
		return false
	}
	switch s := shape.(type) {
	case ir.LiteralShape:
		_, isNull := s.Literal.(ir.NullLiteral)
		return isNull
	case ir.PrimitiveShape:
		return s.Scalar == ir.ScalarNull
	case ir.StructShape, ir.ListShape, ir.TupleShape, ir.MapShape, ir.DisjunctionShape, ir.AliasShape, ir.RefShape, ir.AnyShape, ir.ConstrainedShape:
		return false
	default:
		return false
	}
}

func allStringLiterals(branches []ir.DisjunctionBranch) bool {
	for _, b := range branches {
		if _, ok := b.Literal.(ir.StringLiteral); !ok {
			return false
		}
	}
	return true
}

func allLiterals(branches []ir.DisjunctionBranch) bool {
	for _, b := range branches {
		if b.Literal == nil {
			return false
		}
	}
	return true
}

func detectStructTag(structs []ir.StructShape, defs map[string]ir.Definition) (string, bool) {
	if len(structs) == 0 {
		return "", false
	}
	for _, candidate := range structs[0].Fields {
		seen := make(map[string]struct{}, len(structs))
		matched := true
		for i := range structs {
			lit, ok := findFieldStringLiteral(&structs[i], candidate.Name, defs)
			if !ok {
				matched = false
				break
			}
			if _, dup := seen[lit]; dup {
				matched = false
				break
			}
			seen[lit] = struct{}{}
		}
		if matched && len(seen) == len(structs) {
			return candidate.Name, true
		}
	}
	return "", false
}

func findFieldStringLiteral(st *ir.StructShape, fieldName string, defs map[string]ir.Definition) (string, bool) {
	for _, f := range st.Fields {
		if f.Name != fieldName {
			continue
		}
		def, ok := defs[f.SchemaID]
		if !ok {
			return "", false
		}
		litShape, ok := def.Shape.(ir.LiteralShape)
		if !ok {
			return "", false
		}
		strLit, ok := litShape.Literal.(ir.StringLiteral)
		if !ok {
			return "", false
		}
		return strLit.Text, true
	}
	return "", false
}

func toRustStem(cueName string) string {
	var b strings.Builder
	for seg := range strings.FieldsFuncSeq(cueName, func(r rune) bool {
		return r == '.' || r == '_' || r == '-'
	}) {
		trimmed := strings.TrimLeft(seg, "#")
		if trimmed == "" {
			continue
		}
		runes := []rune(trimmed)
		b.WriteRune(unicode.ToUpper(runes[0]))
		b.WriteString(string(runes[1:]))
	}
	if b.Len() == 0 {
		return "Anonymous"
	}
	return b.String()
}

func spanFromPos(pos token.Pos) *ir.SourceSpan {
	if !pos.IsValid() || pos.Filename() == "" {
		return nil
	}
	offset := uint64(max(pos.Offset(), 0))
	return &ir.SourceSpan{
		File:      pos.Filename(),
		Line:      clampOneBasedUint32(pos.Line()),
		Column:    clampOneBasedUint32(pos.Column()),
		ByteStart: offset,
		ByteEnd:   offset,
	}
}

func clampOneBasedUint32(n int) uint32 {
	if n <= 1 {
		return 1
	}
	if n > math.MaxUint32 {
		return math.MaxUint32
	}
	return uint32(n)
}

func docsFromGroups(groups []*ast.CommentGroup) []string {
	var lines []string
	for _, group := range groups {
		if group == nil || !group.Doc {
			continue
		}
		for _, comment := range group.List {
			text := strings.TrimPrefix(comment.Text, "//")
			text = strings.TrimPrefix(text, " ")
			lines = append(lines, strings.TrimRight(text, " \t\r\n"))
		}
	}
	return lines
}

func extractAttrs(v cue.Value, kind cue.AttrKind) []ir.RawAttribute {
	rawAttrs := v.Attributes(kind)
	if len(rawAttrs) == 0 {
		return nil
	}
	out := make([]ir.RawAttribute, 0, len(rawAttrs))
	for _, attr := range rawAttrs {
		out = append(out, ir.RawAttribute{
			Name: attr.Name(),
			Body: attr.Contents(),
		})
	}
	return out
}

func extractDeprecated(attrs []ir.RawAttribute) string {
	for _, attr := range attrs {
		if attr.Name == "deprecated" {
			return attr.Body
		}
	}
	return ""
}
