package handlers

import (
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"testing"

	"github.com/gofiber/fiber/v2"
)

func TestRegisterOpsWriteAuditReturnsEmptyWhenFileMissing(t *testing.T) {
	t.Parallel()

	tmp := t.TempDir()
	app := fiber.New()
	RegisterOps(app.Group("/api/ops"), &Deps{DataRoot: tmp})

	req := httptest.NewRequest(http.MethodGet, "/api/ops/write-audit", nil)
	resp, err := app.Test(req)
	if err != nil {
		t.Fatalf("ops write-audit request failed: %v", err)
	}
	defer resp.Body.Close()

	var payload map[string]any
	if err := json.NewDecoder(resp.Body).Decode(&payload); err != nil {
		t.Fatalf("decode payload failed: %v", err)
	}

	if resp.StatusCode != http.StatusOK {
		t.Fatalf("expected 200, got %d", resp.StatusCode)
	}
	if payload["status"] != "ok" {
		t.Fatalf("unexpected status payload: %#v", payload)
	}
	events := asArray(payload["events"])
	if len(events) != 0 {
		t.Fatalf("expected empty events, got %#v", events)
	}
}

func TestRegisterOpsDeployMetadataReturnsStackAndServiceRefs(t *testing.T) {
	t.Setenv("IMAGE_NAMESPACE", "acme")
	t.Setenv("IMAGE_TAG", "2026.05.24")
	t.Setenv("BUILD_DATE", "2026-05-24T10:00:00Z")
	t.Setenv("API_GATEWAY_IMAGE_DIGEST", "sha256:gateway")

	app := fiber.New()
	RegisterOps(app.Group("/api/ops"), &Deps{})

	req := httptest.NewRequest(http.MethodGet, "/api/ops/deploy-metadata", nil)
	resp, err := app.Test(req)
	if err != nil {
		t.Fatalf("ops deploy-metadata request failed: %v", err)
	}
	defer resp.Body.Close()

	var payload map[string]any
	if err := json.NewDecoder(resp.Body).Decode(&payload); err != nil {
		t.Fatalf("decode payload failed: %v", err)
	}

	if resp.StatusCode != http.StatusOK {
		t.Fatalf("expected 200, got %d", resp.StatusCode)
	}
	stack := asMap(payload["stack"])
	if asString(stack["image_namespace"]) != "acme" {
		t.Fatalf("unexpected stack namespace: %#v", stack)
	}
	if asString(stack["image_tag"]) != "2026.05.24" {
		t.Fatalf("unexpected stack tag: %#v", stack)
	}
	services := asArray(payload["services"])
	if len(services) == 0 {
		t.Fatalf("expected service metadata, got %#v", services)
	}
	foundGateway := false
	for _, item := range services {
		service := asMap(item)
		if asString(service["service"]) != "api-gateway" {
			continue
		}
		foundGateway = true
		if asString(service["image_ref"]) != "acme/mytradingdesk-kis-api-gateway:2026.05.24" {
			t.Fatalf("unexpected gateway image ref: %#v", service)
		}
		if asString(service["digest"]) != "sha256:gateway" {
			t.Fatalf("unexpected gateway digest: %#v", service)
		}
	}
	if !foundGateway {
		t.Fatalf("expected api-gateway service metadata, got %#v", services)
	}
}

func TestRegisterOpsWriteAuditReturnsRecentFilteredTimeline(t *testing.T) {
	t.Parallel()

	tmp := t.TempDir()
	path := filepath.Join(tmp, "diagnostics", "api-gateway", "write-audit", "write-events.jsonl")
	if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
		t.Fatalf("mkdir audit dir failed: %v", err)
	}

	raw, err := json.Marshal(writeAuditEvent{
		Timestamp: "2026-05-24T00:00:01Z",
		TraceID:   "mut-old",
		Category:  "order",
		Operation: "execute",
		UserID:    "default",
		Mode:      "vps",
		Route:     "/api/domestic-stock/order/execute",
		Outcome:   "success",
		Request: map[string]any{
			"stock_code": "NVDA",
			"action":     "BUY",
			"quantity":   2,
		},
		Response: map[string]any{
			"order_id": "OVR-1",
		},
	})
	if err != nil {
		t.Fatalf("marshal first event failed: %v", err)
	}
	raw2, err := json.Marshal(writeAuditEvent{
		Timestamp: "2026-05-24T00:00:02Z",
		TraceID:   "mut-new",
		Category:  "order",
		Operation: "cancel",
		UserID:    "default",
		Mode:      "prod",
		Route:     "/api/domestic-stock/order/cancel",
		Outcome:   "error",
		Message:   "broker rejected",
		Request: map[string]any{
			"stock_code": "005930",
			"order_no":   "ORD-1",
			"action":     "SELL",
			"quantity":   3,
		},
		Response: map[string]any{
			"error_code": "upstream_rejected",
			"hint":       "주문 파라미터를 확인해 주세요.",
			"retryable":  false,
		},
	})
	if err != nil {
		t.Fatalf("marshal second event failed: %v", err)
	}

	if err := os.WriteFile(path, append(append(raw, '\n'), append(raw2, '\n')...), 0o644); err != nil {
		t.Fatalf("write audit log failed: %v", err)
	}

	app := fiber.New()
	RegisterOps(app.Group("/api/ops"), &Deps{DataRoot: tmp})

	req := httptest.NewRequest(http.MethodGet, "/api/ops/write-audit?limit=1&stock_code=005930&mode=prod&operation=cancel", nil)
	resp, err := app.Test(req)
	if err != nil {
		t.Fatalf("ops write-audit request failed: %v", err)
	}
	defer resp.Body.Close()

	var payload map[string]any
	if err := json.NewDecoder(resp.Body).Decode(&payload); err != nil {
		t.Fatalf("decode payload failed: %v", err)
	}

	if resp.StatusCode != http.StatusOK {
		t.Fatalf("expected 200, got %d", resp.StatusCode)
	}
	events := asArray(payload["events"])
	if len(events) != 1 {
		t.Fatalf("expected one filtered event, got %#v", events)
	}
	event := asMap(events[0])
	if asString(event["trace_id"]) != "mut-new" {
		t.Fatalf("expected most recent event, got %#v", event)
	}
	if asString(event["stock_code"]) != "005930" {
		t.Fatalf("expected stock_code 005930, got %#v", event)
	}
	if asString(event["timeline_key"]) != "order-no:ORD-1" {
		t.Fatalf("unexpected timeline key: %#v", event)
	}
	if asString(event["error_code"]) != "upstream_rejected" {
		t.Fatalf("unexpected error code: %#v", event)
	}
	if asString(event["operation"]) != "cancel" {
		t.Fatalf("unexpected operation: %#v", event)
	}
	stats := asMap(payload["stats"])
	if asInt(stats["error_count"]) != 1 || asInt(stats["success_count"]) != 0 {
		t.Fatalf("unexpected stats: %#v", stats)
	}
	filters := asMap(payload["filters"])
	if asString(filters["operation"]) != "cancel" {
		t.Fatalf("unexpected filters: %#v", filters)
	}
}
