package main

import (
	"fmt"
	"io"
	"os"
	"path/filepath"
	"strings"
	"syscall"

	"github.com/fentanest/mytradingdesk/pkg/svckit/fsutil"
)

// U7: the candle coordinator owns only numbered LS collection files. Reuse
// existing pool slots without copying credentials into process environment.

func loadCollectionCredentialFiles(root string) ([]lsWSKey, error) {
	info, err := os.Lstat(root)
	if err != nil {
		return nil, err
	}
	if fsutil.RejectSymlink(root) != nil || !info.IsDir() {
		return nil, fmt.Errorf("LS credential directory is not a real directory")
	}
	entries, err := os.ReadDir(root)
	if err != nil {
		return nil, err
	}
	values := map[string]string{}
	allowed := map[string]bool{}
	for n := 1; n <= 3; n++ {
		for _, field := range []string{"app", "sec"} {
			allowed[fmt.Sprintf("ls-prod-%s-%d", field, n)] = true
		}
	}
	for _, entry := range entries {
		name := entry.Name()
		if !allowed[name] {
			return nil, fmt.Errorf("LS credential filename is not allowlisted: %s", name)
		}
		fd, err := syscall.Open(filepath.Join(root, name), syscall.O_RDONLY|syscall.O_CLOEXEC|syscall.O_NOFOLLOW, 0)
		if err != nil {
			return nil, fmt.Errorf("open LS credential safely %s: %w", name, err)
		}
		file := os.NewFile(uintptr(fd), name)
		info, err := file.Stat()
		if err != nil || !info.Mode().IsRegular() || (info.Mode().Perm() != 0600 && info.Mode().Perm() != 0640) {
			file.Close()
			return nil, fmt.Errorf("LS credential must be regular with mode 0600/0640: %s", name)
		}
		payload, err := io.ReadAll(io.LimitReader(file, 65537))
		file.Close()
		if err != nil || len(payload) > 65536 || strings.TrimSpace(string(payload)) == "" {
			return nil, fmt.Errorf("invalid LS credential file: %s", name)
		}
		values[name] = strings.TrimSpace(string(payload))
	}
	keys := []lsWSKey{}
	for n := 1; n <= 3; n++ {
		app, sec := values[fmt.Sprintf("ls-prod-app-%d", n)], values[fmt.Sprintf("ls-prod-sec-%d", n)]
		if app != "" || sec != "" {
			keys = append(keys, lsWSKey{Index: n, App: app, Sec: sec})
		}
	}
	return keys, nil
}

const maxLSWSKeys = 3

type lsWSKey struct {
	Index int
	Name  string
	App   string
	Sec   string
}

func (k lsWSKey) active() bool { return k.App != "" && k.Sec != "" }

// loadLSWSKeys reads LS_WS_APP_n / LS_WS_SEC_n / LS_WS_NAME_n for n=1..3. A key
// with only one half is kept as inactive so the operator sees it, never used.
func loadLSWSKeys(getenv func(string) string) []lsWSKey {
	keys := make([]lsWSKey, 0, maxLSWSKeys)
	for n := 1; n <= maxLSWSKeys; n++ {
		app := strings.TrimSpace(getenv(fmt.Sprintf("LS_WS_APP_%d", n)))
		sec := strings.TrimSpace(getenv(fmt.Sprintf("LS_WS_SEC_%d", n)))
		if app == "" && sec == "" {
			continue
		}
		// An empty name stays empty: the feed numbers keys for the page (order
		// key LS #1, extra keys from #2) and appends a given name.
		name := strings.TrimSpace(getenv(fmt.Sprintf("LS_WS_NAME_%d", n)))
		keys = append(keys, lsWSKey{Index: n, Name: name, App: app, Sec: sec})
	}
	return keys
}
