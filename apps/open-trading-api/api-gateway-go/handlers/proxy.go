package handlers

import (
	"bytes"
	"fmt"
	"github.com/gofiber/fiber/v2"
	"github.com/gofiber/fiber/v2/middleware/proxy"
	"io"
	"net/http"
	"net/textproto"
	"strings"
	"time"
)

var httpClientFactory = func(timeout time.Duration) *http.Client {
	return &http.Client{Timeout: timeout}
}

// proxyToRust forwards the current request to the Rust core-engine.
func proxyToRust(c *fiber.Ctx, d *Deps, method, path string) error {
	err := forward(c, d.RustEngine, method, path, "")
	if err == nil && strings.HasPrefix(path, "/api/ls/") && c.Response().StatusCode() == fiber.StatusBadGateway {
		preserveBrokerError(c)
	}
	return err
}

func proxyToLean(c *fiber.Ctx, d *Deps, method, path string) error {
	return forward(c, d.LeanBacktest, method, path, "")
}

func forward(c *fiber.Ctx, base, method, path, hint string) error {
	return forwardWithTimeout(c, base, method, path, hint, 0)
}

func forwardWithTimeout(c *fiber.Ctx, base, method, path, hint string, timeout time.Duration) error {
	return forwardWithTimeoutAndRetries(c, base, method, path, hint, timeout, 1, 0)
}

func forwardWithTimeoutAndRetries(
	c *fiber.Ctx,
	base, method, path, hint string,
	timeout time.Duration,
	attempts int,
	retryDelay time.Duration,
) error {
	if base == "" {
		return errJSON(c, fiber.StatusBadGateway, "upstream not configured")
	}
	base = strings.TrimRight(base, "/")
	url := base + path
	if q := c.Request().URI().QueryString(); len(q) > 0 {
		url += "?" + string(q)
	}

	if timeout > 0 {
		return forwardWithHTTPClientRetries(c, url, method, hint, timeout, attempts, retryDelay)
	}

	// Override method on the outgoing request.
	c.Request().Header.SetMethod(method)
	var err error
	err = proxy.Do(c, url)
	if err != nil {
		if hint != "" {
			return errJSON(c, fiber.StatusBadGateway, hint)
		}
		return errJSON(c, fiber.StatusBadGateway, err.Error())
	}
	// Strip upstream "Server" header to avoid leakage.
	c.Response().Header.Del(fiber.HeaderServer)
	return nil
}

func forwardWithHTTPClientRetries(
	c *fiber.Ctx,
	url, method, hint string,
	timeout time.Duration,
	attempts int,
	retryDelay time.Duration,
) error {
	if attempts < 1 {
		attempts = 1
	}

	var lastErr error
	for attempt := 1; attempt <= attempts; attempt++ {
		statusCode, headers, body, retryable, err := doForwardWithHTTPClient(c, url, method, timeout)
		if err == nil {
			for key := range c.GetRespHeaders() {
				c.Response().Header.Del(key)
			}
			for key, values := range headers {
				for _, value := range values {
					c.Append(key, value)
				}
			}
			c.Response().Header.Del(fiber.HeaderServer)
			c.Status(statusCode)
			return c.Send(body)
		}

		lastErr = err
		if !retryable || attempt == attempts {
			break
		}
		if retryDelay > 0 {
			timer := time.NewTimer(retryDelay)
			select {
			case <-timer.C:
			case <-c.Context().Done():
				timer.Stop()
				attempt = attempts
			}
		}
	}

	if hint != "" {
		return errJSON(c, fiber.StatusBadGateway, hint)
	}
	return errJSON(c, fiber.StatusBadGateway, lastErr.Error())
}

func doForwardWithHTTPClient(
	c *fiber.Ctx,
	url, method string,
	timeout time.Duration,
) (int, http.Header, []byte, bool, error) {
	req, err := http.NewRequestWithContext(c.Context(), method, url, bytes.NewReader(c.Body()))
	if err != nil {
		return 0, nil, nil, false, err
	}

	for key, values := range c.GetReqHeaders() {
		canonicalKey := textproto.CanonicalMIMEHeaderKey(key)
		switch canonicalKey {
		case fiber.HeaderHost, fiber.HeaderContentLength:
			continue
		default:
			for _, value := range values {
				req.Header.Add(canonicalKey, value)
			}
		}
	}

	client := httpClientFactory(timeout)
	resp, err := client.Do(req)
	if err != nil {
		return 0, nil, nil, true, err
	}
	defer resp.Body.Close()

	body, err := io.ReadAll(io.LimitReader(resp.Body, maxProxyResponseBytes+1))
	if err != nil {
		return 0, nil, nil, false, err
	}
	if len(body) > maxProxyResponseBytes {
		return 0, nil, nil, false, fmt.Errorf("upstream response exceeds %d bytes", maxProxyResponseBytes)
	}
	return resp.StatusCode, resp.Header.Clone(), body, false, nil
}

// maxProxyResponseBytes bounds a forwarded upstream response (PDF/large JSON allowed).
const maxProxyResponseBytes = 32 << 20
