package orderguard

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"io"
	"net/http"
	"strings"
	"time"
)

type RPCEnvelope struct {
	RequestDigest string          `json:"request_digest"`
	OK            bool            `json:"ok"`
	Payload       json.RawMessage `json:"payload,omitempty"`
	Error         string          `json:"error,omitempty"`
}

func RPCResponse(key []byte, purpose string, request []byte, payload any, err error) ([]byte, string) {
	e := RPCEnvelope{RequestDigest: Digest(request), OK: err == nil}
	if err == nil {
		e.Payload, _ = json.Marshal(payload)
	} else {
		e.Error = "n18_internal_request_denied"
	}
	raw, _ := json.Marshal(e)
	return raw, Sign(key, purpose+":response", raw)
}
func CallRPC(ctx context.Context, client *http.Client, base, purpose string, key []byte, input, output any) error {
	if len(key) < 32 || !strings.HasPrefix(base, "http://") && !strings.HasPrefix(base, "https://") {
		return errors.New("n18_internal_auth_unavailable")
	}
	raw, e := json.Marshal(input)
	if e != nil || len(raw) > MaxCommandBytes {
		return Invalid()
	}
	ctx, cancel := context.WithTimeout(ctx, 10*time.Second)
	defer cancel()
	req, e := http.NewRequestWithContext(ctx, http.MethodPost, strings.TrimRight(base, "/")+"/internal/n18/"+purpose, bytes.NewReader(raw))
	if e != nil {
		return Invalid()
	}
	req.Header.Set("Content-Type", "application/json")
	req.Header.Set("X-N18-Signature", Sign(key, purpose, raw))
	copied := *client
	copied.CheckRedirect = func(*http.Request, []*http.Request) error { return http.ErrUseLastResponse }
	response, e := copied.Do(req)
	if e != nil {
		return errors.New("n18_internal_unavailable")
	}
	defer response.Body.Close()
	body, e := io.ReadAll(io.LimitReader(response.Body, MaxCommandBytes+1))
	if e != nil || len(body) > MaxCommandBytes || response.StatusCode != 200 || !Verify(key, purpose+":response", body, response.Header.Get("X-N18-Signature")) {
		return errors.New("n18_internal_auth_failed")
	}
	var envelope RPCEnvelope
	if StrictDecode(body, &envelope) != nil || envelope.RequestDigest != Digest(raw) || !envelope.OK {
		return errors.New("n18_internal_request_denied")
	}
	if output != nil {
		return StrictDecode(envelope.Payload, output)
	}
	return nil
}
