package edge

#Base: string
#Name: #Base
#Flag: bool @rust(newtype)
#Code: 200 | 404
#Proto: "self" | "http"
#Option: { x: int }
#OpenEvent: { kind: "a", id: int, ... } | { kind: "b", code: int }
#LoopA: {
	b?:    #LoopB
	pair?: [string, #LoopA]
}
#LoopB: null | #LoopA
#Holder: {
	num:       *5 | number
	name:      *"x" | #Name
	on:        *false | #Flag
	code:      *404 | #Code
	proto:     *"http" | #Proto
	boxed:     *"a" | string @rust(box)
	opt_host?: string @rust(default = "make_host")
	"foo-bar": string
	foo_bar:   string
	custom:    string @rust(type = "f64")
}
