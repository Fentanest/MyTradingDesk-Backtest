package main

import (
	"context"
	"fmt"
	"os"
	"path/filepath"
	"reflect"
	"strings"
	"testing"
)

// The actual startup constructor must reject every old order/account contract
// before readiness, token acquisition, or an HTTP transport can be reached.
func TestCandleStartupHasNoOrderRuntimeOrContracts(t *testing.T) {
	t.Setenv("LS_COORDINATOR_AUTH_REQUIRED", "false")
	t.Setenv("LS_PROD_APP", "")
	t.Setenv("LS_PROD_SEC", "")
	root := t.TempDir()
	coordinator := NewCoordinator(filepath.Join(root, "ls-request-ledger.jsonl"), nil)
	defer coordinator.Close()
	egress, err := NewCandleEgress(coordinator, root)
	if err != nil {
		t.Fatal(err)
	}
	for _, field := range []string{"orderGuard", "n18Book", "orderJournal"} {
		if _, exists := reflect.TypeOf(egress).Elem().FieldByName(field); exists {
			t.Fatalf("WTS runtime field remains: %s", field)
		}
	}
	egress.http = nil // Any accidental token/REST send fails this test.
	blocked := []string{"CSPAT00601", "CSPAT00701", "CSPAT00801", "COSAT00301", "COSAT00311", "CSPAQ12200", "t0424", "t0425", "COSAQ00102", "COSOQ00201", "COSOQ02701"}
	for _, tr := range blocked {
		if _, err := egress.Execute(context.Background(), ExecuteRequest{TR: tr}); err == nil || !strings.Contains(err.Error(), "no transport allowlist entry") {
			t.Fatalf("%s was admitted: %v", tr, err)
		}
	}
	for _, tr := range blocked {
		if _, ok := officialTRContracts()[tr]; ok {
			t.Fatalf("order/account TR %s remains in the official contract table", tr)
		}
	}
	for tr, contract := range officialTRContracts() {
		if strings.Contains(contract.Path, "/order") || strings.Contains(contract.Path, "/accno") {
			t.Fatalf("official order/account path remains: %s %+v", tr, contract)
		}
	}
	for tr, contract := range egress.contracts {
		if strings.Contains(contract.Path, "/order") || strings.Contains(contract.Path, "/accno") {
			t.Fatalf("WTS contract installed: %s %+v", tr, contract)
		}
	}
	for _, tr := range []string{"t8451", "t8452", "g3203", "g3204", "t1702", "t8436", "t8424", "t1665"} {
		if _, ok := egress.contracts[tr]; !ok {
			t.Fatalf("lost candle/investor/master contract %s", tr)
		}
	}
}

func TestReviewThreePrincipalReadiness(t *testing.T) {
	t.Setenv("LS_EGRESS_FIREWALL_STATE_REQUIRED", "false") // isolate auth; no host access
	root := t.TempDir()
	paths := []string{}
	for _, caller := range []string{"api-gateway", "core-engine", "ingestion"} {
		path := filepath.Join(root, caller+".key")
		if err := os.WriteFile(path, []byte(strings.Repeat(caller, 32)), 0600); err != nil {
			t.Fatal(err)
		}
		paths = append(paths, caller+"="+path)
	}
	t.Setenv("LS_COORDINATOR_AUTH_REQUIRED", "true")
	t.Setenv("LS_COORDINATOR_AUTH_KEYS", strings.Join(paths, ","))
	credentials := t.TempDir()
	for n := 1; n <= 3; n++ {
		for _, field := range []string{"app", "sec"} {
			name := fmt.Sprintf("ls-prod-%s-%d", field, n)
			if err := os.WriteFile(filepath.Join(credentials, name), []byte(name), 0600); err != nil {
				t.Fatal(err)
			}
		}
	}
	t.Setenv("LS_COORDINATOR_CREDENTIALS_DIR", credentials)
	coordinator := NewCoordinator(filepath.Join(root, "ls-request-ledger.jsonl"), nil)
	defer coordinator.Close()
	egress, err := NewCandleEgress(coordinator, root)
	if err != nil {
		t.Fatal(err)
	}
	if err := egress.Ready(); err != nil {
		t.Fatalf("three collection principals cannot become ready: %v", err)
	}
	if len(egress.authSecrets) != 3 || len(egress.pool.keys) != 3 {
		t.Fatal("collection auth/key ownership differs")
	}
	if egress.Authenticate([]byte(`{}`), "00", "ls-market-feed") {
		t.Fatal("removed feed authenticated")
	}
	delete(egress.authSecrets, "ingestion")
	if err := egress.Ready(); err == nil {
		t.Fatal("missing required principal passed readiness")
	}
	if err := os.Symlink(filepath.Join(credentials, "ls-prod-app-1"), filepath.Join(credentials, "ls-prod-sec-3-link")); err != nil {
		t.Fatal(err)
	}
	if _, err := loadCollectionCredentialFiles(credentials); err == nil {
		t.Fatal("unallowlisted credential accepted")
	}
}
