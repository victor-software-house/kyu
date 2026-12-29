// Package main exposes the frozen three-function C ABI archive compiled into kyu-go.
package main

/*
#include <stdlib.h>
*/
import "C"

import (
	"unsafe"

	"github.com/victor-software-house/kyu/crates/kyu-go/extractor/internal/extract"
)

//export kyu_extract
func kyu_extract(reqPtr *C.char, reqLen C.int) (out *C.char) {
	defer func() {
		if recovered := recover(); recovered != nil {
			out = C.CString(string(extract.PanicResponse("kyu_extract", recovered)))
		}
	}()
	if reqPtr == nil || reqLen < 0 {
		return C.CString(string(extract.InvalidRequestResponse("null or negative request buffer")))
	}
	payload := C.GoBytes(unsafe.Pointer(reqPtr), reqLen)
	return C.CString(string(extract.Dispatch(payload)))
}

//export kyu_vet
func kyu_vet(reqPtr *C.char, reqLen C.int) (out *C.char) {
	defer func() {
		if recovered := recover(); recovered != nil {
			out = C.CString(string(extract.PanicResponse("kyu_vet", recovered)))
		}
	}()
	if reqPtr == nil || reqLen < 0 {
		return C.CString(string(extract.InvalidRequestResponse("null or negative vet buffer")))
	}
	payload := C.GoBytes(unsafe.Pointer(reqPtr), reqLen)
	return C.CString(string(extract.DispatchVet(payload)))
}

//export kyu_free
func kyu_free(ptr *C.char) {
	if ptr != nil {
		C.free(unsafe.Pointer(ptr))
	}
}

func main() {}
