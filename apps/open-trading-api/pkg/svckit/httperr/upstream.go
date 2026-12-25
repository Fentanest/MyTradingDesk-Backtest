package httperr

import "fmt"

// UpstreamStatusError is the shared shape for a non-2xx upstream HTTP response.
// Body is retained for safe classification and must not be exposed by Error().
type UpstreamStatusError struct {
	StatusCode int
	Body       string
	Op         string
}

func (e *UpstreamStatusError) Error() string {
	if e == nil {
		return "upstream status error"
	}
	if e.Op != "" {
		return fmt.Sprintf("%s: status=%d", e.Op, e.StatusCode)
	}
	return fmt.Sprintf("upstream status=%d", e.StatusCode)
}
