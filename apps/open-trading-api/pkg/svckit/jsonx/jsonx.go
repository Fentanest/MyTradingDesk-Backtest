// Package jsonx provides a strict JSON decoder shared by the Go services.
package jsonx

import (
	"bytes"
	"encoding/json"
	"errors"
	"io"
)

// ErrTrailingData is matched by errors.Is when valid or malformed bytes follow
// the first JSON value.
var ErrTrailingData = errors.New("multiple JSON values")

type trailingDataError struct{ err error }

func (e *trailingDataError) Error() string {
	if e.err != nil {
		return e.err.Error()
	}
	return ErrTrailingData.Error()
}

func (e *trailingDataError) Unwrap() error { return e.err }

func (e *trailingDataError) Is(target error) bool { return target == ErrTrailingData }

// DecodeStrict decodes exactly one JSON value from raw into dst, rejecting
// unknown object fields and any trailing data after the first value.
func DecodeStrict(raw []byte, dst any) error {
	decoder := json.NewDecoder(bytes.NewReader(raw))
	decoder.DisallowUnknownFields()
	if err := decoder.Decode(dst); err != nil {
		return err
	}
	var extra any
	if err := decoder.Decode(&extra); err == nil {
		return &trailingDataError{}
	} else if !errors.Is(err, io.EOF) {
		return &trailingDataError{err: err}
	}
	return nil
}
