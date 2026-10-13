package intraday

// N16 production tests use only committed synthetic bytes and temporary bundle
// copies. No broker, account, application environment or operational data.
import (
	"bytes"
	"encoding/hex"
	"encoding/json"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"testing"
)

func productionFixture(t *testing.T, id string) Object {
	t.Helper()
	b, e := os.ReadFile(filepath.Join("../../contracts/fixtures/intraday-evidence-v1/production", id+".json"))
	if e != nil {
		t.Fatal(e)
	}
	var v Object
	if json.Unmarshal(b, &v) != nil {
		t.Fatal("fixture")
	}
	return v
}
func productionWire(t *testing.T) []byte {
	t.Helper()
	b, e := os.ReadFile("../../contracts/fixtures/intraday-evidence-v1/unknown-valid.json")
	if e != nil {
		t.Fatal(e)
	}
	return bytes.TrimSpace(b)
}
func TestN160aBinding(t *testing.T) {
	for _, id := range []string{"B01", "B02", "B03", "B04", "B05", "B06", "B07", "B08"} {
		t.Run(id, func(t *testing.T) {
			f := productionFixture(t, id)
			var b bytes.Buffer
			if e := EncodeBinding(f["input"], &b); e != nil {
				t.Fatal(e)
			}
			if hex.EncodeToString(b.Bytes()) != f["encoding_hex"] {
				t.Fatal("encoding mismatch")
			}
			h, e := BindingHash(f["input"])
			if e != nil || h != f["hash"] {
				t.Fatal("hash mismatch")
			}
			switch id {
			case "B03", "B04":
				g := obj(f["input"])
				a := g["store"].([]any)
				first := SourceBinding(g)
				a[0], a[1] = a[1], a[0]
				second := SourceBinding(g)
				if first == nil || second == nil || *first != *second {
					t.Fatal("source order")
				}
				g["store"] = append(a, a[0])
				third := SourceBinding(g)
				if third == nil || *third == *first {
					t.Fatal("duplicate lost")
				}
			case "B05":
				rows := f["input"].([]any)
				a, _ := RowsBinding(rows)
				rows[0], rows[1] = rows[1], rows[0]
				b, _ := RowsBinding(rows)
				if a == b {
					t.Fatal("row order lost")
				}
			case "B06", "B07":
				e := obj(f["input"])
				a, _ := ResponseBinding("fixture", e, "rows")
				e["as_of_ts"] = e["as_of_ts"].(float64) + 1
				b, _ := ResponseBinding("fixture", e, "rows")
				if a == b {
					t.Fatal("acquisition lost")
				}
			case "B08":
				raw, err := os.ReadFile("../../contracts/generated/intraday-evidence-policy-v1.json")
				if err != nil {
					t.Fatal(err)
				}
				var p Object
				json.Unmarshal(raw, &p)
				h, err := BindingHash([]any{"intraday-policy.v1", p["inputs"]})
				if err != nil || h != PolicyGeneration || h != p["policy"] {
					t.Fatal("policy inputs not bound")
				}
			}
		})
	}
}
func TestN160aProductionTransport(t *testing.T) {
	wire := productionWire(t)
	valid := func(raw []byte) []byte {
		return append(append([]byte(`{"candles":[{"ts":1}],"intraday_evidence":`), raw...), '}')
	}
	cases := []struct {
		id     string
		body   []byte
		reason string
		raw    bool
	}{
		{"T01", valid(wire), "", true},
		{"T02", valid(append(append([]byte(nil), wire[:len(wire)-1]...), []byte(",\"future\":\"\xff\"}")...)), "invalid_evidence", false},
		{"T03", []byte(`{"candles":[1],"intraday_evidence":null,"intraday_\u0065vidence":null}`), "invalid_evidence", false},
		{"T04", []byte(`{"candles":[1],"intraday_evidence_result":{"error":"x","error":"y","evidence":null}}`), "invalid_evidence", false},
		{"T05", valid(append(append([]byte(nil), wire[:len(wire)-1]...), []byte(`, "future":1e400, "future":1e-400}`)...)), "", true},
		{"T06", []byte(`{"candles":[],"history":"` + strings.Repeat("x", 2097160) + `","intraday_evidence_result":{"error":"range_not_supported","evidence":null}}`), "range_not_supported", false},
		{"T07", valid([]byte(strings.Repeat("[", 129) + "0" + strings.Repeat("]", 129))), "invalid_evidence", false},
		{"T08", []byte(`{"candles":[1],"intraday_evidence_result":{"error":"generation_unavailable:calendar","evidence":null}}`), "generation_unavailable:calendar", false},
	}
	for _, c := range cases {
		t.Run(c.id, func(t *testing.T) {
			productionFixture(t, c.id)
			base, tr, e := Extract(append([]byte(nil), c.body...))
			if e != nil {
				t.Fatal(e)
			}
			var p Object
			if json.Unmarshal(base, &p) != nil || p["candles"] == nil {
				t.Fatal("base lost")
			}
			if c.raw {
				if tr.Wire == nil || tr.Verdict.Status != "unavailable" || tr.Verdict.Reason != "context_unavailable" {
					t.Fatalf("wire verdict %#v", tr)
				}
				Attach(p, tr)
				out, e := MarshalPayload(p)
				if e != nil || !bytes.Contains(out, tr.Wire) {
					t.Fatal("raw bytes changed")
				}
			} else if tr.Failure == nil || tr.Failure.Error != c.reason {
				t.Fatalf("failure %#v", tr)
			}
		})
	}
	for _, raw := range []string{`{"error":"\ud800","evidence":null}`, `{"error":null,"evidence":null}`, `null`, `{}`, `{"error":"x","evidence":null,"evidence":null}`} {
		body := []byte(`{"candles":[],"intraday_evidence_result":` + raw + `}`)
		_, tr, e := Extract(body)
		if e != nil || tr.Failure == nil || tr.Failure.Error != "invalid_evidence" {
			t.Fatalf("bad companion accepted %s", raw)
		}
	}
	_, absent, e := Extract([]byte(`{"candles":[]}`))
	if e != nil || absent.Wire != nil || absent.Failure != nil {
		t.Fatal("old server changed")
	}
}
func TestN160aProductionRawCacheRace(t *testing.T) {
	_, tr, e := Extract(append(append([]byte(`{"candles":[],"intraday_evidence":`), productionWire(t)...), '}'))
	if e != nil {
		t.Fatal(e)
	}
	p := Object{"candles": []any{}}
	Attach(p, tr)
	want, _ := MarshalPayload(p)
	var wg sync.WaitGroup
	for i := 0; i < 16; i++ {
		wg.Add(1)
		go func() {
			defer wg.Done()
			for j := 0; j < 20; j++ {
				got, e := MarshalPayload(p)
				if e != nil || !bytes.Equal(got, want) {
					t.Error("cache mutation")
				}
			}
		}()
	}
	wg.Wait()
}
func TestN160aProductionBundle(t *testing.T) {
	c, e := LoadBundle("../../contracts")
	if c == nil || e != "" {
		t.Fatal(e)
	}
	for _, id := range []string{"G02", "G03"} {
		t.Run(id, func(t *testing.T) {
			productionFixture(t, id)
			dir := t.TempDir()
			for _, name := range []string{"intraday-evidence-v1.schema.json", "us-session-contract.json"} {
				b, _ := os.ReadFile(filepath.Join("../../contracts", name))
				os.WriteFile(filepath.Join(dir, name), b, 0600)
			}
			b, _ := os.ReadFile("../../contracts/generated/intraday-evidence-policy-v1.json")
			os.WriteFile(filepath.Join(dir, "intraday-evidence-policy-v1.json"), b, 0600)
			if id == "G02" {
				os.WriteFile(filepath.Join(dir, "intraday-evidence-v1.schema.json"), []byte("{}"), 0600)
			} else {
				os.Remove(filepath.Join(dir, "us-session-contract.json"))
			}
			if c, e := LoadBundle(dir); c != nil || e == "" {
				t.Fatal("bad bundle accepted")
			}
		})
	}
}
func TestN160aProductionCallerBufferOwnership(t *testing.T) {
	original := []byte(" { \"candles\" : [1,2] } \n")
	saved := append([]byte(nil), original...)
	out, _, e := Extract(original)
	if e != nil || !bytes.Equal(original, saved) || !bytes.Equal(out, saved) {
		t.Fatal("absent buffer mutated")
	}
	for _, raw := range []string{string(productionWire(t)), "null"} {
		body := []byte(` {"candles":[1,2], "intraday_evidence":` + raw + `} `)
		saved := append([]byte(nil), body...)
		for i := 0; i < 2; i++ {
			decode, _, e := ReadOnly(body)
			if e != nil {
				t.Fatal(e)
			}
			var p Object
			if e = decode(&p); e != nil || len(p["candles"].([]any)) != 2 {
				t.Fatal("readonly base failed", e)
			}
			if !bytes.Equal(body, saved) {
				t.Fatal("present buffer mutated")
			}
		}
	}
}

func TestN160aProductionOuterSyntaxFailure(t *testing.T) {
	for _, raw := range []string{`[}`, `NaN`, `{"a":1,}`, `{"a":"\q"}`, `01`} {
		body := []byte(`{"candles":[1],"intraday_evidence":` + raw + `}`)
		if json.Valid(body) {
			t.Fatal("invalid fixture")
		}
		if _, _, err := Extract(append([]byte(nil), body...)); err == nil {
			t.Fatalf("Extract accepted %s", raw)
		}
		if _, _, err := ReadOnly(body); err == nil {
			t.Fatalf("ReadOnly accepted %s", raw)
		}
	}
}
