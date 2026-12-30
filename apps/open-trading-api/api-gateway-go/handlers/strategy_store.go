package handlers

import (
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"regexp"
	"strings"
	"sync"

	"github.com/fentanest/mytradingdesk/pkg/svckit/atomicfile"
	"github.com/fentanest/mytradingdesk/pkg/svckit/fsutil"
	"github.com/gofiber/fiber/v2"
)

// PUT, import and generated build artifacts are the only strategy writers.
// One process-wide lock covers validation, namespace/CAS checks and rename.
var strategyStoreMu sync.Mutex
var safeStrategyID = regexp.MustCompile(`^[A-Za-z0-9][A-Za-z0-9_-]{0,63}$`)
var strategyHash = regexp.MustCompile(`^[a-f0-9]{64}$`)

type strategyStoreError struct {
	status        int
	code, message string
	detail        *strategyCheckError
}

func (e *strategyStoreError) Error() string { return e.message }
func storeError(status int, code, message string) error {
	return &strategyStoreError{status: status, code: code, message: message}
}
func sendStrategyStoreError(c *fiber.Ctx, err error) error {
	var problem *strategyStoreError
	if !errors.As(err, &problem) {
		problem = &strategyStoreError{status: 500, code: "STRATEGY_SAVE_FAILED", message: "전략을 저장하지 못했습니다. 다시 시도해 주세요."}
	}
	return writeJSONStatus(c, problem.status, fiber.Map{"success": false, "message": problem.message, "error_code": problem.code, "first_error": problem.detail})
}

type strategySaveRequest struct {
	YAMLContent    string  `json:"yaml_content"`
	ExpectedSHA256 *string `json:"expected_sha256"`
}

type savedStrategy struct {
	parsed     parsedStrategyFile
	path, hash string
}

func protectedStrategyID(d *Deps, id string) (bool, error) {
	for _, dir := range strategyTemplatesDirs(d) {
		entries, err := os.ReadDir(dir)
		if os.IsNotExist(err) {
			continue
		}
		if err != nil {
			return false, err
		}
		for _, entry := range entries {
			if entry.IsDir() || !(strings.HasSuffix(entry.Name(), ".yaml") || strings.HasSuffix(entry.Name(), ".yml")) {
				continue
			}
			name := strings.TrimSuffix(strings.TrimSuffix(entry.Name(), ".kis.yaml"), ".yaml")
			if name == id {
				return true, nil
			}
			parsed, err := parseStrategyFile(filepath.Join(dir, entry.Name()))
			if err == nil && parsed.StorageID == id {
				return true, nil
			}
		}
	}
	return false, nil
}

// Follow the configured DataRoot itself, but never a linked shared/strategies
// component or existing artifact. This keeps the physical write inside its root.
func strategyWriteDir(d *Deps) (string, error) {
	root := d.DataRoot
	if root == "" {
		root = "/app/data"
	}
	root, err := filepath.Abs(root)
	if err != nil {
		return "", err
	}
	if err = fsutil.EnsurePrivateDir(root, 0o755); err != nil {
		return "", err
	}
	root, err = filepath.EvalSymlinks(root)
	if err != nil {
		return "", err
	}
	dir := root
	for _, part := range []string{"shared", "strategies"} {
		dir = filepath.Join(dir, part)
		info, err := os.Lstat(dir)
		if os.IsNotExist(err) {
			if err = fsutil.EnsurePrivateDir(dir, 0o755); err != nil {
				return "", err
			}
			continue
		}
		if err != nil {
			return "", err
		}
		if !info.IsDir() || fsutil.RejectSymlink(dir) != nil {
			return "", storeError(400, "STRATEGY_PATH_UNSAFE", "전략 저장 경로를 확인해 주세요.")
		}
	}
	return dir, nil
}

func atomicStrategyWrite(path, source string) error {
	return atomicfile.WriteFile(path, []byte(source), atomicfile.Options{
		Mode:        0o644,
		TempPattern: ".strategy-*",
	})
}

func saveStrategy(d *Deps, id, source string, expected *string) (savedStrategy, error) {
	strategyStoreMu.Lock()
	defer strategyStoreMu.Unlock()
	if !safeStrategyID.MatchString(id) {
		return savedStrategy{}, storeError(400, "STRATEGY_ID_INVALID", "전략 이름은 영문·숫자로 시작하는 64자 이내 영문·숫자·밑줄·하이픈으로 입력해 주세요.")
	}
	parsed, err := parseStrategyYAMLString(source)
	if err != nil || parsed.Doc.Strategy.ID != id {
		return savedStrategy{}, storeError(400, "STRATEGY_ID_MISMATCH", "전략 파일과 저장 이름을 확인해 주세요.")
	}
	if expected != nil && !strategyHash.MatchString(*expected) {
		return savedStrategy{}, storeError(400, "STRATEGY_HASH_INVALID", "전략을 다시 불러온 뒤 저장해 주세요.")
	}
	protected, err := protectedStrategyID(d, id)
	if err != nil {
		return savedStrategy{}, err
	}
	if protected {
		return savedStrategy{}, storeError(403, "STRATEGY_TEMPLATE_READONLY", "전략 예시는 새 이름으로 저장해 주세요.")
	}
	validation, err := checkStrategy(d, source, "document", "rust", map[string]any{})
	if err != nil {
		return savedStrategy{}, storeError(502, "CHECK_UNAVAILABLE", "전략 검사에 연결하지 못했습니다. 잠시 후 다시 저장해 주세요.")
	}
	if !validation.Document.Valid {
		msg := "전략 내용을 확인한 뒤 다시 저장해 주세요."
		if validation.Document.FirstError != nil && strings.Contains(strings.ToLower(validation.Document.FirstError.Path), "hhmm") {
			msg = "시각 항목은 HH:MM(예: 15:15) 형식으로 입력하거나 비워 주세요."
		}
		return savedStrategy{}, &strategyStoreError{status: 422, code: "STRATEGY_DOCUMENT_INVALID", message: msg, detail: validation.Document.FirstError}
	}
	dir, err := strategyWriteDir(d)
	if err != nil {
		return savedStrategy{}, err
	}
	path := filepath.Join(dir, id+".kis.yaml")
	if _, err := os.Lstat(filepath.Join(dir, id+".yaml")); err == nil {
		return savedStrategy{}, storeError(409, "STRATEGY_CONFLICT", "같은 이름의 전략이 있습니다. 새 이름으로 저장해 주세요.")
	} else if !os.IsNotExist(err) {
		return savedStrategy{}, err
	}
	info, err := os.Lstat(path)
	exists := err == nil
	if err != nil && !os.IsNotExist(err) {
		return savedStrategy{}, err
	}
	if exists && (!info.Mode().IsRegular() || fsutil.RejectSymlink(path) != nil) {
		return savedStrategy{}, storeError(400, "STRATEGY_PATH_UNSAFE", "전략 저장 경로를 확인해 주세요.")
	}
	if exists {
		previous, err := os.ReadFile(path)
		if err != nil {
			return savedStrategy{}, err
		}
		if expected == nil || strategySHA(string(previous)) != *expected {
			return savedStrategy{}, storeError(409, "STRATEGY_CONFLICT", "다른 곳에서 바뀐 전략입니다. 다시 불러오거나 새 이름으로 저장해 주세요.")
		}
		if string(previous) != source {
			if err = snapshotStrategyLocked(d, id, previous); err != nil {
				return savedStrategy{}, err
			}
		}
	} else if expected != nil {
		return savedStrategy{}, storeError(409, "STRATEGY_CONFLICT", "저장된 전략을 찾을 수 없습니다. 다시 불러오거나 새 이름으로 저장해 주세요.")
	}
	if err = atomicStrategyWrite(path, source); err != nil {
		return savedStrategy{}, err
	}
	actual, err := os.ReadFile(path)
	if err != nil {
		return savedStrategy{}, err
	}
	if string(actual) != source {
		return savedStrategy{}, fmt.Errorf("strategy readback differs")
	}
	parsed.Path = filepath.Base(path)
	return savedStrategy{parsed: parsed, path: path, hash: strategySHA(string(actual))}, nil
}

func putStrategyYAML(d *Deps) fiber.Handler {
	return func(c *fiber.Ctx) error {
		var body strategySaveRequest
		if err := c.BodyParser(&body); err != nil {
			return errJSON(c, 400, "전략 내용을 확인해 주세요.")
		}
		saved, err := saveStrategy(d, c.Params("id"), body.YAMLContent, body.ExpectedSHA256)
		if err != nil {
			return sendStrategyStoreError(c, err)
		}
		return c.JSON(fiber.Map{"success": true, "data": fiber.Map{"id": saved.parsed.ResponseID, "storage_id": saved.parsed.StorageID, "name": saved.parsed.Name, "yaml": saved.parsed.YAML, "source_sha256": saved.hash, "readonly": false, "template": false}})
	}
}

func evictStrategyMetaCache(path string) {
	strategyMetaCacheMu.Lock()
	delete(strategyMetaCache, path)
	strategyMetaCacheMu.Unlock()
}

func deleteStrategy(d *Deps, id string, expected *string) error {
	strategyStoreMu.Lock()
	defer strategyStoreMu.Unlock()
	if !safeStrategyID.MatchString(id) {
		return storeError(400, "STRATEGY_ID_INVALID", "전략 이름은 영문·숫자로 시작하는 64자 이내 영문·숫자·밑줄·하이픈으로 입력해 주세요.")
	}
	if expected != nil && *expected != "" && !strategyHash.MatchString(*expected) {
		return storeError(400, "STRATEGY_HASH_INVALID", "전략을 다시 불러온 뒤 삭제해 주세요.")
	}
	protected, err := protectedStrategyID(d, id)
	if err != nil {
		return err
	}
	if protected {
		return storeError(403, "STRATEGY_TEMPLATE_READONLY", "기본 제공 전략 예시는 삭제할 수 없습니다.")
	}
	dir, err := strategyWriteDir(d)
	if err != nil {
		return err
	}
	var path string
	for _, candidate := range []string{filepath.Join(dir, id+".kis.yaml"), filepath.Join(dir, id+".yaml")} {
		info, lerr := os.Lstat(candidate)
		if os.IsNotExist(lerr) {
			continue
		}
		if lerr != nil {
			return lerr
		}
		if !info.Mode().IsRegular() || fsutil.RejectSymlink(candidate) != nil {
			return storeError(400, "STRATEGY_PATH_UNSAFE", "전략 저장 경로를 확인해 주세요.")
		}
		path = candidate
		break
	}
	if path == "" {
		return storeError(404, "STRATEGY_NOT_FOUND", "삭제할 전략 파일을 찾을 수 없습니다.")
	}
	previous, err := os.ReadFile(path)
	if err != nil {
		return err
	}
	if expected != nil && *expected != "" && strategySHA(string(previous)) != *expected {
		return storeError(409, "STRATEGY_CONFLICT", "다른 곳에서 바뀐 전략입니다. 새로고침한 뒤 다시 확인해 주세요.")
	}
	if err = snapshotStrategyLocked(d, id, previous); err != nil {
		return err
	}
	if err = os.Remove(path); err != nil {
		return err
	}
	if err = fsutil.SyncDir(dir); err != nil {
		return err
	}
	evictStrategyMetaCache(path)
	return nil
}

func deleteStrategyYAML(d *Deps) fiber.Handler {
	return func(c *fiber.Ctx) error {
		var expected *string
		if raw := strings.TrimSpace(string(c.Body())); raw != "" {
			var body struct {
				ExpectedSHA256 *string `json:"expected_sha256"`
			}
			if err := c.BodyParser(&body); err != nil {
				return errJSON(c, 400, "삭제 요청을 확인해 주세요.")
			}
			expected = body.ExpectedSHA256
		} else if q := strings.TrimSpace(c.Query("expected_sha256")); q != "" {
			expected = &q
		}
		id := c.Params("id")
		if err := deleteStrategy(d, id, expected); err != nil {
			return sendStrategyStoreError(c, err)
		}
		return c.JSON(fiber.Map{"success": true, "data": fiber.Map{"id": id, "deleted": true}})
	}
}

func strategyYAMLReadonly(d *Deps, path string) bool {
	absPath, err := filepath.Abs(path)
	if err != nil {
		return true
	}
	dir, err := filepath.Abs(strategiesDir(d))
	if err != nil {
		return true
	}
	info, err := os.Lstat(path)
	return err != nil || !info.Mode().IsRegular() || filepath.Dir(absPath) != dir
}
