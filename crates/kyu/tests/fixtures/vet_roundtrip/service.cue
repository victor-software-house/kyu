// Service schema for end-to-end `cue vet` round-trip verification.
package roundtrip

// Network port constrained to valid non-zero TCP ports.
#Port: int & >=1 & <=65535

// Wire serialization format with a short YAML alias.
#Format: *"json" | "yaml" @rust(aliases(yaml = "yml"))

// Runtime service configuration.
#ServiceConfig: {
	// Service display name.
	name: string & !=""
	// Listening port.
	port: *8080 | #Port
	// Sampling ratio in `[0.0, 1.0]`.
	rate: *0.5 | (float & >=0.0 & <=1.0)
	// Enable TLS on the listener.
	tls: *true | bool
	// Output format.
	format: #Format
	// Optional DNS host label.
	host?: string & !="" & =~"^[a-z][a-z0-9-]*$"
	// Optional proxy address (nullable).
	proxy?: null | string
	// Static key-value labels.
	labels: {[string]: string}
}
