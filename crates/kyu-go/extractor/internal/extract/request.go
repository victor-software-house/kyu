// Package extract turns `CUE` files into schema `IR` using `cuelang.org/go`.
package extract

import (
	"context"
	"encoding/json/v2"
	"errors"
	"fmt"
	"math"
	"os"
	"time"

	"github.com/victor-software-house/kyu/crates/kyu-go/extractor/internal/ir"
)

const (
	defaultDeadlineMS       = 30_000
	defaultMaxResponseBytes = 32 * 1024 * 1024
)

// Mode picks the task `Dispatch` runs.
type Mode string

// Supported run modes.
const (
	ModeExtractSource Mode = "extract-source"
	ModeExtractDir    Mode = "extract-dir"
	ModeEvalJSON      Mode = "eval-json"
)

// Request is the JSON input for `kyu_extract`.
type Request struct {
	Mode             Mode   `json:"mode"`
	File             string `json:"file,omitzero"`
	Source           string `json:"source,omitzero"`
	Dir              string `json:"dir,omitzero"`
	Package          string `json:"package,omitzero"`
	DeadlineMS       uint64 `json:"deadline_ms,omitzero"`
	MaxResponseBytes uint64 `json:"max_response_bytes,omitzero"`
}

// VetRequest is the JSON input for `kyu_vet`.
type VetRequest struct {
	SchemaFile       string `json:"schema_file,omitzero"`
	SchemaSource     string `json:"schema_source,omitzero"`
	SchemaDir        string `json:"schema_dir,omitzero"`
	Definition       string `json:"definition,omitzero"`
	PayloadJSON      string `json:"payload_json"`
	DeadlineMS       uint64 `json:"deadline_ms,omitzero"`
	MaxResponseBytes uint64 `json:"max_response_bytes,omitzero"`
}

// ErrorBody stores a JSON failure message.
type ErrorBody struct {
	Code    string         `json:"code"`
	Message string         `json:"message"`
	Span    *ir.SourceSpan `json:"span,omitzero"`
}

// Error records a failure code, span, and cause.
type Error struct {
	Code    string
	Message string
	Span    *ir.SourceSpan
	Err     error
}

// Error returns the failure text.
func (e *Error) Error() string {
	return e.Code + ": " + e.Message
}

// Unwrap returns the cause for `errors.Is` and `errors.AsType`.
func (e *Error) Unwrap() error {
	return e.Err
}

// Body returns the JSON error body.
func (e *Error) Body() *ErrorBody {
	return &ErrorBody{
		Code:    e.Code,
		Message: e.Message,
		Span:    e.Span,
	}
}

// Response is the JSON result from `kyu_extract` and `kyu_vet`.
type Response struct {
	OK     bool       `json:"ok"`
	Schema *ir.Schema `json:"schema,omitzero"`
	JSON   string     `json:"json,omitzero"`
	Error  *ErrorBody `json:"error,omitzero"`
}

// Dispatch decodes `reqJSON`, runs the task, and caps the JSON size.
func Dispatch(reqJSON []byte) []byte {
	var req Request
	if err := json.Unmarshal(reqJSON, &req, json.RejectUnknownMembers(true)); err != nil {
		return InvalidRequestResponse(fmt.Sprintf("invalid extract request JSON: %v", err))
	}

	limit := effectiveMaxBytes(req.MaxResponseBytes)
	if uint64(len(req.Source)) > limit {
		return marshalError("kyu.extract.response_too_large", fmt.Sprintf("source size (%d bytes) exceeded limit (%d bytes)", len(req.Source), limit))
	}

	ctx, cancel := contextWithDeadline(req.DeadlineMS)
	defer cancel()

	var resp Response
	switch req.Mode {
	case ModeExtractSource:
		schema, err := Source(ctx, req.File, req.Source)
		resp = schemaResponse(&schema, err)
	case ModeExtractDir:
		schema, err := Dir(ctx, req.Dir, req.Package)
		resp = schemaResponse(&schema, err)
	case ModeEvalJSON:
		rendered, err := EvalJSON(ctx, req.File, req.Source, req.Dir)
		if err != nil {
			resp = Response{OK: false, Error: errorBody(err)}
		} else {
			resp = Response{OK: true, JSON: rendered}
		}
	default:
		return InvalidRequestResponse(fmt.Sprintf("unknown extract mode %q", req.Mode))
	}

	return marshalBounded(resp, limit)
}

// DispatchVet checks a JSON payload against a `CUE` schema.
func DispatchVet(reqJSON []byte) []byte {
	var req VetRequest
	if err := json.Unmarshal(reqJSON, &req, json.RejectUnknownMembers(true)); err != nil {
		return InvalidRequestResponse(fmt.Sprintf("invalid vet request JSON: %v", err))
	}

	limit := effectiveMaxBytes(req.MaxResponseBytes)
	if uint64(len(req.PayloadJSON)) > limit {
		return marshalError("kyu.extract.response_too_large", fmt.Sprintf("payload size (%d bytes) exceeded limit (%d bytes)", len(req.PayloadJSON), limit))
	}

	ctx, cancel := contextWithDeadline(req.DeadlineMS)
	defer cancel()

	if err := Vet(ctx, &req); err != nil {
		return marshalBounded(Response{OK: false, Error: errorBody(err)}, limit)
	}
	return marshalBounded(Response{OK: true}, limit)
}

// PanicResponse turns a Go panic into a JSON error.
func PanicResponse(fn string, recovered any) []byte {
	return marshalError("kyu.go.panic", fmt.Sprintf("internal panic in %s: %v", fn, recovered))
}

// InvalidRequestResponse turns a bad call into a JSON error.
func InvalidRequestResponse(detail string) []byte {
	return marshalError("kyu.go.invalid_request", detail)
}

func schemaResponse(schema *ir.Schema, err error) Response {
	if err != nil {
		return Response{OK: false, Error: errorBody(err)}
	}
	return Response{OK: true, Schema: schema}
}

func errorBody(err error) *ErrorBody {
	if extErr, ok := errors.AsType[*Error](err); ok {
		return extErr.Body()
	}
	return &ErrorBody{
		Code:    "kyu.go.eval_error",
		Message: err.Error(),
	}
}

func effectiveMaxBytes(requested uint64) uint64 {
	if requested == 0 {
		return defaultMaxResponseBytes
	}
	return requested
}

func contextWithDeadline(deadlineMS uint64) (context.Context, context.CancelFunc) {
	if deadlineMS == 0 {
		deadlineMS = defaultDeadlineMS
	}
	const maxDeadlineMS = uint64(math.MaxInt64 / int64(time.Millisecond))
	dur := time.Duration(min(deadlineMS, maxDeadlineMS)) * time.Millisecond
	return context.WithTimeoutCause(
		context.Background(),
		dur,
		fmt.Errorf("kyu Go extractor deadline exceeded (%s)", dur),
	)
}

// checkDeadline maps cancel and timeout states in one place.
func checkDeadline(ctx context.Context) error {
	err := ctx.Err()
	if err == nil {
		return nil
	}
	cause := context.Cause(ctx)
	if errors.Is(err, context.DeadlineExceeded) || errors.Is(cause, os.ErrDeadlineExceeded) {
		return &Error{
			Code:    "kyu.extract.timeout",
			Message: cause.Error(),
			Err:     cause,
		}
	}
	if errors.Is(err, context.Canceled) {
		return &Error{
			Code:    "kyu.go.canceled",
			Message: cause.Error(),
			Err:     cause,
		}
	}
	return &Error{
		Code:    "kyu.go.canceled",
		Message: err.Error(),
		Err:     err,
	}
}

func marshalBounded(resp Response, maxBytes uint64) []byte {
	encoded, err := json.Marshal(resp)
	if err != nil {
		return marshalError("kyu.go.encode_error", fmt.Sprintf("failed to encode response: %v", err))
	}
	if uint64(len(encoded)) > maxBytes {
		return marshalError(
			"kyu.extract.response_too_large",
			fmt.Sprintf("serialized IR response (%d bytes) exceeded limit (%d bytes)", len(encoded), maxBytes),
		)
	}
	return encoded
}

func marshalError(code, message string) []byte {
	encoded, err := json.Marshal(Response{
		OK: false,
		Error: &ErrorBody{
			Code:    code,
			Message: message,
		},
	})
	if err != nil {
		return []byte(`{"ok":false,"error":{"code":"kyu.go.encode_error","message":"failed to marshal error"}}`)
	}
	return encoded
}
