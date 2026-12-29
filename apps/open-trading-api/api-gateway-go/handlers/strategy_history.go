package handlers

import (
	"fmt"
	"os"
	"path/filepath"
	"regexp"
	"sort"
	"strings"
	"syscall"
	"time"

	"github.com/fentanest/mytradingdesk/pkg/svckit/fsutil"
	"github.com/gofiber/fiber/v2"
)

// Version snapshots live outside shared/strategies so the strategy scanner can
// never see them: {DataRoot}/shared/strategy-history/<id>/<ts>-<sha12>.kis.yaml.
// All history reads/writes happen under strategyStoreMu (callers hold it).
const (
	maxStrategyHistoryVersions = 50
	strategyHistorySuffix      = ".kis.yaml"
)

var safeVersionID = regexp.MustCompile(`^[0-9]{8}T[0-9]{6}Z-[a-f0-9]{12}$`)

type strategyVersionMeta struct {
	VersionID string `json:"version_id"`
	SavedAt   string `json:"saved_at"`
	SHA256    string `json:"sha256"`
	SizeBytes int64  `json:"size_bytes"`
}

func unsafeHistoryPath() error {
	return storeError(400, "STRATEGY_PATH_UNSAFE", "전략 이력 경로를 확인해 주세요.")
}

// strategyHistoryDir resolves the per-strategy history directory without
// following links below DataRoot. With create=false a missing path yields "".
func strategyHistoryDir(d *Deps, id string, create bool) (string, error) {
	if !safeStrategyID.MatchString(id) {
		return "", storeError(400, "STRATEGY_ID_INVALID", "전략 이름을 확인해 주세요.")
	}
	root := d.DataRoot
	if root == "" {
		root = "/app/data"
	}
	root, err := filepath.Abs(root)
	if err != nil {
		return "", err
	}
	if create {
		if err = fsutil.EnsurePrivateDir(root, 0o755); err != nil {
			return "", err
		}
	}
	if root, err = filepath.EvalSymlinks(root); err != nil {
		if os.IsNotExist(err) && !create {
			return "", nil
		}
		return "", err
	}
	dir := root
	for _, part := range []string{"shared", "strategy-history", id} {
		dir = filepath.Join(dir, part)
		info, err := os.Lstat(dir)
		if os.IsNotExist(err) {
			if !create {
				return "", nil
			}
			if err = fsutil.EnsurePrivateDir(dir, 0o755); err != nil {
				return "", err
			}
			continue
		}
		if err != nil {
			return "", err
		}
		if !info.IsDir() || fsutil.RejectSymlink(dir) != nil {
			return "", unsafeHistoryPath()
		}
	}
	return dir, nil
}

func versionMetaFromName(name string) (strategyVersionMeta, bool) {
	if !strings.HasSuffix(name, strategyHistorySuffix) {
		return strategyVersionMeta{}, false
	}
	version := strings.TrimSuffix(name, strategyHistorySuffix)
	if !safeVersionID.MatchString(version) {
		return strategyVersionMeta{}, false
	}
	saved, err := time.Parse("20060102T150405Z", version[:16])
	if err != nil {
		return strategyVersionMeta{}, false
	}
	return strategyVersionMeta{VersionID: version, SavedAt: saved.UTC().Format(time.RFC3339)}, true
}

// readHistoryFile opens a regular file without following a final symlink.
func readHistoryFile(path string) ([]byte, error) {
	f, err := os.OpenFile(path, os.O_RDONLY|syscall.O_NOFOLLOW, 0)
	if err != nil {
		return nil, err
	}
	defer f.Close()
	info, err := f.Stat()
	if err != nil {
		return nil, err
	}
	if !info.Mode().IsRegular() {
		return nil, unsafeHistoryPath()
	}
	return readLimited(f, maxStrategyFileBytes)
}

// snapshotStrategyLocked stores the given bytes as a history version, then
// prunes to the newest maxStrategyHistoryVersions. Caller holds strategyStoreMu.
func snapshotStrategyLocked(d *Deps, id string, content []byte) error {
	dir, err := strategyHistoryDir(d, id, true)
	if err != nil {
		return err
	}
	hash := strategySHA(string(content))
	// Version ids sort by time; keep them strictly increasing even when several
	// saves land in the same second so "newest" and pruning stay well defined.
	stamp := time.Now().UTC().Truncate(time.Second)
	if existing, err := os.ReadDir(dir); err == nil {
		for _, e := range existing {
			if meta, ok := versionMetaFromName(e.Name()); ok {
				if saved, perr := time.Parse(time.RFC3339, meta.SavedAt); perr == nil && !saved.Before(stamp) {
					stamp = saved.Add(time.Second)
				}
			}
		}
	}
	name := stamp.Format("20060102T150405Z") + "-" + hash[:12] + strategyHistorySuffix
	path := filepath.Join(dir, name)
	if info, err := os.Lstat(path); err == nil && !info.Mode().IsRegular() {
		return unsafeHistoryPath()
	}
	if err = atomicStrategyWrite(path, string(content)); err != nil {
		return err
	}
	if err = fsutil.SyncDir(dir); err != nil {
		return err
	}
	entries, err := os.ReadDir(dir)
	if err != nil {
		return err
	}
	var names []string
	for _, e := range entries {
		if _, ok := versionMetaFromName(e.Name()); ok && !e.IsDir() {
			names = append(names, e.Name())
		}
	}
	sort.Strings(names)
	for len(names) > maxStrategyHistoryVersions {
		if err = os.Remove(filepath.Join(dir, names[0])); err != nil && !os.IsNotExist(err) {
			return err
		}
		names = names[1:]
	}
	return nil
}

func listStrategyVersions(d *Deps, id string) ([]strategyVersionMeta, error) {
	strategyStoreMu.Lock()
	defer strategyStoreMu.Unlock()
	dir, err := strategyHistoryDir(d, id, false)
	if err != nil {
		return nil, err
	}
	out := []strategyVersionMeta{}
	if dir == "" {
		return out, nil
	}
	entries, err := os.ReadDir(dir)
	if err != nil {
		return nil, err
	}
	for _, e := range entries {
		meta, ok := versionMetaFromName(e.Name())
		info, ierr := e.Info()
		if !ok || ierr != nil || !info.Mode().IsRegular() {
			continue
		}
		meta.SHA256 = strings.TrimSuffix(e.Name(), strategyHistorySuffix)[17:]
		meta.SizeBytes = info.Size()
		out = append(out, meta)
	}
	sort.Slice(out, func(i, j int) bool { return out[i].VersionID > out[j].VersionID })
	return out, nil
}

// readStrategyVersionLocked returns the snapshot bytes after verifying that the
// content still matches the hash prefix recorded in its file name.
func readStrategyVersionLocked(d *Deps, id, version string) ([]byte, error) {
	if !safeVersionID.MatchString(version) {
		return nil, storeError(400, "STRATEGY_VERSION_INVALID", "전략 버전을 확인해 주세요.")
	}
	dir, err := strategyHistoryDir(d, id, false)
	if err != nil {
		return nil, err
	}
	notFound := storeError(404, "STRATEGY_VERSION_NOT_FOUND", "전략 버전을 찾을 수 없습니다.")
	if dir == "" {
		return nil, notFound
	}
	raw, err := readHistoryFile(filepath.Join(dir, version+strategyHistorySuffix))
	if os.IsNotExist(err) {
		return nil, notFound
	}
	if err != nil {
		if _, ok := err.(*strategyStoreError); ok {
			return nil, err
		}
		return nil, unsafeHistoryPath()
	}
	if strategySHA(string(raw))[:12] != version[17:] {
		return nil, storeError(500, "STRATEGY_VERSION_CORRUPT", "전략 버전 파일이 손상되었습니다.")
	}
	return raw, nil
}

func getStrategyVersion(d *Deps, id, version string) (strategyVersionMeta, string, error) {
	strategyStoreMu.Lock()
	defer strategyStoreMu.Unlock()
	raw, err := readStrategyVersionLocked(d, id, version)
	if err != nil {
		return strategyVersionMeta{}, "", err
	}
	meta, _ := versionMetaFromName(version + strategyHistorySuffix)
	meta.SHA256 = strategySHA(string(raw))
	meta.SizeBytes = int64(len(raw))
	return meta, string(raw), nil
}

// restoreStrategyVersion CAS-checks the live file (or recreates a deleted strategy
// when expected is nil/empty), validates the snapshot, snapshots any live file,
// then writes the chosen version back through the same atomic path used by saves.
func restoreStrategyVersion(d *Deps, id, version string, expected *string) (savedStrategy, error) {
	strategyStoreMu.Lock()
	defer strategyStoreMu.Unlock()
	if !safeStrategyID.MatchString(id) {
		return savedStrategy{}, storeError(400, "STRATEGY_ID_INVALID", "전략 이름을 확인해 주세요.")
	}
	if expected != nil && *expected != "" && !strategyHash.MatchString(*expected) {
		return savedStrategy{}, storeError(400, "STRATEGY_HASH_INVALID", "전략을 다시 불러온 뒤 복원해 주세요.")
	}
	protected, err := protectedStrategyID(d, id)
	if err != nil {
		return savedStrategy{}, err
	}
	if protected {
		return savedStrategy{}, storeError(403, "STRATEGY_TEMPLATE_READONLY", "기본 제공 전략 예시는 복원할 수 없습니다.")
	}
	target, err := readStrategyVersionLocked(d, id, version)
	if err != nil {
		return savedStrategy{}, err
	}
	parsed, err := parseStrategyYAMLString(string(target))
	if err != nil || parsed.Doc.Strategy.ID != id {
		return savedStrategy{}, storeError(400, "STRATEGY_ID_MISMATCH", "전략 파일과 저장 이름을 확인해 주세요.")
	}
	validation, err := checkStrategy(d, string(target), "document", "rust", map[string]any{})
	if err != nil {
		return savedStrategy{}, storeError(502, "CHECK_UNAVAILABLE", "전략 검사에 연결하지 못했습니다. 잠시 후 다시 복원해 주세요.")
	}
	if !validation.Document.Valid {
		return savedStrategy{}, &strategyStoreError{status: 422, code: "STRATEGY_DOCUMENT_INVALID", message: "복원하려는 전략 내용을 확인해 주세요.", detail: validation.Document.FirstError}
	}
	dir, err := strategyWriteDir(d)
	if err != nil {
		return savedStrategy{}, err
	}
	path := filepath.Join(dir, id+".kis.yaml")
	info, err := os.Lstat(path)
	if os.IsNotExist(err) {
		if expected != nil && *expected != "" {
			return savedStrategy{}, storeError(409, "STRATEGY_CONFLICT", "저장된 전략을 찾을 수 없습니다. 다시 불러와 주세요.")
		}
		if err = atomicStrategyWrite(path, string(target)); err != nil {
			return savedStrategy{}, err
		}
	} else if err != nil {
		return savedStrategy{}, err
	} else {
		if !info.Mode().IsRegular() || fsutil.RejectSymlink(path) != nil {
			return savedStrategy{}, storeError(400, "STRATEGY_PATH_UNSAFE", "전략 저장 경로를 확인해 주세요.")
		}
		live, err := readHistoryFile(path)
		if err != nil {
			return savedStrategy{}, err
		}
		if expected == nil || *expected == "" {
			return savedStrategy{}, storeError(400, "STRATEGY_HASH_REQUIRED", "전략을 다시 불러온 뒤 복원해 주세요.")
		}
		if strategySHA(string(live)) != *expected {
			return savedStrategy{}, storeError(409, "STRATEGY_CONFLICT", "다른 곳에서 바뀐 전략입니다. 다시 불러온 뒤 복원해 주세요.")
		}
		if string(live) != string(target) {
			if err = snapshotStrategyLocked(d, id, live); err != nil {
				return savedStrategy{}, err
			}
			if err = atomicStrategyWrite(path, string(target)); err != nil {
				return savedStrategy{}, err
			}
		}
	}
	actual, err := os.ReadFile(path)
	if err != nil {
		return savedStrategy{}, err
	}
	if string(actual) != string(target) {
		return savedStrategy{}, fmt.Errorf("strategy readback differs")
	}
	evictStrategyMetaCache(path)
	parsed.Path = filepath.Base(path)
	return savedStrategy{parsed: parsed, path: path, hash: strategySHA(string(actual))}, nil
}

func registerStrategyHistory(g fiber.Router, d *Deps) {
	g.Get("/:id/versions", func(c *fiber.Ctx) error {
		versions, err := listStrategyVersions(d, c.Params("id"))
		if err != nil {
			return sendStrategyStoreError(c, err)
		}
		return c.JSON(fiber.Map{"success": true, "data": fiber.Map{"versions": versions}})
	})
	g.Get("/:id/versions/:version_id", func(c *fiber.Ctx) error {
		meta, yaml, err := getStrategyVersion(d, c.Params("id"), c.Params("version_id"))
		if err != nil {
			return sendStrategyStoreError(c, err)
		}
		return c.JSON(fiber.Map{"success": true, "data": fiber.Map{"version_id": meta.VersionID, "saved_at": meta.SavedAt, "sha256": meta.SHA256, "size_bytes": meta.SizeBytes, "yaml": yaml}})
	})
	g.Post("/:id/versions/:version_id/restore", func(c *fiber.Ctx) error {
		var body struct {
			ExpectedSHA256 *string `json:"expected_sha256"`
		}
		if err := c.BodyParser(&body); err != nil {
			return errJSON(c, 400, "복원 요청을 확인해 주세요.")
		}
		saved, err := restoreStrategyVersion(d, c.Params("id"), c.Params("version_id"), body.ExpectedSHA256)
		if err != nil {
			return sendStrategyStoreError(c, err)
		}
		return c.JSON(fiber.Map{"success": true, "data": fiber.Map{"id": saved.parsed.ResponseID, "storage_id": saved.parsed.StorageID, "name": saved.parsed.Name, "yaml": saved.parsed.YAML, "source_sha256": saved.hash, "readonly": false, "template": false}})
	})
}
