package service

// Output format for service payloads.
#Format: *"json" | "yaml" | "toml" @rust(aliases(yaml = "yml"))

// Authentication mode for outbound requests.
#Auth: {
	kind:  "token"
	token: string & !=""
} | {
	kind:      "mtls"
	cert_path: string & !=""
}

// Runtime settings for one API service.
#ServiceConfig: {
	// Service slug used in logs and metrics.
	name: string & =~"^[a-z][a-z0-9-]*$"
	// Listening TCP port.
	port: *8080 | (int & >=1 & <=65535)
	// Retry count for idempotent upstream calls.
	retries: *3 | (int & >=0 & <=10)
	// Enable TLS on the public listener.
	tls: *true | bool
	// Allow insecure HTTP redirects.
	follow_redirects: *false | bool
	// Optional override host.
	host?: string
	// Explicit nullable proxy URL.
	proxy: null | string
	// Default output format.
	format: #Format
	// Outbound auth strategy.
	auth: #Auth
	// Arbitrary user labels.
	labels: {
		env: string
		...
	}
}
