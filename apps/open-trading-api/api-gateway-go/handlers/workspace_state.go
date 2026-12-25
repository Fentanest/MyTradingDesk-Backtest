package handlers

import (
	"encoding/json"
	"os"
	"path/filepath"
	"strings"
	"time"

	"github.com/gofiber/fiber/v2"
)

const (
	workspaceBacktesterStocksTRID = "WORKSPACE-BACKTESTER-STOCKS"
)

type workspaceStoredStock struct {
	Code string `json:"code"`
	Name string `json:"name"`
}

type workspaceStockFile struct {
	User      string                 `json:"user"`
	Mode      string                 `json:"mode"`
	UpdatedAt string                 `json:"updated_at,omitempty"`
	Entries   []workspaceStoredStock `json:"entries"`
}

func RegisterWorkspaceState(g fiber.Router, d *Deps) {
	registerWorkspaceStockRoutes(g, d, "/backtester/stocks", workspaceBacktesterStocksTRID, "invalid backtester stocks payload", backtesterStocksPath)
}

// registerWorkspaceStockRoutes wires the GET/POST pair for the persisted
// backtester stock list. P2 (2026-10-22) removed the builder state
// routes: the builder UI was deleted in P3 and nothing calls them.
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
			UpdatedAt: time.Now().UTC().Format(time.RFC3339),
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

func saveWorkspaceJSONFile(path string, file any) error {
	if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
		return err
	}
	return writeJSONAtomically(path, file)
}

func saveWorkspaceStockFile(path string, file workspaceStockFile) error {
	return saveWorkspaceJSONFile(path, file)
}

func workspaceStatePath(d *Deps, state string, userID, tradeMode string) string {
	return filepath.Join(
		defaultDataRootValue(d.DataRoot),
		"backtester",
		"state",
		state,
		sanitizeTrendPathSegment(userID),
		sanitizeTrendPathSegment(tradeMode)+".json",
	)
}

func backtesterStocksPath(d *Deps, userID, tradeMode string) string {
	return workspaceStatePath(d, "stocks", userID, tradeMode)
}
