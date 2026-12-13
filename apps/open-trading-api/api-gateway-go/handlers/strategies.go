// Package handlers exposes the API Gateway domain handlers.
//
// Track D keeps empty-DataRoot strategy defaults inside the exact shared and
// backtester mounts. The former private /app/data/{strategies,templates}
// fallbacks were rejected because they silently bypass shared ownership.
package handlers

import (
	"bytes"
	"encoding/json"
	"fmt"
	"log"
	"net/http"
	"os"
	"path/filepath"
	"sort"
	"strings"
	"sync"
	"syscall"
	"time"

	"github.com/gofiber/fiber/v2"
	"gopkg.in/yaml.v3"
)

// signalPreviewTimeout bounds one chart signal preview replay on the Rust engine.
const signalPreviewTimeout = 60 * time.Second

// RegisterStrategySignalPreview wires POST /api/strategy/signal-preview (BT #83-A):
// chart indicator and entry/exit signal preview computed by the Rust graph runtime.
func RegisterStrategySignalPreview(api fiber.Router, d *Deps) {
	api.Post("/strategy/signal-preview", func(c *fiber.Ctx) error {
		return forwardWithTimeout(c, d.RustEngine, fiber.MethodPost, "/api/strategy/signal-preview", "", signalPreviewTimeout)
	})
}

// RegisterStrategies wires /api/strategies/* endpoints.
// Strategy definitions live as .kis.yaml files under DataRoot/shared/strategies.
func RegisterStrategies(g fiber.Router, d *Deps) {
	g.Get("/", listStrategies(d))
	g.Get("", listStrategies(d))

	g.Get("/categories", func(c *fiber.Ctx) error {
		items, _ := listAll(d)
		categories := strategyCategoryList(items)
		legacy := make([]string, 0, len(categories))
		for _, item := range categories {
			legacy = append(legacy, asString(item["id"]))
		}
		return c.JSON(fiber.Map{
			"success":    true,
			"data":       categories,
			"categories": legacy,
		})
	})

	g.Get("/custom", func(c *fiber.Ctx) error {
		items, _ := listAll(d)
		out := make([]strategyMeta, 0)
		for _, it := range items {
			if isCustomStrategyID(it.ID) {
				out = append(out, it)
			}
		}
		return c.JSON(fiber.Map{"strategies": out})
	})

	g.Get("/indicators", func(c *fiber.Ctx) error {
		return c.JSON(fiber.Map{
			"indicators": []fiber.Map{
				{"name": "ma", "label": "이동평균", "params": []string{"period"}},
				{"name": "ema", "label": "지수이동평균", "params": []string{"period"}},
				{"name": "rsi", "label": "RSI", "params": []string{"period"}},
				{"name": "macd", "label": "MACD", "params": []string{"fast", "slow", "signal"}},
				{"name": "bb_upper", "label": "볼린저 상단", "params": []string{"period", "std"}},
				{"name": "bb_lower", "label": "볼린저 하단", "params": []string{"period", "std"}},
				{"name": "atr", "label": "ATR", "params": []string{"period"}},
				{"name": "adx", "label": "ADX", "params": []string{"period"}},
				{"name": "stoch_k", "label": "스토캐스틱 %K", "params": []string{"period"}},
			},
			"variables": []string{"close", "open", "high", "low", "volume", "change"},
			"operators": fiber.Map{
				"comparison": []string{">", "<", ">=", "<=", "=="},
				"crossover":  []string{"crosses_above", "crosses_below"},
				"logical":    []string{"AND", "OR"},
			},
		})
	})

	// 빌더 → 코드 미리보기/빌드/저장 도 Rust 엔진으로 위임 (DSL 파서는 Rust에 위치).
	g.Post("/build", buildStrategyHandler(d))
	g.Post("/preview", func(c *fiber.Ctx) error {
		return proxyToRust(c, d, fiber.MethodPost, "/api/strategy/preview")
	})

	g.Get("/:id", func(c *fiber.Ctx) error {
		id := c.Params("id")
		path, err := strategyPath(d, id)
		if err != nil {
			log.Printf("strategy request failed: %v", err)
			return errJSON(c, fiber.StatusNotFound, "전략 파일을 찾을 수 없습니다. 전략 목록을 새로고침한 뒤 다시 선택해 주세요.")
		}
		f, err := os.Open(path)
		if err != nil {
			log.Printf("strategy request failed: %v", err)
			return errJSON(c, fiber.StatusNotFound, "전략 파일을 찾을 수 없습니다. 전략 목록을 새로고침한 뒤 다시 선택해 주세요.")
		}
		defer f.Close()
		raw, err := readLimited(f, maxStrategyFileBytes)
		if err != nil {
			log.Printf("strategy request failed: %v", err)
			return errJSON(c, fiber.StatusInternalServerError, "전략 파일을 읽을 수 없습니다. 파일 내용을 확인한 뒤 다시 시도해 주세요.")
		}

		var doc map[string]any
		if err := yaml.Unmarshal(raw, &doc); err != nil {
			log.Printf("strategy request failed: %v", err)
			return errJSON(c, fiber.StatusInternalServerError, "전략 파일을 읽을 수 없습니다. 파일 내용을 확인한 뒤 다시 시도해 주세요.")
		}
		parsed, err := parseStrategyFile(path)
		if err != nil {
			log.Printf("strategy request failed: %v", err)
			return errJSON(c, fiber.StatusInternalServerError, "전략 파일을 읽을 수 없습니다. 파일 내용을 확인한 뒤 다시 시도해 주세요.")
		}
		doc["success"] = true
		doc["data"] = fiber.Map{
			"id":                   parsed.ResponseID,
			"storage_id":           parsed.StorageID,
			"name":                 parsed.Name,
			"description":          parsed.Description,
			"category":             parsed.Category,
			"params":               parsed.Params,
			"strategy_version":     parsed.StrategyVersion,
			"builder_mode":         parsed.BuilderMode,
			"param_group_count":    parsed.ParamGroupCount,
			"state_variable_count": parsed.StateVariableCount,
			"graph_summary":        parsed.GraphSummary,
			"indicators":           parsed.Doc.Strategy.Indicators,
			"entry":                parsed.Doc.Strategy.Entry,
			"exit":                 parsed.Doc.Strategy.Exit,
			"risk_management":      parsed.Doc.Risk,
			"definition":           parsed.Raw,
		}
		return c.JSON(doc)
	})

	g.Put("/:id/yaml", putStrategyYAML(d))
	registerStrategyHistory(g, d)

	g.Get("/:id/yaml", func(c *fiber.Ctx) error {
		id := c.Params("id")
		path, err := strategyPath(d, id)
		if err != nil {
			log.Printf("strategy request failed: %v", err)
			return errJSON(c, fiber.StatusNotFound, "전략 파일을 찾을 수 없습니다. 전략 목록을 새로고침한 뒤 다시 선택해 주세요.")
		}
		raw, err := os.ReadFile(path)
		if err != nil {
			log.Printf("strategy request failed: %v", err)
			return errJSON(c, fiber.StatusNotFound, "전략 파일을 찾을 수 없습니다. 전략 목록을 새로고침한 뒤 다시 선택해 주세요.")
		}
		parsed, err := parseStrategyBytes(raw, path)
		if err != nil {
			log.Printf("strategy request failed: %v", err)
			return errJSON(c, fiber.StatusInternalServerError, "전략 파일을 읽을 수 없습니다. 파일 내용을 확인한 뒤 다시 시도해 주세요.")
		}
		return c.JSON(fiber.Map{
			"success": true,
			"data": fiber.Map{
				"id":                   parsed.ResponseID,
				"storage_id":           parsed.StorageID,
				"name":                 parsed.Name,
				"yaml":                 string(raw),
				"source_sha256":        strategySHA(string(raw)),
				"readonly":             strategyYAMLReadonly(d, path),
				"template":             strategyYAMLReadonly(d, path),
				"strategy_version":     parsed.StrategyVersion,
				"builder_mode":         parsed.BuilderMode,
				"param_group_count":    parsed.ParamGroupCount,
				"state_variable_count": parsed.StateVariableCount,
				"graph_summary":        parsed.GraphSummary,
			},
		})
	})

	g.Get("/:id/lean-params", func(c *fiber.Ctx) error {
		id := c.Params("id")
		path, err := strategyPath(d, id)
		if err != nil {
			log.Printf("strategy request failed: %v", err)
			return errJSON(c, fiber.StatusNotFound, "전략 파일을 찾을 수 없습니다. 전략 목록을 새로고침한 뒤 다시 선택해 주세요.")
		}
		parsed, err := parseStrategyFile(path)
		if err != nil {
			log.Printf("strategy request failed: %v", err)
			return errJSON(c, fiber.StatusInternalServerError, "전략 파일을 읽을 수 없습니다. 파일 내용을 확인한 뒤 다시 시도해 주세요.")
		}
		params := fiber.Map{}
		for _, param := range parsed.Params {
			params[param.Name] = fiber.Map{
				"default": param.Default,
				"min":     param.Min,
				"max":     param.Max,
				"step":    param.Step,
				"label":   param.Label,
			}
		}
		return c.JSON(fiber.Map{
			"success": true,
			"data": fiber.Map{
				"id":                   parsed.ResponseID,
				"storage_id":           parsed.StorageID,
				"name":                 parsed.Name,
				"category":             parsed.Category,
				"params":               params,
				"strategy_version":     parsed.StrategyVersion,
				"builder_mode":         parsed.BuilderMode,
				"param_group_count":    parsed.ParamGroupCount,
				"state_variable_count": parsed.StateVariableCount,
				"graph_summary":        parsed.GraphSummary,
				"risk_management":      parsed.Doc.Risk,
			},
		})
	})
}

type strategyMeta struct {
	ID                    string                         `json:"id"`
	StorageID             string                         `json:"storage_id,omitempty"`
	Name                  string                         `json:"name"`
	Description           string                         `json:"description,omitempty"`
	Category              string                         `json:"category,omitempty"`
	Params                []strategyParam                `json:"params"`
	StrategyVersion       int                            `json:"strategy_version,omitempty"`
	BuilderMode           string                         `json:"builder_mode,omitempty"`
	ParamGroupCount       int                            `json:"param_group_count,omitempty"`
	StateVariableCount    int                            `json:"state_variable_count,omitempty"`
	GraphSummary          *strategyGraphSummary          `json:"graph_summary,omitempty"`
	RecommendedTimeframe  string                         `json:"recommended_timeframe,omitempty"`
	WatchBotDefaults      *strategyWatchBotDefaults      `json:"watchbot_defaults,omitempty"`
	RiskDefaults          *strategyRiskDefaults          `json:"risk_defaults,omitempty"`
	ExecutionCostDefaults *strategyExecutionCostDefaults `json:"execution_cost_defaults,omitempty"`
	Path                  string                         `json:"path,omitempty"`
}

type strategyParamOption struct {
	Value any    `yaml:"value" json:"value"`
	Label string `yaml:"label" json:"label,omitempty"`
}

type strategyParam struct {
	Name        string  `json:"name"`
	Label       string  `json:"label"`
	Description string  `json:"description,omitempty"`
	Type        string  `json:"type,omitempty"`
	Min         float64 `json:"min"`
	Max         float64 `json:"max"`
	// Default is `any` so non-numeric params (e.g. select: "sma"/"ema") survive
	// the round trip; numeric params still serialize as numbers.
	Default any                   `json:"default"`
	Step    float64               `json:"step"`
	Options []strategyParamOption `json:"options,omitempty"`
}

type strategyParamDef struct {
	Default     any                   `yaml:"default"`
	Min         float64               `yaml:"min"`
	Max         float64               `yaml:"max"`
	Step        float64               `yaml:"step"`
	Type        string                `yaml:"type"`
	Label       string                `yaml:"label"`
	Description string                `yaml:"description"`
	Options     []strategyParamOption `yaml:"options"`
}

func strategiesDir(d *Deps) string {
	if d.DataRoot == "" {
		return "/app/data/shared/strategies"
	}
	return filepath.Join(d.DataRoot, "shared", "strategies")
}

func strategyTemplatesDirs(d *Deps) []string {
	dirs := []string{}
	if d.DataRoot == "" {
		dirs = append(dirs, "/app/data/backtester/templates")
	} else {
		dirs = append(dirs, filepath.Join(d.DataRoot, "backtester", "templates"))
	}
	imageDir := os.Getenv("DEFAULT_TEMPLATES_DIR")
	if imageDir == "" {
		imageDir = "/opt/mytradingdesk/default-templates"
	}
	dirs = append(dirs, imageDir)
	dirs = append(dirs, "backtester/templates")
	dirs = append(dirs, "../backtester/templates")
	return dirs
}

// templateFile resolves one entry. The first two directories are the runtime
// volume and the image. Other directories are existing source-tree fallbacks.
func templateFile(dirs []string, dir, name string) string {
	if strings.HasPrefix(name, ".default-templates-staged.") {
		return ""
	}
	path := filepath.Join(dir, name)
	info, err := os.Stat(path)
	if err != nil || !info.Mode().IsRegular() {
		return ""
	}
	if len(dirs) < 2 || dir != dirs[0] {
		return path
	}

	imagePath := filepath.Join(dirs[1], name)
	disk, diskInfo := readRegularTemplateFile(path)
	image, imageInfo := readRegularTemplateFile(imagePath)
	if diskInfo == nil || imageInfo == nil || bytes.Equal(disk, image) {
		return path
	}

	diskSHA := strategySHA(string(disk))
	pending := filepath.Join(dir, ".default-templates-pending.sha256")
	if data, _ := readRegularTemplateFile(pending); data != nil {
		if record, exists := templateManifestRow(data, name); exists {
			fields := strings.Fields(record)
			identity, previousIdentity := templateFileIdentities(diskInfo)
			if (len(fields) != 3 && len(fields) != 4) || identity == "" {
				return path
			}
			if identity == fields[2] && diskSHA == fields[0] {
				return imagePath
			}
			if previousIdentity != fields[1] || len(fields) != 4 ||
				!templateStagingWitnessMatches(dir, name, fields[3], fields[2], fields[0]) {
				return path
			}
		}
	} else if _, err := os.Lstat(pending); !os.IsNotExist(err) {
		return path
	}

	managed := filepath.Join(dir, ".default-templates-managed.sha256")
	if data, _ := readRegularTemplateFile(managed); data != nil {
		if hash, exists := templateManifestRow(data, name); exists {
			if hash == diskSHA {
				return imagePath
			}
			return path
		}
	} else if _, err := os.Lstat(managed); !os.IsNotExist(err) {
		// An unreadable or invalid manifest cannot authorize migration.
		return path
	}

	legacy := os.Getenv("DEFAULT_TEMPLATES_LEGACY_MANIFEST")
	if legacy == "" {
		legacy = "/opt/mytradingdesk/default-templates-legacy.sha256"
	}
	if data, _ := readRegularTemplateFile(legacy); data != nil {
		row := diskSHA + "  " + name
		for _, line := range strings.Split(string(data), "\n") {
			if line == row {
				return imagePath
			}
		}
	}
	return path
}

func templateStagingWitnessMatches(dir, name, stagedBase, identity, sha string) bool {
	prefix := ".default-templates-staged." + name + "."
	if !strings.HasPrefix(stagedBase, prefix) || len(stagedBase) == len(prefix) ||
		strings.ContainsAny(stagedBase, "/\\ \t\r\n\v\f") || strings.HasSuffix(stagedBase, ".kis.yaml") {
		return false
	}
	data, info := readRegularTemplateFile(filepath.Join(dir, stagedBase))
	if info == nil {
		return false
	}
	actual, _ := templateFileIdentities(info)
	return actual == identity && strategySHA(string(data)) == sha
}

func templateFileIdentities(info os.FileInfo) (current, previous string) {
	if stat, ok := info.Sys().(*syscall.Stat_t); ok {
		current = fmt.Sprintf("%d:%d:%d", stat.Ino, info.Size(), info.ModTime().Unix())
		previous = fmt.Sprintf("%s:%d", current, stat.Nlink)
	}
	return current, previous
}

func templateManifestRow(data []byte, name string) (string, bool) {
	for _, line := range strings.Split(string(data), "\n") {
		value, filename, found := strings.Cut(line, "  ")
		if found && filename == name {
			return value, true
		}
	}
	return "", false
}

func readRegularTemplateFile(path string) ([]byte, os.FileInfo) {
	expected, err := os.Lstat(path)
	if err != nil || !expected.Mode().IsRegular() {
		return nil, nil
	}
	file, err := os.Open(path)
	if err != nil {
		return nil, nil
	}
	defer file.Close()
	info, err := file.Stat()
	if err != nil || !os.SameFile(expected, info) {
		return nil, nil
	}
	data, err := readLimited(file, maxStrategyFileBytes)
	if err != nil {
		return nil, nil
	}
	return data, info
}

func findTemplateFile(dirs []string, name string) string {
	for _, dir := range dirs {
		if path := templateFile(dirs, dir, name); path != "" {
			return path
		}
	}
	return ""
}

func listStrategies(d *Deps) fiber.Handler {
	return func(c *fiber.Ctx) error {
		items, err := listAll(d)
		if err != nil {
			log.Printf("strategy request failed: %v", err)
			return errJSON(c, fiber.StatusInternalServerError, "전략 목록을 불러오지 못했습니다. 잠시 후 다시 시도하고, 계속 실패하면 전략 저장 폴더의 읽기 권한을 확인해 주세요.")
		}
		cat := c.Query("category")
		if cat != "" {
			out := items[:0]
			for _, it := range items {
				if it.Category == cat {
					out = append(out, it)
				}
			}
			items = out
		}
		return c.JSON(fiber.Map{"strategies": items})
	}
}

func listAll(d *Deps) ([]strategyMeta, error) {
	return listAllFromDir(strategiesDir(d), strategyTemplatesDirs(d))
}

// strategyMetaCache memoizes readStrategyMeta results keyed by file path so
// listAll does not re-read/re-unmarshal every strategy file on each request.
// An entry is reused only while mtime AND size are unchanged; entries for
// files no longer seen during a scan are dropped. Cached strategyMeta values
// (and their inner pointers/slices) are treated as read-only by all callers.
type strategyMetaCacheEntry struct {
	modTime time.Time
	size    int64
	meta    strategyMeta
	ok      bool
}

var (
	strategyMetaCacheMu sync.Mutex
	strategyMetaCache   = map[string]strategyMetaCacheEntry{}
)

// cachedStrategyMetaLocked returns readStrategyMeta(path), served from
// strategyMetaCache when the file is unchanged (same mtime and size).
// Caller must hold strategyMetaCacheMu. live collects paths that still exist,
// for pruning deleted files after the scan.
func cachedStrategyMetaLocked(path string, live map[string]struct{}) (strategyMeta, bool) {
	info, err := os.Stat(path)
	if err != nil {
		// Cannot stat: bypass the cache and parse directly, matching the
		// uncached behavior (parseStrategyFile will surface the same failure).
		return readStrategyMeta(path)
	}
	live[path] = struct{}{}
	if entry, hit := strategyMetaCache[path]; hit &&
		entry.modTime.Equal(info.ModTime()) && entry.size == info.Size() {
		return entry.meta, entry.ok
	}
	meta, ok := readStrategyMeta(path)
	strategyMetaCache[path] = strategyMetaCacheEntry{
		modTime: info.ModTime(),
		size:    info.Size(),
		meta:    meta,
		ok:      ok,
	}
	return meta, ok
}

func listAllFromDir(primary string, extra []string) ([]strategyMeta, error) {
	if err := os.MkdirAll(primary, 0o755); err != nil {
		return nil, err
	}

	strategyMetaCacheMu.Lock()
	defer strategyMetaCacheMu.Unlock()

	live := map[string]struct{}{}
	seen := map[string]struct{}{}
	seenTemplates := map[string]struct{}{}
	out := make([]strategyMeta, 0)
	for i, dir := range append([]string{primary}, extra...) {
		entries, err := os.ReadDir(dir)
		if err != nil {
			if os.IsNotExist(err) {
				continue
			}
			if dir == primary {
				return nil, err
			}
			continue
		}
		for _, e := range entries {
			if e.IsDir() || !strings.HasSuffix(e.Name(), ".kis.yaml") {
				continue
			}
			path := filepath.Join(dir, e.Name())
			if i > 0 {
				if _, exists := seenTemplates[e.Name()]; exists {
					continue
				}
				path = templateFile(extra, dir, e.Name())
				if path == "" {
					continue
				}
				seenTemplates[e.Name()] = struct{}{}
			}
			meta, ok := cachedStrategyMetaLocked(path, live)
			if !ok {
				continue
			}
			if _, exists := seen[meta.ID]; exists {
				continue
			}
			seen[meta.ID] = struct{}{}
			out = append(out, meta)
		}
	}

	// Drop cache entries for files that no longer exist in the scanned dirs.
	for path := range strategyMetaCache {
		if _, ok := live[path]; !ok {
			delete(strategyMetaCache, path)
		}
	}

	sort.Slice(out, func(i, j int) bool { return out[i].ID < out[j].ID })
	return out, nil
}

func readStrategyMeta(path string) (strategyMeta, bool) {
	parsed, err := parseStrategyFile(path)
	if err != nil {
		return strategyMeta{}, false
	}
	return strategyMeta{
		ID:                    parsed.ResponseID,
		StorageID:             parsed.StorageID,
		Name:                  parsed.Name,
		Description:           parsed.Description,
		Category:              parsed.Category,
		Params:                parsed.Params,
		StrategyVersion:       parsed.StrategyVersion,
		BuilderMode:           parsed.BuilderMode,
		ParamGroupCount:       parsed.ParamGroupCount,
		StateVariableCount:    parsed.StateVariableCount,
		GraphSummary:          parsed.GraphSummary,
		RecommendedTimeframe:  parsed.RecommendedTimeframe,
		WatchBotDefaults:      parsed.WatchBotDefaults,
		RiskDefaults:          parsed.RiskDefaults,
		ExecutionCostDefaults: parsed.ExecutionCostDefaults,
		Path:                  filepath.Base(path),
	}, true
}

func normalizeStrategyParams(src map[string]strategyParamDef) []strategyParam {
	if len(src) == 0 {
		return []strategyParam{}
	}
	out := make([]strategyParam, 0, len(src))
	for name, def := range src {
		label := strings.TrimSpace(def.Label)
		if label == "" {
			label = strings.TrimSpace(def.Description)
		}
		if label == "" {
			label = name
		}
		step := def.Step
		if step == 0 {
			if strings.EqualFold(def.Type, "float") {
				step = 0.1
			} else {
				step = 1
			}
		}
		out = append(out, strategyParam{
			Name:        name,
			Label:       label,
			Description: strings.TrimSpace(def.Description),
			Type:        strings.TrimSpace(def.Type),
			Min:         def.Min,
			Max:         def.Max,
			Default:     def.Default,
			Step:        step,
			Options:     def.Options,
		})
	}
	sort.Slice(out, func(i, j int) bool { return out[i].Name < out[j].Name })
	return out
}

func strategyPath(d *Deps, id string) (string, error) {
	if strings.ContainsAny(id, "/\\") {
		return "", fiber.NewError(fiber.StatusBadRequest, "invalid id")
	}
	dirs := strategyTemplatesDirs(d)
	for _, strategyID := range strategyStorageIDs(id) {
		for _, suffix := range []string{".kis.yaml", ".yaml"} {
			path := filepath.Join(strategiesDir(d), strategyID+suffix)
			if _, err := os.Stat(path); err == nil {
				return path, nil
			}
		}
		if path := findTemplateFile(dirs, strategyID+".kis.yaml"); path != "" {
			return path, nil
		}
	}
	// Fallback: search by metadata.id.
	items, _ := listAll(d)
	for _, it := range items {
		if it.ID == id {
			path := filepath.Join(strategiesDir(d), it.Path)
			if _, err := os.Stat(path); err == nil {
				return path, nil
			}
			if path := findTemplateFile(dirs, it.Path); path != "" {
				return path, nil
			}
		}
	}
	return "", fiber.NewError(fiber.StatusNotFound, "strategy not found: "+id)
}

func buildStrategyHandler(d *Deps) fiber.Handler {
	return func(c *fiber.Ctx) error {
		if d.RustEngine == "" {
			log.Print("strategy build upstream not configured")
			return errJSON(c, fiber.StatusBadGateway, "전략 생성 서비스에 연결할 수 없습니다. 운영자 런북에 따라 코어 엔진 연결 설정을 확인해 주세요.")
		}
		req, err := http.NewRequestWithContext(
			c.UserContext(),
			http.MethodPost,
			strings.TrimRight(d.RustEngine, "/")+"/api/strategy/build",
			bytes.NewReader(c.Body()),
		)
		if err != nil {
			log.Printf("strategy request failed: %v", err)
			return errJSON(c, fiber.StatusBadGateway, "전략을 생성하지 못했습니다. 잠시 후 다시 시도하고, 계속 실패하면 운영자 런북에 따라 코어 엔진 연결 상태를 점검해 주세요.")
		}
		req.Header.Set(fiber.HeaderContentType, fiber.MIMEApplicationJSON)

		resp, err := httpClientFactory(30 * time.Second).Do(req)
		if err != nil {
			log.Printf("strategy request failed: %v", err)
			return errJSON(c, fiber.StatusBadGateway, "전략을 생성하지 못했습니다. 잠시 후 다시 시도하고, 계속 실패하면 운영자 런북에 따라 코어 엔진 연결 상태를 점검해 주세요.")
		}
		defer resp.Body.Close()

		body, err := readLimited(resp.Body, maxStrategyBuildResponseBytes)
		if err != nil {
			log.Printf("strategy request failed: %v", err)
			return errJSON(c, fiber.StatusBadGateway, "전략을 생성하지 못했습니다. 잠시 후 다시 시도하고, 계속 실패하면 운영자 런북에 따라 코어 엔진 연결 상태를 점검해 주세요.")
		}

		var payload map[string]any
		if err := json.Unmarshal(body, &payload); err != nil {
			log.Printf("strategy build response decode failed: %v", err)
			return errJSON(c, fiber.StatusBadGateway, "전략 생성 결과를 읽을 수 없습니다. 잠시 후 다시 시도해 주세요.")
		}
		if resp.StatusCode < http.StatusOK || resp.StatusCode >= http.StatusMultipleChoices {
			return c.Status(resp.StatusCode).JSON(payload)
		}
		if asString(payload["status"]) != "success" {
			return c.JSON(payload)
		}

		strategyID := asString(payload["strategy_id"])
		yamlContent := asString(payload["yaml"])
		if strategyID == "" || yamlContent == "" {
			log.Print("strategy build response missing strategy artifact")
			return errJSON(c, fiber.StatusBadGateway, "생성된 전략 파일이 없습니다. 전략 설정을 확인한 뒤 다시 생성해 주세요.")
		}
		var intent struct {
			ReplaceExisting bool    `json:"replace_existing"`
			Expected        *string `json:"expected_sha256"`
		}
		_ = json.Unmarshal(c.Body(), &intent)
		if (intent.ReplaceExisting && intent.Expected == nil) || (!intent.ReplaceExisting && intent.Expected != nil) {
			return errJSON(c, 400, "기존 전략 교체 여부와 현재 파일을 확인해 주세요.")
		}
		saved, err := saveStrategy(d, strategyID, yamlContent, intent.Expected)
		if err != nil {
			return sendStrategyStoreError(c, err)
		}
		filePath := saved.path

		payload["file_path"] = filePath
		payload["source_sha256"] = saved.hash
		payload["strategy_id"] = strategyResponseID(strategyID)
		return c.JSON(payload)
	}
}
