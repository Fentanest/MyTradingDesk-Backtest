package handlers

import (
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"regexp"
	"strings"
	"sync"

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
	return c.Status(problem.status).JSON(fiber.Map{"success": false, "message": problem.message, "error_code": problem.code, "first_error": problem.detail})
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
	if err = os.MkdirAll(root, 0755); err != nil {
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
			if err = os.Mkdir(dir, 0755); err != nil {
				return "", err
			}
			continue
		}
		if err != nil {
			return "", err
		}
		if !info.IsDir() || info.Mode()&os.ModeSymlink != 0 {
			return "", storeError(400, "STRATEGY_PATH_UNSAFE", "전략 저장 경로를 확인해 주세요.")
		}
	}
	return dir, nil
}

func atomicStrategyWrite(path, source string) error {
	file, err := os.CreateTemp(filepath.Dir(path), ".strategy-*")
	if err != nil {
		return err
	}
	name := file.Name()
	defer os.Remove(name)
	if err = file.Chmod(0644); err == nil {
		_, err = file.WriteString(source)
	}
	if err == nil {
		err = file.Sync()
	}
	closeErr := file.Close()
	if err == nil {
		err = closeErr
	}
	if err != nil {
		return err
	}
	return os.Rename(name, path)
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
		return savedStrategy{}, &strategyStoreError{status: 422, code: "STRATEGY_DOCUMENT_INVALID", message: "전략 내용을 확인한 뒤 다시 저장해 주세요.", detail: validation.Document.FirstError}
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
	if exists && (!info.Mode().IsRegular() || info.Mode()&os.ModeSymlink != 0) {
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
