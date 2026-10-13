package handlers

// The same immutable ledger/raw/expected fixture is read by the Rust acceptance
// suite. Comparing only state would miss noncanonical surviving proof IDs.
import (
	"bytes"
	"encoding/json"
	"errors"
	"os"
	"path/filepath"
	"testing"
)

func TestN14AReaderParity(t *testing.T) {
	var bundle struct {
		Files map[string]string `json:"files"`
		Cases []struct {
			Name     string             `json:"name"`
			Ledger   json.RawMessage    `json:"ledger"`
			Changes  map[string]*string `json:"changes"`
			Expected json.RawMessage    `json:"expected"`
			Writer   string             `json:"expected_writer_revision"`
		} `json:"cases"`
	}
	raw, err := os.ReadFile(filepath.Join("..", "..", "contracts", "fixtures", "market-calendar", "reader-parity.json"))
	if err != nil {
		t.Fatal(err)
	}
	if err = json.Unmarshal(raw, &bundle); err != nil {
		t.Fatal(err)
	}
	if len(bundle.Cases) != 20 {
		t.Fatalf("parity cases=%d", len(bundle.Cases))
	}
	for _, tc := range bundle.Cases {
		t.Run(tc.Name, func(t *testing.T) {
			root := t.TempDir()
			service := NewMarketCalendarService(&Deps{DataRoot: root})
			for path, content := range bundle.Files {
				if err := writeCalendarBytesAtomic(filepath.Join(root, path), []byte(content)); err != nil {
					t.Fatal(err)
				}
			}
			for path, content := range tc.Changes {
				if content == nil {
					err = os.Remove(filepath.Join(root, path))
				} else {
					err = os.WriteFile(filepath.Join(root, path), []byte(*content), 0o600)
				}
				if err != nil {
					t.Fatal(err)
				}
			}
			if err := writeCalendarBytesAtomic(filepath.Join(service.root, "market-ledger.json"), tc.Ledger); err != nil {
				t.Fatal(err)
			}
			ledger, err := service.readMarketLedger()
			if err != nil {
				t.Fatal(err)
			}
			if len(ledger.Entries) != 1 || ledger.WriterRevision != tc.Writer {
				t.Fatalf("ledger identity=%+v", ledger)
			}
			actual, _ := json.Marshal(ledger.Entries[0])
			var got, want any
			if err := json.Unmarshal(actual, &got); err != nil {
				t.Fatal(err)
			}
			if err := json.Unmarshal(tc.Expected, &want); err != nil {
				t.Fatal(err)
			}
			a, _ := json.Marshal(got)
			b, _ := json.Marshal(want)
			if !bytes.Equal(a, b) {
				t.Fatalf("actual=%s\nexpected=%s", a, b)
			}
		})
	}
}

func TestN14AReaderPropagatesRawPermissionError(t *testing.T) {
	var bundle struct {
		Files map[string]string `json:"files"`
		Cases []struct {
			Ledger json.RawMessage `json:"ledger"`
		} `json:"cases"`
	}
	raw, err := os.ReadFile(filepath.Join("..", "..", "contracts", "fixtures", "market-calendar", "reader-parity.json"))
	if err != nil {
		t.Fatal(err)
	}
	if err = json.Unmarshal(raw, &bundle); err != nil {
		t.Fatal(err)
	}
	root := t.TempDir()
	service := NewMarketCalendarService(&Deps{DataRoot: root})
	for path, content := range bundle.Files {
		if err := writeCalendarBytesAtomic(filepath.Join(root, path), []byte(content)); err != nil {
			t.Fatal(err)
		}
	}
	if err := writeCalendarBytesAtomic(filepath.Join(service.root, "market-ledger.json"), bundle.Cases[0].Ledger); err != nil {
		t.Fatal(err)
	}
	for _, path := range []string{filepath.Join(service.root, "provider-raw", "b3e6cb4e846fd717d1e11f1c2138cf83ea5bb7e702c77e3765dd1cdfa2289367.json"), filepath.Join(service.root, "provider-cache", "finnhub-us-holiday", "20260907.json")} {
		if err := os.Chmod(path, 0); err != nil {
			t.Fatal(err)
		}
		_, readErr := service.readMarketLedger()
		restoreErr := os.Chmod(path, 0o600)
		if restoreErr != nil {
			t.Fatal(restoreErr)
		}
		if !os.IsPermission(readErr) && !errors.Is(readErr, os.ErrPermission) {
			t.Fatalf("reader suppressed EACCES: %v", readErr)
		}
	}
}
