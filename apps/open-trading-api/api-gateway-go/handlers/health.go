package handlers

// Track 12 health contract: liveness reports only this process, while
// readiness aggregates the gateway's hard application dependencies. Optional
// broker/data buses are deliberately excluded; duplicating their own
// fail-closed policies here would make an otherwise usable gateway unready.

import (
	"encoding/json"
	"io"
	"net/http"
	"strings"
	"sync"
	"time"

	"github.com/fentanest/mytradingdesk/pkg/svckit/netdial"
	"github.com/gofiber/fiber/v2"
)

// Core readiness can take 2.2s under I/O load; reuse one IPv4 transport to avoid FD leaks.
var healthProbeClient = &http.Client{Timeout: 4 * time.Second, Transport: netdial.IPv4Transport()}

type UpstreamHealth struct {
	Name       string         `json:"name"`
	URL        string         `json:"url"`
	HealthPath string         `json:"health_path"`
	Status     string         `json:"status"`
	HTTPStatus int            `json:"http_status,omitempty"`
	Message    string         `json:"message,omitempty"`
	Payload    map[string]any `json:"payload,omitempty"`
}

func RegisterHealth(app *fiber.App, d *Deps, configLoaded bool) {
	app.Get("/health/live", func(c *fiber.Ctx) error {
		return c.JSON(fiber.Map{
			"status":        "live",
			"service":       "api-gateway",
			"config_loaded": configLoaded,
		})
	})

	if d == nil {
		d = &Deps{}
	}
	ready := func(c *fiber.Ctx) error {
		calendar := calendarReaderReadinessFor(d)
		specs := [3]struct {
			name string
			url  string
		}{
			{"rust", d.RustEngine},
			{"lean", d.LeanBacktest},
			{"ls_coordinator", d.LSCoordinator},
		}
		upstreams := make([]UpstreamHealth, len(specs))
		var wg sync.WaitGroup
		wg.Add(len(specs))
		for i, spec := range specs {
			go func(idx int, name, baseURL string) {
				defer wg.Done()
				upstreams[idx] = probeUpstream(name, baseURL, "/health/ready")
			}(i, spec.name, spec.url)
		}
		wg.Wait()

		overallStatus := "healthy"
		if calendar["status"] == "unavailable" {
			overallStatus = "degraded"
		}
		for _, upstream := range upstreams {
			if upstream.Status != "healthy" {
				overallStatus = "degraded"
				break
			}
		}

		statusCode := fiber.StatusOK
		if overallStatus != "healthy" {
			statusCode = fiber.StatusServiceUnavailable
		}
		return c.Status(statusCode).JSON(fiber.Map{
			"status":          overallStatus,
			"service":         "api-gateway",
			"config_loaded":   configLoaded,
			"calendar_reader": calendar,
			"checked_at":      time.Now().UTC().Format(time.RFC3339),
			"upstream":        upstreams,
		})
	}

	app.Get("/health/ready", ready)
	// Legacy API clients and local tooling retain the original aggregate path.
	app.Get("/api/health", ready)
}

func probeUpstream(name, baseURL, healthPath string) UpstreamHealth {
	if strings.TrimSpace(baseURL) == "" {
		return UpstreamHealth{
			Name:       name,
			URL:        baseURL,
			HealthPath: healthPath,
			Status:     "not_configured",
			Message:    "upstream not configured",
		}
	}

	req, err := http.NewRequest(http.MethodGet, strings.TrimRight(baseURL, "/")+healthPath, nil)
	if err != nil {
		return UpstreamHealth{
			Name:       name,
			URL:        baseURL,
			HealthPath: healthPath,
			Status:     "error",
			Message:    err.Error(),
		}
	}

	resp, err := healthProbeClient.Do(req)
	if err != nil {
		return UpstreamHealth{
			Name:       name,
			URL:        baseURL,
			HealthPath: healthPath,
			Status:     "error",
			Message:    err.Error(),
		}
	}
	defer resp.Body.Close()

	payload := map[string]any{}
	decodeErr := json.NewDecoder(io.LimitReader(resp.Body, 1<<20)).Decode(&payload)

	status := "healthy"
	if resp.StatusCode < 200 || resp.StatusCode >= 300 {
		status = "error"
	} else if decodeErr != nil {
		return UpstreamHealth{
			Name:       name,
			URL:        baseURL,
			HealthPath: healthPath,
			Status:     "error",
			HTTPStatus: resp.StatusCode,
			Message:    "upstream health body is not valid JSON: " + decodeErr.Error(),
		}
	} else if rawStatus, ok := payload["status"].(string); ok {
		normalized := strings.ToLower(strings.TrimSpace(rawStatus))
		if normalized != "" && normalized != "ok" && normalized != "healthy" && normalized != "ready" {
			status = normalized
		}
	}

	message := ""
	if status != "healthy" {
		if rawMessage, ok := payload["message"].(string); ok {
			message = rawMessage
		} else {
			message = http.StatusText(resp.StatusCode)
		}
	}

	return UpstreamHealth{
		Name:       name,
		URL:        baseURL,
		HealthPath: healthPath,
		Status:     status,
		HTTPStatus: resp.StatusCode,
		Message:    message,
		Payload:    payload,
	}
}
