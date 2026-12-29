package gedge

#Leaf: {
	code: string & !="" & !~"^bad"
}

#TagUnion: {
	kind: "a"
	leaf: #Leaf
} | {
	kind:  "b"
	count: int & >0 & <10
}

#OpenTyped: {
	base:     #Leaf
	[string]: #Leaf
}

#OpenAny: {
	base: string
	...
}

#Host: {
	ratio:        float & >=0.5 & <=9.5
	leaves:       [...#Leaf]
	by_name:      {[string]: #Leaf}
	maybe_leaf:   null | #Leaf
	union:        #TagUnion
	raw_override: string @rust(type="String")
	open_typed:   #OpenTyped
	open_any:     #OpenAny
}
