package schemas

import "list"

// Extraction backend selection.
#BackendChoice: "pure" | "go"

// Emitter derive and ergonomics preset.
#PresetChoice: "serde" | "bok"

// Generated Rust file layout.
#LayoutChoice: "single-file" | "module-per-pkg" | "module-per-def"

// Rust item visibility for generated types and fields.
#VisibilityChoice: "pub" | "pub(crate)" | "private"

// Serde handling for closed `#Def` structs.
#ClosedStructsChoice: "deny" | "allow"

// Handling for open (`...`) structs.
#OpenStructsChoice: "flatten" | "ignore" | "error"

// Default Rust integer selection strategy.
#IntDefaultChoice: "i64" | "i128" | "narrowest"

// Owned Rust string representation.
#StringTypeChoice: "String" | "Box<str>" | "Arc<str>"

// Owned Rust bytes representation.
#BytesTypeChoice: "Vec<u8>" | "Box<[u8]>"

// Sequence container type.
#ListTypeChoice: "Vec" | "BoxSlice"

// Boolean setter policy for `bok` builders and `With` methods.
#BoolModeChoice: "flag" | "param"

// Strategy for breaking recursive schema cycles.
#RecursiveChoice: "box" | "arc" | "error"

// Strategy for fields that are both optional (`?`) and nullable (`null | T`).
#NullableOptionalChoice: "option" | "double-option"

// Runtime validation enforcement mode.
#ValidationChoice: "none" | "garde" | "newtype"

// Behavior when a CUE constraint cannot map directly to Rust.
#UnsupportedRuleChoice: "warn" | "error" | "comment"

// One schema-to-output target entry.
#TargetConfig: {
	// Repo-relative or config-relative CUE file or package path.
	schema!: string & !=""
	// Output directory for generated Rust modules.
	out_dir!: string & !=""
	// Optional package filter within the CUE source.
	package?: string & !=""
}

// Standalone `.config/kyu.*`, `.kyu.*`, `kyu.*`, or Cargo metadata configuration.
#KyuConfig: {
	// Relative path to a standalone base config file (Cargo metadata only).
	config?: string & !=""
	// Extraction backend (`pure` or `go`).
	backend?: #BackendChoice
	// Base derive preset (`serde` or `bok`).
	preset?: #PresetChoice
	// Output module layout.
	layout?: #LayoutChoice
	// Visibility applied to emitted items.
	vis?: #VisibilityChoice
	// Closed struct handling (`deny` emits `deny_unknown_fields`).
	closed_structs?: #ClosedStructsChoice
	// Open struct (`...`) handling.
	open_structs?: #OpenStructsChoice
	// Integer width selection strategy.
	int_default?: #IntDefaultChoice
	// Owned string type.
	string_type?: #StringTypeChoice
	// Owned bytes type.
	bytes_type?: #BytesTypeChoice
	// Sequence container type.
	list_type?: #ListTypeChoice
	// Boolean setter mode for `bok`.
	bool_mode?: #BoolModeChoice
	// Recursive cycle strategy.
	recursive?: #RecursiveChoice
	// Emit `#[non_exhaustive]` on generated structs and enums.
	non_exhaustive?: bool
	// Distinction for optional nullable fields.
	nullable_optional?: #NullableOptionalChoice
	// Validation derive or newtype strategy.
	validation?: #ValidationChoice
	// Emit `#[derive(schemars::JsonSchema)]` on generated types.
	schemars?: bool
	// Forward CUE doc comments to Rust `///` comments.
	emit_docs?: bool
	// Emit defaults from `*default | ...` disjunctions.
	emit_defaults?: bool
	// Behavior for unsupported constraints.
	unsupported_rule?: #UnsupportedRuleChoice
	// Extra derive trait paths appended to generated types.
	extra_derives?: [...(string & !="")]
	// Custom generated file header comment lines.
	header?: [...string]
	// Targets processed by `kyu generate` and `kyu check`.
	targets?: [...#TargetConfig] & list.MinItems(1)
}

// Root schema for `codegen/schema/defaults.toml`.
#DefaultsSchema: {
	// Built-in default values for every config knob.
	defaults!: {
		backend!:           #BackendChoice
		preset!:            #PresetChoice
		layout!:            #LayoutChoice
		vis!:               #VisibilityChoice
		closed_structs!:    #ClosedStructsChoice
		open_structs!:      #OpenStructsChoice
		int_default!:       #IntDefaultChoice
		string_type!:       #StringTypeChoice
		bytes_type!:        #BytesTypeChoice
		list_type!:         #ListTypeChoice
		bool_mode!:         #BoolModeChoice
		recursive!:         #RecursiveChoice
		non_exhaustive!:    bool
		nullable_optional!: #NullableOptionalChoice
		validation!:        #ValidationChoice
		schemars!:          bool
		emit_docs!:         bool
		emit_defaults!:     bool
		unsupported_rule!:  #UnsupportedRuleChoice
	}
	// Canonical top-level config keys accepted by `kyu-config`.
	known_keys!: [...(string & !="")] & list.MinItems(1)
}

// Strict referential validation for `codegen/schema/defaults.toml`.
#DefaultsSchemaStrict: #DefaultsSchema & {
	known_keys: _
	_keySet:    {for k in known_keys {(k): true}}
	_requiredKeys: [
		"backend",
		"preset",
		"layout",
		"vis",
		"closed_structs",
		"open_structs",
		"int_default",
		"string_type",
		"bytes_type",
		"list_type",
		"bool_mode",
		"recursive",
		"non_exhaustive",
		"nullable_optional",
		"validation",
		"schemars",
		"emit_docs",
		"emit_defaults",
		"unsupported_rule",
	]
	_allDefaultsListed: {for k in _requiredKeys {(k): _keySet[k] & true}}
}
