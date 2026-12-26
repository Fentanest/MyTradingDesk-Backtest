package handlers

import (
	"io"
	"testing"

	"github.com/fentanest/mytradingdesk/pkg/svckit/testkit"
)

func readBody(t *testing.T, body io.Reader) string {
	t.Helper()
	return testkit.ReadBody(t, body)
}
