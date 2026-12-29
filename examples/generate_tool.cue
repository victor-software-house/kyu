// Run `cue cmd generate` to invoke `kyu generate` from a CUE workspace.
package service

import "tool/exec"

command: generate: {
	run: exec.Run & {
		cmd: ["kyu", "generate"]
	}
}
