// Dynamic schema using `list` stdlib rules and a `let` binding (Go frontend).
package policy

import "list"

let _minTags = 1

// Tagging policy enforced by Go `CUE`.
#Policy: {
	// Non-empty unique list of labels.
	tags: [...string] & list.MinItems(_minTags) & list.UniqueItems()
	// Minimum quorum count.
	quorum: *3 | (int & >=1 & <=15)
}
