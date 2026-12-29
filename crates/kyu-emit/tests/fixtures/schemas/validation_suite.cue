package validate

// Named constrained port type.
#Port: int & >=1 & <=65535

// Unit enum (skipped by garde).
#Mode: *"fast" | "safe"

// Literal enum (custom schemars JSON Schema).
#HttpStatus: *200 | 404 | 500

// Nested validated child struct.
#Target: {
	host: string & !="" & =~"^[a-z0-9.-]+$"
	port: *8080 | #Port
}

// Root configuration exercising numeric, float, string, and list rules.
#Listener: {
	name:       string & =~"^[a-z][a-z0-9-]*$"
	port:       *8080 | int & >=1 & <=65535
	full_u16:   int & >=0 & <=65535
	retries:    *3 | int & >0 & <10
	ratio:      *0.5 | float & >=0.0 & <=1.0
	note:       string & !=""
	tags:       [...string]
	mode:       #Mode
	status:     #HttpStatus
	target:     #Target
	extra_flag: bool
}
