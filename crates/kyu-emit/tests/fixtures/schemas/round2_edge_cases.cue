package round2

#Base: string
#NewName: #Base @rust(newtype)
#Flag: bool @rust(newtype)
#FlagAlias: #Flag
#Maybe: null | string
#SelfUnder: "self_" | "ok"
#Tagged: { kind: "a", id: int } | { kind: "b", code: int }
#Foo: {
	bar_baz: *1 | int
}
#FooBar: {
	baz: *2 | int
}
#Holder: {
	maybe_text: *"x" | #Maybe
	maybe_null: *null | #Maybe
	name:       *"ok" | #NewName
	alias_flag: *false | #FlagAlias
	under:      #SelfUnder
}
