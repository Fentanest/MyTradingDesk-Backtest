package handlers

import (
	"bytes"
	"encoding/csv"
	"encoding/json"
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"regexp"
	"sort"
	"strings"
	"syscall"
	"time"

	"github.com/gofiber/fiber/v2"
)

// BT #82-A: screener proxy and shared universe snapshot store.
// Snapshots follow contracts/universe/universe-snapshot.schema.json and live at
// {DataRoot}/shared/universes/<id>.json. They are separate from backtest results.

const maxUniverseBytes = 2 << 20

var (
	universeIDPattern   = regexp.MustCompile(`^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$`)
	universeDatePattern = regexp.MustCompile(`^[0-9]{4}-[0-9]{2}-[0-9]{2}$`)
)

type universeSymbol struct {
	Code         string  `json:"code"`
	Name         *string `json:"name,omitempty"`
	Exchange     *string `json:"exchange,omitempty"`
	ExchangeName *string `json:"exchange_name,omitempty"`
}

type universeSnapshot struct {
	SchemaVersion string           `json:"schema_version"`
	ID            string           `json:"id"`
	Name          string           `json:"name"`
	Market        string           `json:"market"`
	Kind          string           `json:"kind"`
	CreatedAt     string           `json:"created_at"`
	AsOf          *string          `json:"as_of,omitempty"`
	Description   *string          `json:"description,omitempty"`
	Source        map[string]any   `json:"source,omitempty"`
	Symbols       []universeSymbol `json:"symbols"`
}

func safeUniverseID(id string) bool { return universeIDPattern.MatchString(id) }

func RegisterScreener(api fiber.Router, d *Deps) {
	api.Post("/screener/run", func(c *fiber.Ctx) error {
		var payload any
		if err := json.Unmarshal(c.Body(), &payload); err != nil {
			return errJSON(c, fiber.StatusBadRequest, "스크리너 요청이 올바른 JSON이 아닙니다.")
		}
		status, doc := forwardCollectionTargets(c.Context(), d.RustEngine, "POST", "/api/screener/run", payload)
		return c.Status(status).JSON(doc)
	})
	u := api.Group("/universes")
	u.Get("/", listUniverses(d))
	u.Post("/", saveUniverse(d))
	u.Get("/:id/export", exportUniverse(d))
	u.Get("/:id", getUniverse(d))
	u.Delete("/:id", deleteUniverse(d))
}

func universeDir(d *Deps) string { return filepath.Join(d.DataRoot, "shared", "universes") }

func universePath(d *Deps, id string) string { return filepath.Join(universeDir(d), id+".json") }

// readUniverseFile refuses symlinks (O_NOFOLLOW + Lstat) and oversized files.
func readUniverseFile(path string) ([]byte, error) {
	info, err := os.Lstat(path)
	if err != nil {
		return nil, err
	}
	if !info.Mode().IsRegular() {
		return nil, errors.New("universe file is not a regular file")
	}
	f, err := os.OpenFile(path, os.O_RDONLY|syscall.O_NOFOLLOW, 0)
	if err != nil {
		return nil, err
	}
	defer f.Close()
	return readLimited(f, maxUniverseBytes)
}

func decodeUniverse(raw []byte) (*universeSnapshot, error) {
	dec := json.NewDecoder(bytes.NewReader(raw))
	dec.DisallowUnknownFields()
	var s universeSnapshot
	if err := dec.Decode(&s); err != nil {
		return nil, fmt.Errorf("유니버스 형식 오류: %v", err)
	}
	if dec.More() {
		return nil, errors.New("유니버스 JSON 뒤에 불필요한 내용이 있습니다")
	}
	return &s, validateUniverse(&s)
}

func validateUniverse(s *universeSnapshot) error {
	switch {
	case s.SchemaVersion != "1.0":
		return errors.New("schema_version은 1.0이어야 합니다")
	case !safeUniverseID(s.ID):
		return errors.New("id는 영문·숫자·._- 만 쓰는 최대 64자여야 합니다")
	case len([]rune(s.Name)) < 1 || len([]rune(s.Name)) > 120:
		return errors.New("name은 1~120자여야 합니다")
	case s.Market != "kr" && s.Market != "us":
		return errors.New("market은 kr 또는 us여야 합니다")
	case s.Kind != "static_pit" && s.Kind != "current_snapshot":
		return errors.New("kind는 static_pit 또는 current_snapshot이어야 합니다")
	case strings.TrimSpace(s.CreatedAt) == "":
		return errors.New("created_at이 필요합니다")
	case s.AsOf != nil && !universeDatePattern.MatchString(*s.AsOf):
		return errors.New("as_of는 YYYY-MM-DD 이거나 null이어야 합니다")
	case s.Description != nil && len([]rune(*s.Description)) > 500:
		return errors.New("description은 500자 이하여야 합니다")
	case len(s.Symbols) == 0:
		return errors.New("symbols는 비어 있을 수 없습니다")
	}
	for _, sym := range s.Symbols {
		if n := len([]rune(sym.Code)); n < 1 || n > 32 {
			return errors.New("종목 code는 1~32자여야 합니다")
		}
	}
	return nil
}

func listUniverses(d *Deps) fiber.Handler {
	return func(c *fiber.Ctx) error {
		entries, err := os.ReadDir(universeDir(d))
		if err != nil && !os.IsNotExist(err) {
			return errJSON(c, fiber.StatusInternalServerError, "유니버스 목록을 읽지 못했습니다.")
		}
		items := make([]fiber.Map, 0, len(entries))
		invalid := []string{}
		for _, e := range entries {
			id := strings.TrimSuffix(e.Name(), ".json")
			if id == e.Name() || !safeUniverseID(id) {
				continue
			}
			raw, err := readUniverseFile(universePath(d, id))
			var s *universeSnapshot
			if err == nil {
				s, err = decodeUniverse(raw)
			}
			if err != nil || s.ID != id {
				invalid = append(invalid, id)
				continue
			}
			items = append(items, fiber.Map{"id": s.ID, "name": s.Name, "market": s.Market, "kind": s.Kind,
				"created_at": s.CreatedAt, "as_of": s.AsOf, "symbol_count": len(s.Symbols)})
		}
		sort.Slice(items, func(i, j int) bool { return items[i]["id"].(string) < items[j]["id"].(string) })
		return c.JSON(fiber.Map{"status": "success", "universes": items, "invalid": invalid})
	}
}

func getUniverse(d *Deps) fiber.Handler {
	return func(c *fiber.Ctx) error {
		s, status, msg := loadUniverse(d, c.Params("id"))
		if s == nil {
			return errJSON(c, status, msg)
		}
		return c.JSON(s)
	}
}

func loadUniverse(d *Deps, id string) (*universeSnapshot, int, string) {
	if !safeUniverseID(id) {
		return nil, fiber.StatusBadRequest, "유니버스 id가 올바르지 않습니다."
	}
	raw, err := readUniverseFile(universePath(d, id))
	if os.IsNotExist(err) {
		return nil, fiber.StatusNotFound, "유니버스를 찾을 수 없습니다."
	}
	if err != nil {
		return nil, fiber.StatusInternalServerError, "유니버스를 읽지 못했습니다."
	}
	s, err := decodeUniverse(raw)
	if err != nil || s.ID != id {
		return nil, fiber.StatusInternalServerError, "저장된 유니버스가 계약과 맞지 않습니다."
	}
	return s, 0, ""
}

func saveUniverse(d *Deps) fiber.Handler {
	return func(c *fiber.Ctx) error {
		if len(c.Body()) > maxUniverseBytes {
			return errJSON(c, fiber.StatusRequestEntityTooLarge, "유니버스가 너무 큽니다.")
		}
		s, err := decodeUniverse(c.Body())
		if err != nil {
			return errJSON(c, fiber.StatusBadRequest, err.Error())
		}
		raw, err := json.MarshalIndent(s, "", "  ")
		if err != nil {
			return errJSON(c, fiber.StatusInternalServerError, "유니버스를 저장하지 못했습니다.")
		}
		if err := writeUniverseAtomic(d, s.ID, raw); err != nil {
			return errJSON(c, fiber.StatusInternalServerError, "유니버스를 저장하지 못했습니다.")
		}
		return c.JSON(fiber.Map{"status": "success", "id": s.ID, "symbol_count": len(s.Symbols), "saved_at": time.Now().UTC().Format(time.RFC3339)})
	}
}

// writeUniverseAtomic: temp file + fsync + rename; refuses symlinked directory or target.
func writeUniverseAtomic(d *Deps, id string, raw []byte) error {
	dir := universeDir(d)
	if err := os.MkdirAll(dir, 0o755); err != nil {
		return err
	}
	if info, err := os.Lstat(dir); err != nil || !info.IsDir() {
		return errors.New("universe directory is not a real directory")
	}
	target := universePath(d, id)
	if info, err := os.Lstat(target); err == nil && !info.Mode().IsRegular() {
		return errors.New("universe target is not a regular file")
	}
	// CreateTemp uses O_CREATE|O_EXCL with a unique name, so concurrent saves of one id
	// never share a temporary file and a planted symlink is never followed.
	tmp, err := os.CreateTemp(dir, "."+id+".*.tmp")
	if err != nil {
		return err
	}
	tmpName := tmp.Name()
	if err = tmp.Chmod(0o644); err == nil {
		_, err = tmp.Write(raw)
	}
	if err == nil {
		err = tmp.Sync()
	}
	if cerr := tmp.Close(); err == nil {
		err = cerr
	}
	if err == nil {
		err = os.Rename(tmpName, target)
	}
	if err != nil {
		_ = os.Remove(tmpName)
		return err
	}
	if dirFile, derr := os.Open(dir); derr == nil {
		_ = dirFile.Sync()
		_ = dirFile.Close()
	}
	return nil
}

func deleteUniverse(d *Deps) fiber.Handler {
	return func(c *fiber.Ctx) error {
		id := c.Params("id")
		if !safeUniverseID(id) {
			return errJSON(c, fiber.StatusBadRequest, "유니버스 id가 올바르지 않습니다.")
		}
		path := universePath(d, id)
		info, err := os.Lstat(path)
		if os.IsNotExist(err) {
			return errJSON(c, fiber.StatusNotFound, "유니버스를 찾을 수 없습니다.")
		}
		if err != nil || !info.Mode().IsRegular() {
			return errJSON(c, fiber.StatusInternalServerError, "유니버스를 삭제하지 못했습니다.")
		}
		if err := os.Remove(path); err != nil {
			return errJSON(c, fiber.StatusInternalServerError, "유니버스를 삭제하지 못했습니다.")
		}
		return c.JSON(fiber.Map{"status": "success", "id": id})
	}
}

// csvSafeCell neutralises spreadsheet formula injection in addition to RFC 4180 quoting.
func csvSafeCell(v string) string {
	if v != "" && strings.ContainsRune("=+-@\t\r", rune(v[0])) {
		return "'" + v
	}
	return v
}

func exportUniverse(d *Deps) fiber.Handler {
	return func(c *fiber.Ctx) error {
		s, status, msg := loadUniverse(d, c.Params("id"))
		if s == nil {
			return errJSON(c, status, msg)
		}
		switch format := c.Query("format", "json"); format {
		case "json":
			raw, err := json.MarshalIndent(s, "", "  ")
			if err != nil {
				return errJSON(c, fiber.StatusInternalServerError, "내보내기에 실패했습니다.")
			}
			c.Set(fiber.HeaderContentType, "application/json; charset=utf-8")
			c.Set(fiber.HeaderContentDisposition, `attachment; filename="`+s.ID+`.json"`)
			return c.Send(raw)
		case "csv":
			var buf bytes.Buffer
			w := csv.NewWriter(&buf)
			_ = w.Write([]string{"code", "name", "exchange"})
			str := func(p *string) string {
				if p == nil {
					return ""
				}
				return csvSafeCell(*p)
			}
			for _, sym := range s.Symbols {
				_ = w.Write([]string{csvSafeCell(sym.Code), str(sym.Name), str(sym.Exchange)})
			}
			w.Flush()
			if w.Error() != nil {
				return errJSON(c, fiber.StatusInternalServerError, "내보내기에 실패했습니다.")
			}
			c.Set(fiber.HeaderContentType, "text/csv; charset=utf-8")
			c.Set(fiber.HeaderContentDisposition, `attachment; filename="`+s.ID+`.csv"`)
			return c.Send(buf.Bytes())
		default:
			return errJSON(c, fiber.StatusBadRequest, "format은 json 또는 csv여야 합니다.")
		}
	}
}
