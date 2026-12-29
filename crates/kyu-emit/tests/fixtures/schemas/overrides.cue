package demo

@rust(vis = "pub(crate)", derive(PartialOrd))

// API key wrapper.
#ApiKey: string @rust(newtype)

// Custom tagged event.
#Event: {
	kind: "up"
	ok:   bool
} | {
	kind:   "down"
	reason: string
} @rust(enum_style = "adjacent", tag = "t", content = "c", non_exhaustive)

#Cfg: {
	endpoint:   string @rust(type = "String", name = "api_url")
	skipped:    int    @rust(skip)
	boxed:      string @rust(box, default)
	custom_def: string @rust(default = "custom_default_fn")
} @deprecated("use #CfgV2")
