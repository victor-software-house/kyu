package schemas

// Source file location span in UTF-8 byte offsets and 1-based line/column coordinates.
#SourceSpan: {
	file!:       string & !=""
	line!:       int & >=1
	column!:     int & >=1
	byte_start!: int & >=0
	byte_end!:   int & >=byte_start
}

// Severity level for extraction diagnostics.
#DiagnosticSeverity: "error" | "warning" | "note"

// Structured extraction diagnostic carried alongside the IR.
#DiagnosticEntry: {
	code!:     string & !=""
	severity!: #DiagnosticSeverity
	message!:  string & !=""
	span?:     #SourceSpan
	hint?:     string & !=""
}

// Unparsed CUE attribute preserved in the IR.
#RawAttribute: {
	name!: string & !=""
	body!: string
	span?: #SourceSpan
}

// Inclusive or exclusive numeric bound endpoint.
#BoundEdge: "inclusive" | "exclusive"

#IntBound: {
	limit!: string & =~"^-?[0-9]+$"
	edge!:  #BoundEdge
}

#FloatBound: {
	limit!: string & !=""
	edge!:  #BoundEdge
}

#NumericBounds: {
	int_min?:   #IntBound
	int_max?:   #IntBound
	float_min?: #FloatBound
	float_max?: #FloatBound
}

#StringRules: {
	min_chars?:        int & >=0
	max_chars?:        int & >=0
	non_empty?:        bool
	patterns?:         [...string]
	negated_patterns?: [...string]
}

#ListRules: {
	min_len?: int & >=0
	max_len?: int & >=0
	unique?:  bool
}

#Scalar: "bool" | "null" | "string" | "bytes" | "int" | "uint" | "float" | "number"

#StructOpenness: "closed" | "open" | "closed-with-pattern"

#DisjunctionForm: "string-enum" | "literal-enum" | "tagged-struct" | "nullable" | "untagged" | "mixed"

#Literal: {
	literal!: "null"
} | {
	literal!: "bool"
	flag!:    bool
} | {
	literal!: "int"
	number!:  string & =~"^-?[0-9]+$"
} | {
	literal!: "uint"
	number!:  string & =~"^[0-9]+$"
} | {
	literal!: "float"
	decimal!: string & !=""
} | {
	literal!: "string"
	text!:    string
} | {
	literal!: "bytes"
	bytes!:   [...(int & >=0 & <=255)]
}

#StructField: {
	name!:            string & !=""
	schema_id!:       string & !=""
	optional!:        bool
	required!:        bool
	nullable!:        bool
	default_literal?: #Literal
	docs?:            [...string]
	span?:            #SourceSpan
	attributes?:      [...#RawAttribute]
}

#PatternConstraint: {
	key_pattern?:  string
	entry_schema!: string & !=""
}

#DisjunctionBranch: {
	schema_id!:  string & !=""
	is_default!: bool
	literal?:    #Literal
	docs?:       [...string]
	attributes?: [...#RawAttribute]
}

#ConstraintRule: {
	rule!:  "min-fields"
	count!: int & >=0
} | {
	rule!:  "max-fields"
	count!: int & >=0
} | {
	rule!: "raw-expr"
	expr!: string & !=""
}

#Shape: {
	shape!:          "primitive"
	scalar!:         #Scalar
	numeric_bounds?: #NumericBounds
	string_rules?:   #StringRules
} | {
	shape!:   "literal"
	literal!: #Literal
} | {
	shape!:      "struct"
	openness!:   #StructOpenness
	fields!:     [...#StructField]
	patterns?:   [...#PatternConstraint]
	embeddings?: [...(string & !="")]
} | {
	shape!:   "list"
	element!: string & !=""
	rules?:   #ListRules
} | {
	shape!:    "tuple"
	elements!: [...(string & !="")]
	tail?:     string & !=""
} | {
	shape!:        "map"
	key_pattern?:  string
	entry_schema!: string & !=""
} | {
	shape!:     "disjunction"
	form!:      #DisjunctionForm
	tag_field?: string & !=""
	branches!:  [...#DisjunctionBranch]
} | {
	shape!:   "alias"
	target!:  string & !=""
	newtype!: bool
} | {
	shape!:  "ref"
	target!: string & !=""
} | {
	shape!: "any"
} | {
	shape!: "constrained"
	inner!: string & !=""
	rules!: [...#ConstraintRule]
}

#PackageRecord: {
	name!:        string & !=""
	import_path!: string
	docs?:        [...string]
	attributes?:  [...#RawAttribute]
}

#Definition: {
	id!:         string & !=""
	cue_path!:   string & !=""
	rust_stem!:  string & !=""
	docs?:       [...string]
	span?:       #SourceSpan
	attributes?: [...#RawAttribute]
	deprecated?: string
	rules?:      [...#ConstraintRule]
	shape!:      #Shape
}

// Versioned lossless Schema IR (`ir_version: 1`).
#Schema: {
	ir_version!:  1
	cue_version!: string & !=""
	module_path?: string
	packages?:    [...#PackageRecord]
	definitions?: {[string]: #Definition}
	roots!:       [...(string & !="")]
	diagnostics!: [...#DiagnosticEntry]
}
