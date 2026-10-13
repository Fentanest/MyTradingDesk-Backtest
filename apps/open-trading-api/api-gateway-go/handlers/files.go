package handlers

import (
	"bytes"
	"encoding/json"
	"fmt"
	"io"
	"net/http"
	"os"
	"path/filepath"
	"sort"
	"strings"

	"github.com/gofiber/fiber/v2"
)

// RegisterFiles wires /api/files/* endpoints (.kis.yaml import/export/templates).
func RegisterFiles(g fiber.Router, d *Deps) {
	dir := strategiesDir(d)

	g.Post("/import", importStrategyHandler(d, dir))
	g.Post("/validate", validateStrategyFileHandler(d))

	// Export by strategy id
	g.Get("/export/:id", exportStrategyByIDHandler(d))
	g.Post("/export/:id", exportStrategyByIDHandler(d))
	g.Post("/export", exportStrategyContentHandler(d))

	// Templates listing
	g.Get("/templates", func(c *fiber.Ctx) error {
		out := make([]fiber.Map, 0)
		seen := map[string]struct{}{}
		for _, templatesDir := range strategyTemplatesDirs(d) {
			entries, err := os.ReadDir(templatesDir)
			if err != nil {
				if os.IsNotExist(err) {
					continue
				}
				return errJSON(c, fiber.StatusInternalServerError, err.Error())
			}
			for _, e := range entries {
				if e.IsDir() || !strings.HasSuffix(e.Name(), ".kis.yaml") {
					continue
				}
				id := strings.TrimSuffix(e.Name(), ".kis.yaml")
				if _, ok := seen[id]; ok {
					continue
				}
				seen[id] = struct{}{}
				path := filepath.Join(templatesDir, e.Name())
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
			return errJSON(c, fiber.StatusNotFound, "template not found")
		}
		f, err := os.Open(path)
		if err != nil {
			return errJSON(c, fiber.StatusInternalServerError, err.Error())
		}
		defer f.Close()
		raw, _ := io.ReadAll(f)
		parsed, err := parseStrategyFile(path)
		if err != nil {
			return errJSON(c, fiber.StatusInternalServerError, err.Error())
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
			return errJSON(c, fiber.StatusNotFound, "template not found")
		}
		return c.Download(path, id+".kis.yaml")
	})
}

func templatePath(d *Deps, id string) (string, error) {
	if strings.ContainsAny(id, "/\\") {
		return "", fiber.NewError(fiber.StatusBadRequest, "invalid id")
	}
	for _, dir := range strategyTemplatesDirs(d) {
		path := filepath.Join(dir, id+".kis.yaml")
		if _, err := os.Stat(path); err == nil {
			return path, nil
		}
	}
	return "", fiber.NewError(fiber.StatusNotFound, "template not found")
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

func importStrategyHandler(d *Deps, dir string) fiber.Handler {
	return func(c *fiber.Ctx) error {
		filename, content, err := readUploadedStrategyFile(c)
		if err != nil {
			return errJSON(c, fiber.StatusBadRequest, err.Error())
		}
		validation, err := validateYAMLWithRust(d, content)
		if err != nil {
			return errJSON(c, fiber.StatusBadGateway, err.Error())
		}
		if validation.Status != "success" || !validation.Report.Valid {
			errors := append([]string{}, validation.Report.Errors...)
			if validation.Status != "success" && validation.Message != "" && len(errors) == 0 {
				errors = append(errors, validation.Message)
			}
			return c.Status(fiber.StatusBadRequest).JSON(fiber.Map{
				"success": false,
				"data": fiber.Map{
					"valid":  false,
					"errors": errors,
				},
				"message": strings.Join(errors, ", "),
			})
		}
		if err := os.MkdirAll(dir, 0o755); err != nil {
			return errJSON(c, fiber.StatusInternalServerError, err.Error())
		}

		tmpFile, err := os.CreateTemp(dir, "import-*.kis.yaml")
		if err != nil {
			return errJSON(c, fiber.StatusInternalServerError, err.Error())
		}
		tmpPath := tmpFile.Name()
		if _, err := tmpFile.WriteString(content); err != nil {
			tmpFile.Close()
			_ = os.Remove(tmpPath)
			return errJSON(c, fiber.StatusInternalServerError, err.Error())
		}
		tmpFile.Close()

		parsed, err := parseStrategyFile(tmpPath)
		if err != nil {
			_ = os.Remove(tmpPath)
			return errJSON(c, fiber.StatusBadRequest, "invalid strategy file: "+err.Error())
		}
		targetName := parsed.StorageID + ".kis.yaml"
		if strings.TrimSpace(parsed.StorageID) == "" {
			targetName = strings.TrimSuffix(filename, filepath.Ext(filename)) + ".kis.yaml"
		}
		targetPath := filepath.Join(dir, targetName)
		if err := os.Rename(tmpPath, targetPath); err != nil {
			_ = os.Remove(tmpPath)
			return errJSON(c, fiber.StatusInternalServerError, err.Error())
		}
		parsed.Path = filepath.Base(targetPath)

		return c.JSON(fiber.Map{
			"success": true,
			"data": fiber.Map{
				"id":          parsed.ResponseID,
				"storage_id":  parsed.StorageID,
				"name":        parsed.Name,
				"category":    parsed.Category,
				"description": parsed.Description,
				"yaml":        parsed.YAML,
				"definition":  parsed.Raw,
			},
			"message": "전략 Import 성공",
		})
	}
}

func validateStrategyFileHandler(d *Deps) fiber.Handler {
	return func(c *fiber.Ctx) error {
		_, content, err := readUploadedStrategyFile(c)
		if err != nil {
			return errJSON(c, fiber.StatusBadRequest, err.Error())
		}
		validation, err := validateYAMLWithRust(d, content)
		if err != nil {
			return errJSON(c, fiber.StatusBadGateway, err.Error())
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
			return errJSON(c, fiber.StatusNotFound, err.Error())
		}
		raw, err := os.ReadFile(path)
		if err != nil {
			return errJSON(c, fiber.StatusInternalServerError, err.Error())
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
			return errJSON(c, fiber.StatusBadRequest, "invalid export payload")
		}
		if strings.TrimSpace(body.YAMLContent) == "" {
			return errJSON(c, fiber.StatusBadRequest, "yaml_content required")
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
		return errJSON(c, fiber.StatusBadRequest, "unsupported export format; use yaml")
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
	body, err := io.ReadAll(src)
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
	req, err := http.NewRequest(
		http.MethodPost,
		strings.TrimRight(d.RustEngine, "/")+"/api/strategy/validate",
		bytes.NewReader(payload),
	)
	if err != nil {
		return rustValidationResponse{}, err
	}
	req.Header.Set(fiber.HeaderContentType, fiber.MIMEApplicationJSON)

	resp, err := http.DefaultClient.Do(req)
	if err != nil {
		return rustValidationResponse{}, err
	}
	defer resp.Body.Close()

	body, err := io.ReadAll(resp.Body)
	if err != nil {
		return rustValidationResponse{}, err
	}
	var decoded rustValidationResponse
	if err := json.Unmarshal(body, &decoded); err != nil {
		return rustValidationResponse{}, fmt.Errorf("validate decode failed: %w", err)
	}
	if resp.StatusCode < http.StatusOK || resp.StatusCode >= http.StatusMultipleChoices {
		if decoded.Message != "" {
			return rustValidationResponse{}, fmt.Errorf(decoded.Message)
		}
		return rustValidationResponse{}, fmt.Errorf("validate returned %s", resp.Status)
	}
	return decoded, nil
}
