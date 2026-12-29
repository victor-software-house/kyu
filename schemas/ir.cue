package schemas

// Source file location span in UTF-8 byte offsets and 1-based line/column coordinates.
#SourceSpan: {
	// Repository-relative or logical source path.
	file!: string & !=""
	// 1-based start line.
	line!: int & >=1
	// 1-based start column.
	column!: int & >=1
	// Start UTF-8 byte offset.
	byte_start!: int & >=0
	// Exclusive end UTF-8 byte offset.
	byte_end!: int & >=byte_start
}

// Severity level for extraction diagnostics.
#DiagnosticSeverity: "error" | "warning" | "note"

// Structured extraction diagnostic carried alongside the IR.
#DiagnosticEntry: {
	// Dot-namespaced machine code (`kyu.<domain>.<reason>`).
	code!: string & !=""
	// Severity level.
	severity!: #DiagnosticSeverity
	// Concise lowercase diagnostic message.
	message!: string & !=""
	// Optional source span.
	span?: #SourceSpan
	// Optional recovery hint.
	hint?: string & !=""
}

// Primitive scalar kind in CUE.
#PrimitiveScalar: "bool" | "null" | "string" | "bytes" | "int" | "uint" | "float" | "number"

// Struct openness model in CUE.
#StructOpenness: "closed" | "open" | "closed_with_pattern"

// One named field on a CUE struct definition.
#Field: {
	// Wire/CUE field name.
	name!: string & !=""
	// Referenced `SchemaId` key in `Schema.definitions`.
	schema_id!: string & !=""
	// Optional marker (`?`).
	optional!: bool
	// Required marker (`!`).
	required!: bool
	// Explicit nullability (`null | T`), distinct from `optional`.
	nullable!: bool
	// Extracted doc comment lines.
	docs?: [...string]
	// Source location of the field declaration.
	span?: #SourceSpan
}

// Versioned lossless Schema IR (`ir_version: 1`).
#Schema: {
	// Wire schema format version.
	ir_version!: 1
	// Evaluated CUE toolchain or language version tag.
	cue_version!: string & !=""
	// CUE module path when loaded from a module.
	module_path?: string
	// Root definition IDs emitted by default.
	roots!: [...(string & !="")]
	// Diagnostics collected during extraction.
	diagnostics!: [...#DiagnosticEntry]
}
