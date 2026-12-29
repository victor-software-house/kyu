// Package ir defines Go JSON types matching `schemas/ir.cue`.
package ir

// Version is the schema `IR` format version.
const Version = 1

// SourceSpan records byte offsets and 1-based line and column numbers.
type SourceSpan struct {
	File      string `json:"file"`
	Line      uint32 `json:"line"`
	Column    uint32 `json:"column"`
	ByteStart uint64 `json:"byte_start"`
	ByteEnd   uint64 `json:"byte_end"`
}

// DiagnosticSeverity sets the severity of a message.
type DiagnosticSeverity string

// Severity values matching `#DiagnosticSeverity`.
const (
	SeverityError   DiagnosticSeverity = "error"
	SeverityWarning DiagnosticSeverity = "warning"
	SeverityNote    DiagnosticSeverity = "note"
)

// DiagnosticEntry is one message logged during a run.
type DiagnosticEntry struct {
	Code     string             `json:"code"`
	Severity DiagnosticSeverity `json:"severity"`
	Message  string             `json:"message"`
	Span     *SourceSpan        `json:"span,omitzero"`
	Hint     string             `json:"hint,omitzero"`
}

// RawAttribute stores a raw `CUE` attribute.
type RawAttribute struct {
	Name string      `json:"name"`
	Body string      `json:"body"`
	Span *SourceSpan `json:"span,omitzero"`
}

// BoundEdge marks an inclusive or exclusive bound.
type BoundEdge string

// Inclusive and exclusive bound edges.
const (
	EdgeInclusive BoundEdge = "inclusive"
	EdgeExclusive BoundEdge = "exclusive"
)

// IntBound stores a signed 128-bit integer bound as base-10 text.
type IntBound struct {
	Limit string    `json:"limit"`
	Edge  BoundEdge `json:"edge"`
}

// FloatBound stores a float bound as decimal text.
type FloatBound struct {
	Limit string    `json:"limit"`
	Edge  BoundEdge `json:"edge"`
}

// NumericBounds stores lower and upper numeric limits.
type NumericBounds struct {
	IntMin   *IntBound   `json:"int_min,omitzero"`
	IntMax   *IntBound   `json:"int_max,omitzero"`
	FloatMin *FloatBound `json:"float_min,omitzero"`
	FloatMax *FloatBound `json:"float_max,omitzero"`
}

// StringRules stores length and regex rules on strings.
type StringRules struct {
	MinChars        *uint64  `json:"min_chars,omitzero"`
	MaxChars        *uint64  `json:"max_chars,omitzero"`
	NonEmpty        bool     `json:"non_empty,omitzero"`
	Patterns        []string `json:"patterns,omitempty"`
	NegatedPatterns []string `json:"negated_patterns,omitempty"`
}

// ListRules stores length and unique-item rules on lists.
type ListRules struct {
	MinLen *uint64 `json:"min_len,omitzero"`
	MaxLen *uint64 `json:"max_len,omitzero"`
	Unique bool    `json:"unique,omitzero"`
}

// Scalar names a `CUE` scalar kind.
type Scalar string

// Scalar kinds in `kyu` `IR`.
const (
	ScalarBool   Scalar = "bool"
	ScalarNull   Scalar = "null"
	ScalarString Scalar = "string"
	ScalarBytes  Scalar = "bytes"
	ScalarInt    Scalar = "int"
	ScalarUint   Scalar = "uint"
	ScalarFloat  Scalar = "float"
	ScalarNumber Scalar = "number"
)

// StructOpenness marks closed, open, or pattern structs.
type StructOpenness string

// Struct openness values.
const (
	OpennessClosed            StructOpenness = "closed"
	OpennessOpen              StructOpenness = "open"
	OpennessClosedWithPattern StructOpenness = "closed-with-pattern"
)

// DisjunctionForm marks how a `CUE` union maps to Rust.
type DisjunctionForm string

// Union forms.
const (
	FormStringEnum   DisjunctionForm = "string-enum"
	FormLiteralEnum  DisjunctionForm = "literal-enum"
	FormTaggedStruct DisjunctionForm = "tagged-struct"
	FormNullable     DisjunctionForm = "nullable"
	FormUntagged     DisjunctionForm = "untagged"
	FormMixed        DisjunctionForm = "mixed"
)

// Literal is one concrete `CUE` value.
//
//sumtype:decl
type Literal interface {
	isLiteral()
}

// NullLiteral encodes `null`.
type NullLiteral struct {
	Kind string `json:"literal"`
}

func (NullLiteral) isLiteral() {}

// BoolLiteral encodes `true` or `false`.
type BoolLiteral struct {
	Kind string `json:"literal"`
	Flag bool   `json:"flag"`
}

func (BoolLiteral) isLiteral() {}

// IntLiteral encodes a signed 128-bit integer as base-10 text.
type IntLiteral struct {
	Kind   string `json:"literal"`
	Number string `json:"number"`
}

func (IntLiteral) isLiteral() {}

// UintLiteral encodes an unsigned 128-bit integer as base-10 text.
type UintLiteral struct {
	Kind   string `json:"literal"`
	Number string `json:"number"`
}

func (UintLiteral) isLiteral() {}

// FloatLiteral encodes a float as decimal text.
type FloatLiteral struct {
	Kind    string `json:"literal"`
	Decimal string `json:"decimal"`
}

func (FloatLiteral) isLiteral() {}

// StringLiteral encodes a UTF-8 string.
type StringLiteral struct {
	Kind string `json:"literal"`
	Text string `json:"text"`
}

func (StringLiteral) isLiteral() {}

// BytesLiteral encodes raw bytes as integer octets.
type BytesLiteral struct {
	Kind  string   `json:"literal"`
	Bytes []uint16 `json:"bytes"`
}

func (BytesLiteral) isLiteral() {}

// ConstraintRule is an extra rule on a type.
//
//sumtype:decl
type ConstraintRule interface {
	isConstraintRule()
}

// MinFieldsRule encodes `struct.MinFields(n)`.
type MinFieldsRule struct {
	Kind  string `json:"rule"`
	Count uint64 `json:"count"`
}

func (MinFieldsRule) isConstraintRule() {}

// MaxFieldsRule encodes `struct.MaxFields(n)`.
type MaxFieldsRule struct {
	Kind  string `json:"rule"`
	Count uint64 `json:"count"`
}

func (MaxFieldsRule) isConstraintRule() {}

// RawExprRule stores a raw `CUE` rule string.
type RawExprRule struct {
	Kind string `json:"rule"`
	Expr string `json:"expr"`
}

func (RawExprRule) isConstraintRule() {}

// StructField describes one field in a struct.
type StructField struct {
	Name           string         `json:"name"`
	SchemaID       string         `json:"schema_id"`
	Optional       bool           `json:"optional"`
	Required       bool           `json:"required"`
	Nullable       bool           `json:"nullable"`
	DefaultLiteral Literal        `json:"default_literal,omitzero"`
	Docs           []string       `json:"docs,omitempty"`
	Span           *SourceSpan    `json:"span,omitzero"`
	Attributes     []RawAttribute `json:"attributes,omitempty"`
}

// PatternConstraint stores a key rule (`[=~"..."]: T`).
type PatternConstraint struct {
	KeyPattern  string `json:"key_pattern,omitzero"`
	EntrySchema string `json:"entry_schema"`
}

// DisjunctionBranch stores one arm of a `CUE` union.
type DisjunctionBranch struct {
	SchemaID   string         `json:"schema_id"`
	IsDefault  bool           `json:"is_default"`
	Literal    Literal        `json:"literal,omitzero"`
	Docs       []string       `json:"docs,omitempty"`
	Attributes []RawAttribute `json:"attributes,omitempty"`
}

// Shape is the sealed sum of `CUE` `IR` shapes.
//
//sumtype:decl
type Shape interface {
	isShape()
}

// PrimitiveShape is a scalar with optional bounds or string rules.
type PrimitiveShape struct {
	Kind          string         `json:"shape"`
	Scalar        Scalar         `json:"scalar"`
	NumericBounds *NumericBounds `json:"numeric_bounds,omitzero"`
	StringRules   *StringRules   `json:"string_rules,omitzero"`
}

func (PrimitiveShape) isShape() {}

// LiteralShape is a single literal value.
type LiteralShape struct {
	Kind    string  `json:"shape"`
	Literal Literal `json:"literal"`
}

func (LiteralShape) isShape() {}

// StructShape is a `CUE` struct type.
type StructShape struct {
	Kind       string              `json:"shape"`
	Openness   StructOpenness      `json:"openness"`
	Fields     []StructField       `json:"fields"`
	Patterns   []PatternConstraint `json:"patterns,omitempty"`
	Embeddings []string            `json:"embeddings,omitempty"`
}

func (StructShape) isShape() {}

// ListShape is a list type (`[...T]`).
type ListShape struct {
	Kind    string     `json:"shape"`
	Element string     `json:"element"`
	Rules   *ListRules `json:"rules,omitzero"`
}

func (ListShape) isShape() {}

// TupleShape is a fixed or open-tail tuple (`[T1, T2, ...Tail]`).
type TupleShape struct {
	Kind     string   `json:"shape"`
	Elements []string `json:"elements"`
	Tail     string   `json:"tail,omitzero"`
}

func (TupleShape) isShape() {}

// MapShape is a map type (`{[string]: T}`).
type MapShape struct {
	Kind        string `json:"shape"`
	KeyPattern  string `json:"key_pattern,omitzero"`
	EntrySchema string `json:"entry_schema"`
}

func (MapShape) isShape() {}

// DisjunctionShape is a `CUE` union (`A | B`).
type DisjunctionShape struct {
	Kind     string              `json:"shape"`
	Form     DisjunctionForm     `json:"form"`
	TagField string              `json:"tag_field,omitzero"`
	Branches []DisjunctionBranch `json:"branches"`
}

func (DisjunctionShape) isShape() {}

// AliasShape is a named alias or newtype wrapper.
type AliasShape struct {
	Kind    string `json:"shape"`
	Target  string `json:"target"`
	Newtype bool   `json:"newtype"`
}

func (AliasShape) isShape() {}

// RefShape points to another entry in `Schema.Definitions`.
type RefShape struct {
	Kind   string `json:"shape"`
	Target string `json:"target"`
}

func (RefShape) isShape() {}

// AnyShape is `CUE` top (`_`).
type AnyShape struct {
	Kind string `json:"shape"`
}

func (AnyShape) isShape() {}

// ConstrainedShape wraps a shape with extra rules.
type ConstrainedShape struct {
	Kind  string           `json:"shape"`
	Inner string           `json:"inner"`
	Rules []ConstraintRule `json:"rules"`
}

func (ConstrainedShape) isShape() {}

// PackageRecord stores package metadata.
type PackageRecord struct {
	Name       string         `json:"name"`
	ImportPath string         `json:"import_path"`
	Docs       []string       `json:"docs,omitempty"`
	Attributes []RawAttribute `json:"attributes,omitempty"`
}

// Definition is one node in `Schema.Definitions`.
type Definition struct {
	ID         string           `json:"id"`
	CuePath    string           `json:"cue_path"`
	RustStem   string           `json:"rust_stem"`
	Docs       []string         `json:"docs,omitempty"`
	Span       *SourceSpan      `json:"span,omitzero"`
	Attributes []RawAttribute   `json:"attributes,omitempty"`
	Deprecated string           `json:"deprecated,omitzero"`
	Rules      []ConstraintRule `json:"rules,omitempty"`
	Shape      Shape            `json:"shape"`
}

// Schema is the root schema `IR` envelope (`ir_version: 1`).
type Schema struct {
	IRVersion   uint32                `json:"ir_version"`
	CueVersion  string                `json:"cue_version"`
	ModulePath  string                `json:"module_path,omitzero"`
	Packages    []PackageRecord       `json:"packages,omitempty"`
	Definitions map[string]Definition `json:"definitions,omitempty"`
	Roots       []string              `json:"roots"`
	Diagnostics []DiagnosticEntry     `json:"diagnostics"`
}

// NewEmptySchema creates an empty `Schema` for `cueVersion`.
func NewEmptySchema(cueVersion string) Schema {
	return Schema{
		IRVersion:   Version,
		CueVersion:  cueVersion,
		Definitions: map[string]Definition{},
		Roots:       []string{},
		Diagnostics: []DiagnosticEntry{},
	}
}
