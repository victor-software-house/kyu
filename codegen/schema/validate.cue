@extern(embed)

package schema

import "github.com/victor-software-house/kyu/schemas"

defaults: schemas.#DefaultsSchemaStrict
defaults: _ @embed(file="defaults.toml")
