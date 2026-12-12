package handlers

import (
	"encoding/json"
	"os"
	"path/filepath"
	"strings"
	"unicode"
)

// isNewYorkDST 는 삭제했다. 유일한 용도가 "KST 로 인코딩된 미장 시간표를 계절마다
// 밀어 주는 것" 이었고, 그 분기가 상수 일부에만 걸려 있던 것이 겨울 정규장 1시간
// 오차의 원인이었다. 미장 경계는 이제 ussession 의 ET 표에서만 나오므로 서머타임
// 분기 자체가 불필요하다 — 되살리지 말 것.

func sanitizeTrendPathSegment(value string) string {
	trimmed := strings.TrimSpace(value)
	if trimmed == "" || strings.Trim(trimmed, ".") == "" {
		return "default"
	}
	replacer := strings.NewReplacer("/", "_", "\\", "_", ":", "_", "..", "_")
	cleaned := strings.Map(func(r rune) rune {
		if unicode.IsControl(r) {
			return -1
		}
		return r
	}, replacer.Replace(trimmed))
	if cleaned == "" || strings.Trim(cleaned, ".") == "" {
		return "default"
	}
	return cleaned
}

func writeJSONAtomically(path string, payload any) error {
	raw, err := json.MarshalIndent(payload, "", "  ")
	if err != nil {
		return err
	}
	dir := filepath.Dir(path)
	if err := os.MkdirAll(dir, 0o755); err != nil {
		return err
	}
	tmp, err := os.CreateTemp(dir, ".tmp-*")
	if err != nil {
		return err
	}
	tmpName := tmp.Name()
	if _, err := tmp.Write(raw); err != nil {
		_ = tmp.Close()
		_ = os.Remove(tmpName)
		return err
	}
	if err := tmp.Sync(); err != nil {
		_ = tmp.Close()
		_ = os.Remove(tmpName)
		return err
	}
	if err := tmp.Close(); err != nil {
		_ = os.Remove(tmpName)
		return err
	}
	if err := os.Chmod(tmpName, 0o644); err != nil {
		_ = os.Remove(tmpName)
		return err
	}
	if err := os.Rename(tmpName, path); err != nil {
		_ = os.Remove(tmpName)
		return err
	}
	return nil
}

func defaultDataRootValue(root string) string {
	if strings.TrimSpace(root) != "" {
		return root
	}
	return "/app/data"
}
