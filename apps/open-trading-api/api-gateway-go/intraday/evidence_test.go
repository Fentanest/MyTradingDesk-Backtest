package intraday

// These fixtures and authority are synthetic and offline. No broker, filesystem
// store or production route is used. Expectations are manifest-authored.
import (
	"encoding/json"
	"os"
	"path/filepath"
	"reflect"
	"testing"
)

func TestGoldenContract(t *testing.T) {
	root := os.Getenv("N160A_CONTRACTS")
	if root == "" {
		root = filepath.Join("..", "..", "contracts")
	}
	read := func(p string) []byte {
		b, e := os.ReadFile(p)
		if e != nil {
			t.Fatal(e)
		}
		return b
	}
	c, e := New(read(filepath.Join(root, "intraday-evidence-v1.schema.json")), read(filepath.Join(root, "us-session-contract.json")))
	if e != nil {
		t.Fatal(e)
	}
	var m Object
	if e = json.Unmarshal(read(filepath.Join(root, "fixtures/intraday-evidence-v1/manifest.json")), &m); e != nil {
		t.Fatal(e)
	}
	var incoming Object
	if p := os.Getenv("N160A_INCOMING"); p != "" {
		if e = json.Unmarshal(read(p), &incoming); e != nil {
			t.Fatal(e)
		}
	}
	out := Object{}
	cases := list(m["cases"])
	if len(cases) == 0 {
		t.Fatal("zero cases")
	}
	for _, v := range cases {
		item := obj(v)
		name := str(item["id"])
		t.Run(name, func(t *testing.T) {
			var raw []byte
			if p := str(item["wire"]); p != "" {
				raw = read(filepath.Join(root, "fixtures/intraday-evidence-v1", p))
			}
			original := raw
			if incoming != nil {
				raw = nil
				if p, ok := obj(incoming[name])["wire_json"].(string); ok {
					raw = []byte(p)
				}
			}
			var actual any
			if p := obj(item["producer"]); p != nil {
				actual = c.Unknown(p)
			} else if h := obj(item["hash"]); h != nil {
				actual = Object{"slot_id": SlotID(obj(h["identity"]), obj(h["slot"]), obj(h["generation"]))}
			} else {
				actual = c.Decode(raw, obj(item["context"]))
			}
			b, e := json.Marshal(actual)
			if e != nil {
				t.Fatal(e)
			}
			var got Object
			if e = json.Unmarshal(b, &got); e != nil {
				t.Fatal(e)
			}
			if incoming == nil || item["producer"] != nil || item["hash"] != nil || raw != nil {
				for k, want := range obj(item["expect"]) {
					if !reflect.DeepEqual(got[k], want) {
						t.Errorf("%s: got %v want %v", k, got[k], want)
					}
				}
			}
			if incoming == nil && got["wire_json"] != nil && got["wire_json"] != string(original) {
				t.Error("raw roundtrip changed")
			}
			out[name] = got
		})
	}
	if p := os.Getenv("N160A_OUTPUT"); p != "" {
		b, e := json.Marshal(out)
		if e != nil {
			t.Fatal(e)
		}
		if e = os.WriteFile(p, b, 0600); e != nil {
			t.Fatal(e)
		}
	}
	t.Logf("selected=%d passed=%d failed=%t skipped=0", len(cases), len(cases), t.Failed())
}
