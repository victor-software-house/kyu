package service

// Output format.
#Format: *"json" | "yaml"

// Runtime settings.
#Service: {
	// Listening port.
	port: *8080 | (int & >=1 & <=65535)
	// Optional host name.
	host?: string
	// Format choice.
	format: #Format
}
