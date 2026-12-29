package boksuite

// Output codec with acronyms and aliases.
#Codec: *"json" | "http" | "http-client" | "FooBar" @rust(aliases(http = "h1"))

// All-defaulted child struct (derives Default + nested closure setter).
#TlsConfig: {
	allow_insecure: *false | bool
	min_version:    *"1.3" | string
}

// Child struct with a required field (direct setter + partial(nested) only).
#AuthConfig: {
	token: string
	scope: *"read" | string
}

// All-defaulted struct with 4+ bare defaults triggering #[bok(on(_, default))].
#HoistedDefaults: {
	codec:   #Codec
	tls:     #TlsConfig
	retries: *0 | int & >=0 & <=10
	ratio:   *0.0 | float
	tags:    *"" | string
	extra_a: *false | bool @rust(bool_mode = "param")
}

// Root configuration combining nested defaults, required child, and collections.
#AppConfig: {
	name:      string
	enabled:   bool
	tls:       #TlsConfig
	opt_tls?:  #TlsConfig
	auth:      #AuthConfig
	tags:      [...string]
	labels:    {[string]: string}
	proxy:     null | string
}
