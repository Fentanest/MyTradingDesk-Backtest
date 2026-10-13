package handlers

import (
	"encoding/json"
	"os"
	"path/filepath"
	"sort"
	"strings"
	"time"

	"github.com/gofiber/fiber/v2"
)

const (
	workspaceBuilderStrategiesTRID = "WORKSPACE-BUILDER-STRATEGIES"
	workspaceExecuteStocksTRID     = "WORKSPACE-EXECUTE-STOCKS"
	workspaceBacktesterStocksTRID  = "WORKSPACE-BACKTESTER-STOCKS"
	workspaceCustomStrategiesMax   = 50
)

type workspaceStoredStrategy struct {
	ID        string          `json:"id"`
	Name      string          `json:"name"`
	CreatedAt string          `json:"createdAt"`
	UpdatedAt string          `json:"updatedAt"`
	State     json.RawMessage `json:"state"`
}

type workspaceStoredStock struct {
	Code string `json:"code"`
	Name string `json:"name"`
}

type workspaceStrategyFile struct {
	User       string                    `json:"user"`
	Mode       string                    `json:"mode"`
	UpdatedAt  string                    `json:"updated_at,omitempty"`
	Strategies []workspaceStoredStrategy `json:"strategies"`
}

type workspaceStockFile struct {
	User      string                 `json:"user"`
	Mode      string                 `json:"mode"`
	UpdatedAt string                 `json:"updated_at,omitempty"`
	Entries   []workspaceStoredStock `json:"entries"`
}

func RegisterWorkspaceState(g fiber.Router, d *Deps) {
	g.Get("/strategy-builder/custom-strategies", func(c *fiber.Ctx) error {
		file, err := loadWorkspaceStrategyFile(builderCustomStrategiesPath(d, user(c), mode(c)))
		if err != nil {
			return errJSON(c, fiber.StatusInternalServerError, err.Error())
		}
		return c.JSON(successEnvelope(workspaceBuilderStrategiesTRID, fiber.Map{
			"user":       user(c),
			"mode":       mode(c),
			"count":      len(file.Strategies),
			"updated_at": file.UpdatedAt,
			"strategies": file.Strategies,
		}))
	})

	g.Post("/strategy-builder/custom-strategies", func(c *fiber.Ctx) error {
		var body struct {
			Strategies []workspaceStoredStrategy `json:"strategies"`
		}
		if err := json.Unmarshal(c.Body(), &body); err != nil || body.Strategies == nil {
			var strategies []workspaceStoredStrategy
			if err := json.Unmarshal(c.Body(), &strategies); err != nil {
				return errJSON(c, fiber.StatusBadRequest, "invalid custom strategies payload")
			}
			body.Strategies = strategies
		}

		file := workspaceStrategyFile{
			User:       user(c),
			Mode:       mode(c),
			UpdatedAt:  time.Now().Format(time.RFC3339),
			Strategies: normalizeWorkspaceStrategies(body.Strategies),
		}
		if err := saveWorkspaceStrategyFile(builderCustomStrategiesPath(d, file.User, file.Mode), file); err != nil {
			return errJSON(c, fiber.StatusInternalServerError, err.Error())
		}
		return c.JSON(successEnvelope(workspaceBuilderStrategiesTRID, fiber.Map{
			"user":       file.User,
			"mode":       file.Mode,
			"count":      len(file.Strategies),
			"updated_at": file.UpdatedAt,
			"strategies": file.Strategies,
		}))
	})

	registerWorkspaceStockRoutes(g, d, "/strategy-builder/execute-stocks", workspaceExecuteStocksTRID, "invalid execute stocks payload", builderExecuteStocksPath)
	registerWorkspaceStockRoutes(g, d, "/backtester/stocks", workspaceBacktesterStocksTRID, "invalid backtester stocks payload", backtesterStocksPath)
}

// registerWorkspaceStockRoutes wires one GET/POST pair for a persisted stock
// list. The execute-stocks and backtester/stocks pairs were copy-paste identical
// apart from the route path, TR ID, invalid-payload message, and storage path.
func registerWorkspaceStockRoutes(
	g fiber.Router,
	d *Deps,
	route string,
	trID string,
	invalidPayloadMsg string,
	pathFor func(d *Deps, userID, tradeMode string) string,
) {
	g.Get(route, func(c *fiber.Ctx) error {
		file, err := loadWorkspaceStockFile(pathFor(d, user(c), mode(c)))
		if err != nil {
			return errJSON(c, fiber.StatusInternalServerError, err.Error())
		}
		return c.JSON(successEnvelope(trID, fiber.Map{
			"user":       user(c),
			"mode":       mode(c),
			"count":      len(file.Entries),
			"updated_at": file.UpdatedAt,
			"entries":    file.Entries,
		}))
	})

	g.Post(route, func(c *fiber.Ctx) error {
		var body struct {
			Entries []workspaceStoredStock `json:"entries"`
		}
		if err := json.Unmarshal(c.Body(), &body); err != nil || body.Entries == nil {
			var entries []workspaceStoredStock
			if err := json.Unmarshal(c.Body(), &entries); err != nil {
				return errJSON(c, fiber.StatusBadRequest, invalidPayloadMsg)
			}
			body.Entries = entries
		}

		file := workspaceStockFile{
			User:      user(c),
			Mode:      mode(c),
			UpdatedAt: time.Now().Format(time.RFC3339),
			Entries:   normalizeWorkspaceStocks(body.Entries),
		}
		if err := saveWorkspaceStockFile(pathFor(d, file.User, file.Mode), file); err != nil {
			return errJSON(c, fiber.StatusInternalServerError, err.Error())
		}
		return c.JSON(successEnvelope(trID, fiber.Map{
			"user":       file.User,
			"mode":       file.Mode,
			"count":      len(file.Entries),
			"updated_at": file.UpdatedAt,
			"entries":    file.Entries,
		}))
	})
}

func normalizeWorkspaceStrategies(strategies []workspaceStoredStrategy) []workspaceStoredStrategy {
	if len(strategies) == 0 {
		return []workspaceStoredStrategy{}
	}
	latestByID := make(map[string]workspaceStoredStrategy, len(strategies))
	for _, item := range strategies {
		item.ID = strings.TrimSpace(item.ID)
		item.Name = strings.TrimSpace(item.Name)
		item.CreatedAt = strings.TrimSpace(item.CreatedAt)
		item.UpdatedAt = strings.TrimSpace(item.UpdatedAt)
		if item.ID == "" || len(item.State) == 0 {
			continue
		}
		if item.Name == "" {
			item.Name = item.ID
		}
		if item.CreatedAt == "" {
			item.CreatedAt = item.UpdatedAt
		}
		if existing, ok := latestByID[item.ID]; ok && existing.UpdatedAt >= item.UpdatedAt {
			continue
		}
		latestByID[item.ID] = item
	}

	out := make([]workspaceStoredStrategy, 0, len(latestByID))
	for _, item := range latestByID {
		out = append(out, item)
	}
	sort.Slice(out, func(i, j int) bool {
		leftTime := out[i].UpdatedAt
		if leftTime == "" {
			leftTime = out[i].CreatedAt
		}
		rightTime := out[j].UpdatedAt
		if rightTime == "" {
			rightTime = out[j].CreatedAt
		}
		if leftTime == rightTime {
			return out[i].ID < out[j].ID
		}
		return leftTime > rightTime
	})
	if len(out) > workspaceCustomStrategiesMax {
		out = out[:workspaceCustomStrategiesMax]
	}
	return out
}

func normalizeWorkspaceStocks(entries []workspaceStoredStock) []workspaceStoredStock {
	if len(entries) == 0 {
		return []workspaceStoredStock{}
	}
	out := make([]workspaceStoredStock, 0, len(entries))
	indexByCode := make(map[string]int, len(entries))
	for _, item := range entries {
		item.Code = strings.TrimSpace(item.Code)
		item.Name = strings.TrimSpace(item.Name)
		if item.Code == "" {
			continue
		}
		key := strings.ToUpper(item.Code)
		if idx, ok := indexByCode[key]; ok {
			if out[idx].Name == "" && item.Name != "" {
				out[idx].Name = item.Name
			}
			continue
		}
		indexByCode[key] = len(out)
		out = append(out, item)
	}
	return out
}

func loadWorkspaceStrategyFile(path string) (workspaceStrategyFile, error) {
	raw, err := os.ReadFile(path)
	if err != nil {
		if os.IsNotExist(err) {
			return workspaceStrategyFile{Strategies: []workspaceStoredStrategy{}}, nil
		}
		return workspaceStrategyFile{}, err
	}
	var file workspaceStrategyFile
	if err := json.Unmarshal(raw, &file); err != nil {
		return workspaceStrategyFile{}, err
	}
	file.Strategies = normalizeWorkspaceStrategies(file.Strategies)
	return file, nil
}

func loadWorkspaceStockFile(path string) (workspaceStockFile, error) {
	raw, err := os.ReadFile(path)
	if err != nil {
		if os.IsNotExist(err) {
			return workspaceStockFile{Entries: []workspaceStoredStock{}}, nil
		}
		return workspaceStockFile{}, err
	}
	var file workspaceStockFile
	if err := json.Unmarshal(raw, &file); err != nil {
		return workspaceStockFile{}, err
	}
	file.Entries = normalizeWorkspaceStocks(file.Entries)
	return file, nil
}

func saveWorkspaceStrategyFile(path string, file workspaceStrategyFile) error {
	if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
		return err
	}
	return writeJSONAtomically(path, file)
}

func saveWorkspaceStockFile(path string, file workspaceStockFile) error {
	if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
		return err
	}
	return writeJSONAtomically(path, file)
}

func builderCustomStrategiesPath(d *Deps, userID, tradeMode string) string {
	return filepath.Join(
		defaultDataRootValue(d.DataRoot),
		"strategy-builder",
		"state",
		"custom-strategies",
		sanitizeTrendPathSegment(userID),
		sanitizeTrendPathSegment(tradeMode)+".json",
	)
}

func builderExecuteStocksPath(d *Deps, userID, tradeMode string) string {
	return filepath.Join(
		defaultDataRootValue(d.DataRoot),
		"strategy-builder",
		"state",
		"execute-stocks",
		sanitizeTrendPathSegment(userID),
		sanitizeTrendPathSegment(tradeMode)+".json",
	)
}

func backtesterStocksPath(d *Deps, userID, tradeMode string) string {
	return filepath.Join(
		defaultDataRootValue(d.DataRoot),
		"backtester",
		"state",
		"stocks",
		sanitizeTrendPathSegment(userID),
		sanitizeTrendPathSegment(tradeMode)+".json",
	)
}
