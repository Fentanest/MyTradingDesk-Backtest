package handlers

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net/http"
	"os"
	"sort"
	"strings"
	"time"

	"github.com/gofiber/fiber/v2"
)

const (
	maxStrategyFileBytes          = 2 << 20
	maxValidationResponseBytes    = 4 << 20
	maxStrategyBuildResponseBytes = 8 << 20
)

// readLimited reads at most max bytes and fails loudly on overflow.
func readLimited(r io.Reader, max int64) ([]byte, error) {
	data, err := io.ReadAll(io.LimitReader(r, max+1))
	if err != nil {
		return nil, err
	}
	if int64(len(data)) > max {
		return nil, fmt.Errorf("size limit exceeded (%d bytes)", max)
	}
	return data, nil
}

// RegisterFiles wires /api/files/* endpoints (.kis.yaml import/export/templates).
func RegisterFiles(g fiber.Router, d *Deps) {
	g.Post("/import", importStrategyHandler(d))
	g.Post("/validate", validateStrategyFileHandler(d))

	// Export by strategy id
	g.Get("/export/:id", exportStrategyByIDHandler(d))
	g.Post("/export/:id", exportStrategyByIDHandler(d))
	g.Post("/export", exportStrategyContentHandler(d))

	// Templates listing
	g.Get("/templates", func(c *fiber.Ctx) error {
		out := make([]fiber.Map, 0)
		seen := map[string]struct{}{}
		dirs := strategyTemplatesDirs(d)
		for _, templatesDir := range dirs {
			entries, err := os.ReadDir(templatesDir)
			if err != nil {
				if os.IsNotExist(err) {
					continue
				}
				return errJSON(c, fiber.StatusInternalServerError, "전략 파일을 처리하지 못했습니다. 잠시 후 다시 시도해 주세요.")
			}
			for _, e := range entries {
				if e.IsDir() || !strings.HasSuffix(e.Name(), ".kis.yaml") {
					continue
				}
				id := strings.TrimSuffix(e.Name(), ".kis.yaml")
				if _, ok := seen[id]; ok {
					continue
				}
				path := templateFile(dirs, templatesDir, e.Name())
				if path == "" {
					continue
				}
				seen[id] = struct{}{}
				parsed, err := parseStrategyFile(path)
				if err != nil {
					continue
				}
				out = append(out, fiber.Map{
					"id":                      id,
					"name":                    parsed.Name,
					"description":             parsed.Description,
					"category":                parsed.Category,
					"tags":                    parsed.Tags,
					"strategy_version":        parsed.StrategyVersion,
					"builder_mode":            parsed.BuilderMode,
					"param_group_count":       parsed.ParamGroupCount,
					"state_variable_count":    parsed.StateVariableCount,
					"graph_summary":           parsed.GraphSummary,
					"recommended_timeframe":   parsed.RecommendedTimeframe,
					"watchbot_defaults":       parsed.WatchBotDefaults,
					"risk_defaults":           parsed.RiskDefaults,
					"execution_cost_defaults": parsed.ExecutionCostDefaults,
					"file":                    e.Name(),
				})
			}
		}
		sort.Slice(out, func(i, j int) bool {
			return asString(out[i]["id"]) < asString(out[j]["id"])
		})
		return c.JSON(fiber.Map{
			"success":   true,
			"data":      out,
			"total":     len(out),
			"templates": out,
		})
	})

	g.Get("/templates/:id", func(c *fiber.Ctx) error {
		path, err := templatePath(d, c.Params("id"))
		if err != nil {
			return errJSON(c, fiber.StatusNotFound, "전략 예시 파일을 찾을 수 없습니다. 목록을 새로고침해 주세요.")
		}
		f, err := os.Open(path)
		if err != nil {
			return errJSON(c, fiber.StatusInternalServerError, "전략 파일을 처리하지 못했습니다. 잠시 후 다시 시도해 주세요.")
		}
		defer f.Close()
		raw, err := readLimited(f, maxStrategyFileBytes)
		if err != nil {
			return errJSON(c, fiber.StatusInternalServerError, "전략 파일을 처리하지 못했습니다. 잠시 후 다시 시도해 주세요.")
		}
		parsed, err := parseStrategyFile(path)
		if err != nil {
			return errJSON(c, fiber.StatusInternalServerError, "전략 파일을 처리하지 못했습니다. 잠시 후 다시 시도해 주세요.")
		}
		return c.JSON(fiber.Map{
			"success": true,
			"data": fiber.Map{
				"id":                      c.Params("id"),
				"name":                    parsed.Name,
				"yaml":                    string(raw),
				"strategy_version":        parsed.StrategyVersion,
				"builder_mode":            parsed.BuilderMode,
				"param_group_count":       parsed.ParamGroupCount,
				"state_variable_count":    parsed.StateVariableCount,
				"graph_summary":           parsed.GraphSummary,
				"recommended_timeframe":   parsed.RecommendedTimeframe,
				"watchbot_defaults":       parsed.WatchBotDefaults,
				"risk_defaults":           parsed.RiskDefaults,
				"execution_cost_defaults": parsed.ExecutionCostDefaults,
			},
		})
	})

	g.Get("/templates/:id/download", func(c *fiber.Ctx) error {
		id := c.Params("id")
		path, err := templatePath(d, id)
		if err != nil {
			return errJSON(c, fiber.StatusNotFound, "전략 예시 파일을 찾을 수 없습니다. 목록을 새로고침해 주세요.")
		}
		raw, err := os.ReadFile(path)
		if os.IsNotExist(err) {
			return errJSON(c, fiber.StatusNotFound, "전략 예시 파일을 찾을 수 없습니다. 목록을 새로고침해 주세요.")
		}
		if err != nil {
			return errJSON(c, fiber.StatusInternalServerError, "전략 파일을 처리하지 못했습니다. 잠시 후 다시 시도해 주세요.")
		}
		c.Attachment(id + ".kis.yaml")
		c.Set(fiber.HeaderContentType, "application/x-yaml; charset=utf-8")
		return c.Send(raw)
	})
}

func templatePath(d *Deps, id string) (string, error) {
	if strings.ContainsAny(id, "/\\") {
		return "", fiber.NewError(fiber.StatusBadRequest, "파일을 찾을 수 없습니다. 목록에서 다시 선택해 주세요.")
	}
	if path := findTemplateFile(strategyTemplatesDirs(d), id+".kis.yaml"); path != "" {
		return path, nil
	}
	return "", fiber.NewError(fiber.StatusNotFound, "전략 예시 파일을 찾을 수 없습니다. 목록을 새로고침해 주세요.")
}

type rustValidationResponse struct {
	Status string `json:"status"`
	Report struct {
		Valid    bool     `json:"valid"`
		Errors   []string `json:"errors"`
		Warnings []string `json:"warnings"`
		Summary  struct {
			Name string `json:"name"`
		} `json:"summary"`
	} `json:"report"`
	Message string `json:"message"`
}

func importStrategyHandler(d *Deps) fiber.Handler {
	return func(c *fiber.Ctx) error {
		filename, content, err := readUploadedStrategyFile(c)
		if err != nil {
			return errJSON(c, fiber.StatusBadRequest, "전략 파일을 읽을 수 없습니다. 전략 파일(.yaml, .yml)을 선택해 주세요.")
		}
		_ = filename // Original upload name is never a storage path.
		parsed, err := parseStrategyYAMLString(content)
		if err != nil {
			return errJSON(c, 400, "전략 파일 내용을 확인해 주세요.")
		}
		var expected *string
		if c.FormValue("replace_existing") == "true" {
			value := c.FormValue("expected_sha256")
			if value == "" {
				return errJSON(c, 400, "전략을 다시 불러온 뒤 저장해 주세요.")
			}
			expected = &value
		} else if c.FormValue("expected_sha256") != "" {
			return errJSON(c, 400, "기존 전략 교체 여부를 확인해 주세요.")
		}
		saved, err := saveStrategy(d, parsed.Doc.Strategy.ID, content, expected)
		if err != nil {
			return sendStrategyStoreError(c, err)
		}
		parsed = saved.parsed

		return c.JSON(fiber.Map{
			"success": true,
			"data": fiber.Map{
				"id":            parsed.ResponseID,
				"storage_id":    parsed.StorageID,
				"source_sha256": saved.hash,
				"name":          parsed.Name,
				"category":      parsed.Category,
				"description":   parsed.Description,
				"yaml":          parsed.YAML,
				"definition":    parsed.Raw,
			},
			"message": "전략 파일을 불러왔습니다.",
		})
	}
}

func validateStrategyFileHandler(d *Deps) fiber.Handler {
	return func(c *fiber.Ctx) error {
		_, content, err := readUploadedStrategyFile(c)
		if err != nil {
			return errJSON(c, fiber.StatusBadRequest, "전략 파일을 읽을 수 없습니다. 전략 파일(.yaml, .yml)을 선택해 주세요.")
		}
		if mode := c.FormValue("validation_mode"); mode != "" {
			return explicitStrategyCheck(c, d, content, mode)
		}
		validation, err := validateYAMLWithRust(d, content)
		if err != nil {
			return errJSON(c, fiber.StatusBadGateway, "전략 파일 검사에 연결하지 못했습니다. 잠시 후 다시 시도해 주세요.")
		}
		id := "unknown"
		name := validation.Report.Summary.Name
		if parsed, parseErr := parseStrategyYAMLString(content); parseErr == nil {
			id = parsed.ResponseID
			if name == "" {
				name = parsed.Name
			}
		}
		if name == "" {
			name = id
		}
		errors := append([]string{}, validation.Report.Errors...)
		if validation.Status != "success" && validation.Message != "" && len(errors) == 0 {
			errors = append(errors, validation.Message)
		}
		return c.JSON(fiber.Map{
			"success": validation.Status == "success" && validation.Report.Valid,
			"data": fiber.Map{
				"id":       id,
				"name":     name,
				"valid":    validation.Status == "success" && validation.Report.Valid,
				"errors":   errors,
				"warnings": validation.Report.Warnings,
			},
		})
	}
}

func exportStrategyByIDHandler(d *Deps) fiber.Handler {
	return func(c *fiber.Ctx) error {
		id := c.Params("id")
		format := c.Query("format", "yaml")
		path, err := strategyPath(d, id)
		if err != nil {
			return errJSON(c, fiber.StatusNotFound, "전략 파일을 찾을 수 없습니다. 목록에서 다시 선택해 주세요.")
		}
		raw, err := os.ReadFile(path)
		if err != nil {
			return errJSON(c, fiber.StatusInternalServerError, "전략 파일을 처리하지 못했습니다. 잠시 후 다시 시도해 주세요.")
		}
		return sendExportedStrategy(c, d, id, raw, format)
	}
}

func exportStrategyContentHandler(d *Deps) fiber.Handler {
	return func(c *fiber.Ctx) error {
		var body struct {
			YAMLContent string `json:"yaml_content"`
			Filename    string `json:"filename"`
			Format      string `json:"format"`
		}
		if err := c.BodyParser(&body); err != nil {
			return errJSON(c, fiber.StatusBadRequest, "내보낼 전략 정보를 읽을 수 없습니다. 전략을 다시 선택해 주세요.")
		}
		if strings.TrimSpace(body.YAMLContent) == "" {
			return errJSON(c, fiber.StatusBadRequest, "전략 파일 내용이 비어 있습니다. 전략을 선택하거나 파일을 다시 올려 주세요.")
		}
		filename := strings.TrimSpace(body.Filename)
		if filename == "" {
			filename = "strategy"
		}
		format := strings.TrimSpace(body.Format)
		if format == "" {
			format = "yaml"
		}
		return sendExportedStrategy(c, d, filename, []byte(body.YAMLContent), format)
	}
}

func sendExportedStrategy(c *fiber.Ctx, d *Deps, id string, raw []byte, format string) error {
	switch format {
	case "yaml":
		c.Set(fiber.HeaderContentType, "application/x-yaml")
		return c.Send(raw)
	default:
		return errJSON(c, fiber.StatusBadRequest, "선택한 파일 형식은 지원하지 않습니다. 전략 설정 파일로 내보내 주세요.")
	}
}

func readUploadedStrategyFile(c *fiber.Ctx) (string, string, error) {
	file, err := c.FormFile("file")
	if err != nil {
		return "", "", fmt.Errorf("file required: %w", err)
	}
	if !strings.HasSuffix(file.Filename, ".yaml") && !strings.HasSuffix(file.Filename, ".yml") {
		return "", "", fmt.Errorf("only .yaml/.yml files allowed")
	}
	src, err := file.Open()
	if err != nil {
		return "", "", err
	}
	defer src.Close()
	body, err := readLimited(src, maxStrategyFileBytes)
	if err != nil {
		return "", "", err
	}
	return file.Filename, string(body), nil
}

func parseStrategyYAMLString(content string) (parsedStrategyFile, error) {
	// Parse in-memory. Previously the content was round-tripped through a
	// "strategy-*.kis.yaml" temp file solely to reuse parseStrategyFile; the
	// random temp basename only mattered as the StorageID/Name fallback when
	// strategy.id was absent. A fixed synthetic name keeps that fallback
	// deterministic ("strategy") instead of a random temp suffix.
	return parseStrategyBytes([]byte(content), "strategy.kis.yaml")
}

func validateYAMLWithRust(d *Deps, yamlContent string) (rustValidationResponse, error) {
	if d.RustEngine == "" {
		return rustValidationResponse{}, fmt.Errorf("upstream not configured")
	}
	payload, err := json.Marshal(fiber.Map{"yaml": yamlContent})
	if err != nil {
		return rustValidationResponse{}, err
	}
	req, err := http.NewRequestWithContext(
		context.Background(),
		http.MethodPost,
		strings.TrimRight(d.RustEngine, "/")+"/api/strategy/validate",
		bytes.NewReader(payload),
	)
	if err != nil {
		return rustValidationResponse{}, err
	}
	req.Header.Set(fiber.HeaderContentType, fiber.MIMEApplicationJSON)

	resp, err := httpClientFactory(15 * time.Second).Do(req)
	if err != nil {
		return rustValidationResponse{}, err
	}
	defer resp.Body.Close()

	body, err := readLimited(resp.Body, maxValidationResponseBytes)
	if err != nil {
		return rustValidationResponse{}, err
	}
	var decoded rustValidationResponse
	if err := json.Unmarshal(body, &decoded); err != nil {
		return rustValidationResponse{}, fmt.Errorf("validate decode failed: %w", err)
	}
	if resp.StatusCode < http.StatusOK || resp.StatusCode >= http.StatusMultipleChoices {
		if decoded.Message != "" {
			return rustValidationResponse{}, errors.New(decoded.Message)
		}
		return rustValidationResponse{}, fmt.Errorf("validate returned %s", resp.Status)
	}
	return decoded, nil
}
