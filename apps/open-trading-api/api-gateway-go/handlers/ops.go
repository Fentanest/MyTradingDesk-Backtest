package handlers

import (
	"bytes"
	"encoding/json"
	"os"
	"path/filepath"
	"strconv"
	"strings"

	"github.com/gofiber/fiber/v2"
)

const (
	defaultWriteAuditLimit = 25
	maxWriteAuditLimit     = 100
)

type writeAuditTimelineEvent struct {
	Timestamp      string         `json:"timestamp"`
	TraceID        string         `json:"trace_id,omitempty"`
	Category       string         `json:"category"`
	Operation      string         `json:"operation"`
	UserID         string         `json:"user_id"`
	Mode           string         `json:"mode,omitempty"`
	Route          string         `json:"route"`
	Outcome        string         `json:"outcome"`
	StatusCode     int            `json:"status_code,omitempty"`
	Message        string         `json:"message,omitempty"`
	StockCode      string         `json:"stock_code,omitempty"`
	Exchange       string         `json:"exchange,omitempty"`
	Action         string         `json:"action,omitempty"`
	Quantity       string         `json:"quantity,omitempty"`
	Price          string         `json:"price,omitempty"`
	OrderNo        string         `json:"order_no,omitempty"`
	OrderID        string         `json:"order_id,omitempty"`
	ReservedOrder  string         `json:"reserved_order_no,omitempty"`
	DryRun         bool           `json:"dry_run,omitempty"`
	ErrorCode      string         `json:"error_code,omitempty"`
	Hint           string         `json:"hint,omitempty"`
	Retryable      bool           `json:"retryable,omitempty"`
	UpstreamStatus string         `json:"upstream_status,omitempty"`
	KISMessage     string         `json:"kis_message,omitempty"`
	KISMsgCode     string         `json:"kis_msg_code,omitempty"`
	KISRtCode      string         `json:"kis_rt_code,omitempty"`
	TimelineKey    string         `json:"timeline_key"`
	Summary        string         `json:"summary"`
	Request        map[string]any `json:"request,omitempty"`
	Response       map[string]any `json:"response,omitempty"`
}

type deployMetadataService struct {
	Service   string `json:"service"`
	ImageRef  string `json:"image_ref"`
	Digest    string `json:"digest,omitempty"`
	BuildDate string `json:"build_date,omitempty"`
	GitCommit string `json:"git_commit,omitempty"`
}

func RegisterOps(g fiber.Router, d *Deps) {
	g.Get("/deploy-metadata", func(c *fiber.Ctx) error {
		namespace := firstNonEmptyString(
			strings.TrimSpace(os.Getenv("IMAGE_NAMESPACE")),
			"fentanest",
		)
		tag := firstNonEmptyString(strings.TrimSpace(os.Getenv("IMAGE_TAG")), "latest")
		sharedBuildDate := strings.TrimSpace(os.Getenv("BUILD_DATE"))
		sharedCommit := strings.TrimSpace(os.Getenv("GIT_COMMIT"))
		sharedDigest := strings.TrimSpace(os.Getenv("IMAGE_DIGEST"))

		services := []deployMetadataService{
			buildDeployMetadataService("context-service", "mytradingdesk-context-service", namespace, tag, sharedDigest, sharedBuildDate, sharedCommit),
			buildDeployMetadataService("tradingagents-web", "mytradingdesk-tradingagents-web", namespace, tag, sharedDigest, sharedBuildDate, sharedCommit),
			buildDeployMetadataService("workspace-ui", "mytradingdesk-kis-workspace-ui", namespace, tag, sharedDigest, sharedBuildDate, sharedCommit),
			buildDeployMetadataService("watch-bot-live-ui", "mytradingdesk-kis-watch-bot-live-ui", namespace, tag, sharedDigest, sharedBuildDate, sharedCommit),
			buildDeployMetadataService("backtester-ui", "mytradingdesk-kis-backtester-ui", namespace, tag, sharedDigest, sharedBuildDate, sharedCommit),
			buildDeployMetadataService("api-gateway", "mytradingdesk-kis-api-gateway", namespace, tag, sharedDigest, sharedBuildDate, sharedCommit),
			buildDeployMetadataService("core-engine", "mytradingdesk-kis-core-engine", namespace, tag, sharedDigest, sharedBuildDate, sharedCommit),
			buildDeployMetadataService("lean-backtester", "mytradingdesk-kis-lean-backtester", namespace, tag, sharedDigest, sharedBuildDate, sharedCommit),
		}

		return c.JSON(fiber.Map{
			"status": "ok",
			"stack": fiber.Map{
				"image_namespace":   namespace,
				"image_tag":         tag,
				"image_digest":      sharedDigest,
				"build_date":        sharedBuildDate,
				"git_commit":        sharedCommit,
				"image_pull_policy": strings.TrimSpace(os.Getenv("IMAGE_PULL_POLICY")),
				"lean_engine_image": strings.TrimSpace(os.Getenv("LEAN_ENGINE_IMAGE")),
			},
			"services": services,
		})
	})

	g.Get("/write-audit", func(c *fiber.Ctx) error {
		limit := parseWriteAuditLimit(c.Query("limit"))
		modeFilter := strings.TrimSpace(c.Query("mode"))
		stockCodeFilter := strings.ToUpper(strings.TrimSpace(c.Query("stock_code")))
		traceIDFilter := strings.TrimSpace(c.Query("trace_id"))
		outcomeFilter := strings.TrimSpace(c.Query("outcome"))
		operationFilter := strings.TrimSpace(c.Query("operation"))

		events, err := loadWriteAuditTimeline(
			d,
			limit,
			modeFilter,
			stockCodeFilter,
			traceIDFilter,
			outcomeFilter,
			operationFilter,
		)
		if err != nil {
			return errJSON(c, fiber.StatusInternalServerError, "failed to read write audit log")
		}

		stats := fiber.Map{
			"total":         len(events),
			"success_count": 0,
			"error_count":   0,
		}
		for _, event := range events {
			if event.Outcome == "success" {
				stats["success_count"] = stats["success_count"].(int) + 1
			}
			if event.Outcome == "error" {
				stats["error_count"] = stats["error_count"].(int) + 1
			}
		}

		return c.JSON(fiber.Map{
			"status": "ok",
			"events": events,
			"stats":  stats,
			"filters": fiber.Map{
				"limit":      limit,
				"mode":       modeFilter,
				"stock_code": stockCodeFilter,
				"trace_id":   traceIDFilter,
				"outcome":    outcomeFilter,
				"operation":  operationFilter,
			},
		})
	})
}

func buildDeployMetadataService(
	service string,
	imageName string,
	namespace string,
	tag string,
	fallbackDigest string,
	fallbackBuildDate string,
	fallbackCommit string,
) deployMetadataService {
	prefix := strings.ToUpper(strings.ReplaceAll(service, "-", "_"))
	return deployMetadataService{
		Service:   service,
		ImageRef:  firstNonEmptyString(strings.TrimSpace(os.Getenv(prefix+"_IMAGE_REF")), namespace+"/"+imageName+":"+tag),
		Digest:    firstNonEmptyString(strings.TrimSpace(os.Getenv(prefix+"_IMAGE_DIGEST")), fallbackDigest),
		BuildDate: firstNonEmptyString(strings.TrimSpace(os.Getenv(prefix+"_BUILD_DATE")), fallbackBuildDate),
		GitCommit: firstNonEmptyString(strings.TrimSpace(os.Getenv(prefix+"_GIT_COMMIT")), fallbackCommit),
	}
}

func parseWriteAuditLimit(raw string) int {
	limit := defaultWriteAuditLimit
	if parsed, err := strconv.Atoi(strings.TrimSpace(raw)); err == nil && parsed > 0 {
		limit = parsed
	}
	return clampInt(limit, 1, maxWriteAuditLimit)
}

func loadWriteAuditTimeline(
	d *Deps,
	limit int,
	modeFilter string,
	stockCodeFilter string,
	traceIDFilter string,
	outcomeFilter string,
	operationFilter string,
) ([]writeAuditTimelineEvent, error) {
	root := defaultDataRootValue(d.DataRoot)
	if root == "" {
		return []writeAuditTimelineEvent{}, nil
	}
	path := filepath.Join(root, "diagnostics", "api-gateway", "write-audit", "write-events.jsonl")
	raw, err := os.ReadFile(path)
	if err != nil {
		if os.IsNotExist(err) {
			return []writeAuditTimelineEvent{}, nil
		}
		return nil, err
	}

	lines := bytes.Split(raw, []byte{'\n'})
	events := make([]writeAuditTimelineEvent, 0, min(limit, len(lines)))
	for idx := len(lines) - 1; idx >= 0 && len(events) < limit; idx-- {
		line := bytes.TrimSpace(lines[idx])
		if len(line) == 0 {
			continue
		}
		var event writeAuditEvent
		if err := json.Unmarshal(line, &event); err != nil {
			continue
		}
		normalized := normalizeWriteAuditEvent(event)
		if modeFilter != "" && normalized.Mode != modeFilter {
			continue
		}
		if stockCodeFilter != "" && strings.ToUpper(normalized.StockCode) != stockCodeFilter {
			continue
		}
		if traceIDFilter != "" && normalized.TraceID != traceIDFilter {
			continue
		}
		if outcomeFilter != "" && normalized.Outcome != outcomeFilter {
			continue
		}
		if operationFilter != "" && normalized.Operation != operationFilter {
			continue
		}
		events = append(events, normalized)
	}
	return events, nil
}

func normalizeWriteAuditEvent(event writeAuditEvent) writeAuditTimelineEvent {
	request := cloneAuditMap(event.Request)
	response := cloneAuditMap(event.Response)
	stockCode := firstNonEmptyFromMap(request, "stock_code")
	orderNo := firstNonEmptyFromMap(request, "order_no")
	orderID := firstNonEmptyFromMap(response, "order_id")
	reservedOrder := firstNonEmptyFromMap(request, "reserved_order_no")
	timelineKey := buildWriteTimelineKey(event, stockCode, orderNo, orderID, reservedOrder)

	return writeAuditTimelineEvent{
		Timestamp:      event.Timestamp,
		TraceID:        event.TraceID,
		Category:       event.Category,
		Operation:      event.Operation,
		UserID:         event.UserID,
		Mode:           event.Mode,
		Route:          event.Route,
		Outcome:        event.Outcome,
		StatusCode:     event.StatusCode,
		Message:        event.Message,
		StockCode:      stockCode,
		Exchange:       firstNonEmptyFromMap(request, "exchange"),
		Action:         firstNonEmptyFromMap(request, "action"),
		Quantity:       firstNonEmptyFromMap(request, "quantity"),
		Price:          firstNonEmptyFromMap(request, "price"),
		OrderNo:        orderNo,
		OrderID:        orderID,
		ReservedOrder:  reservedOrder,
		DryRun:         auditBool(request["dry_run"]) || auditBool(response["dry_run"]),
		ErrorCode:      firstNonEmptyFromMap(response, "error_code"),
		Hint:           firstNonEmptyFromMap(response, "hint"),
		Retryable:      auditBool(response["retryable"]),
		UpstreamStatus: firstNonEmptyFromMap(response, "upstream_status"),
		KISMessage:     firstNonEmptyFromMap(response, "kis_message"),
		KISMsgCode:     firstNonEmptyFromMap(response, "kis_msg_code"),
		KISRtCode:      firstNonEmptyFromMap(response, "kis_rt_code"),
		TimelineKey:    timelineKey,
		Summary:        buildWriteAuditSummary(event, request, response),
		Request:        request,
		Response:       response,
	}
}

func cloneAuditMap(value map[string]any) map[string]any {
	if value == nil {
		return nil
	}
	cloned := make(map[string]any, len(value))
	for key, item := range value {
		cloned[key] = item
	}
	return cloned
}

func firstNonEmptyFromMap(value map[string]any, keys ...string) string {
	if value == nil {
		return ""
	}
	for _, key := range keys {
		if item := strings.TrimSpace(asString(value[key])); item != "" {
			return item
		}
	}
	return ""
}

func buildWriteTimelineKey(event writeAuditEvent, stockCode, orderNo, orderID, reservedOrder string) string {
	switch {
	case orderID != "":
		return "order-id:" + orderID
	case orderNo != "":
		return "order-no:" + orderNo
	case reservedOrder != "":
		return "reserved-order:" + reservedOrder
	case stockCode != "":
		return "stock:" + stockCode
	case event.TraceID != "":
		return "trace:" + event.TraceID
	default:
		return "route:" + event.Route
	}
}

func buildWriteAuditSummary(
	event writeAuditEvent,
	request map[string]any,
	response map[string]any,
) string {
	parts := []string{
		event.Category,
		event.Operation,
		event.Outcome,
	}
	if stockCode := firstNonEmptyFromMap(request, "stock_code"); stockCode != "" {
		parts = append(parts, stockCode)
	}
	if action := firstNonEmptyFromMap(request, "action"); action != "" {
		parts = append(parts, action)
	}
	if quantity := firstNonEmptyFromMap(request, "quantity"); quantity != "" {
		parts = append(parts, "qty="+quantity)
	}
	if orderNo := firstNonEmptyFromMap(request, "order_no"); orderNo != "" {
		parts = append(parts, "order_no="+orderNo)
	}
	if orderID := firstNonEmptyFromMap(response, "order_id"); orderID != "" {
		parts = append(parts, "order_id="+orderID)
	}
	if auditBool(request["dry_run"]) || auditBool(response["dry_run"]) {
		parts = append(parts, "dry_run")
	}
	if errorCode := firstNonEmptyFromMap(response, "error_code"); errorCode != "" {
		parts = append(parts, "error_code="+errorCode)
	}
	if event.Message != "" {
		parts = append(parts, event.Message)
	} else if message := firstNonEmptyFromMap(response, "message", "kis_message"); message != "" {
		parts = append(parts, message)
	}
	return strings.Join(parts, " | ")
}

func auditBool(value any) bool {
	flag, _ := value.(bool)
	return flag
}

func firstNonEmptyString(values ...string) string {
	for _, value := range values {
		if strings.TrimSpace(value) != "" {
			return strings.TrimSpace(value)
		}
	}
	return ""
}
