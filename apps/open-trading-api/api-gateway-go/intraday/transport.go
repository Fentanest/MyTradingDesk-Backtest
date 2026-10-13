package intraday

// N16-only transport: retain raw metadata before the legacy JSON projection.
// Base fields are compacted in the owned read buffer; cloning a full history or
// marshaling RawMessage as a byte-preserving transport was rejected.
import (
	"bytes"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"fmt"
	"io"
	"os"
	"path/filepath"
	"runtime"
	"strings"
	"sync"
)

const EvidenceKey = "intraday_evidence"
const ResultKey = "intraday_evidence_result"

type Transport struct {
	Wire    []byte
	Failure *ProducerResult
	Verdict Result
}

func Unavailable(reason string) Transport {
	p := ProducerResult{Error: reason}
	return Transport{Failure: &p, Verdict: Result{Status: "unavailable", Reason: reason, Slots: []SlotState{}}}
}

var codecOnce sync.Once
var runtimeCodec *Codec
var runtimeCodecError string

func RuntimeCodec() (*Codec, string) {
	codecOnce.Do(func() {
		dir := "/app/contracts"
		if _, e := os.Stat(dir); e != nil {
			_, file, _, _ := runtime.Caller(0)
			dir = filepath.Join(filepath.Dir(file), "../../contracts")
		}
		runtimeCodec, runtimeCodecError = LoadBundle(dir)
	})
	return runtimeCodec, runtimeCodecError
}
func LoadBundle(dir string) (*Codec, string) {
	read := func(name, want string) ([]byte, bool) {
		b, e := os.ReadFile(filepath.Join(dir, name))
		if e != nil {
			return nil, false
		}
		h := sha256.Sum256(b)
		return b, hex.EncodeToString(h[:]) == want
	}
	schema, ok := read("intraday-evidence-v1.schema.json", SchemaSHA256)
	if !ok {
		return nil, "generation_unavailable:policy"
	}
	us, ok := read("us-session-contract.json", USContractSHA256)
	if !ok {
		return nil, "generation_unavailable:slot_contract"
	}
	raw, e := os.ReadFile(filepath.Join(dir, "intraday-evidence-policy-v1.json"))
	if e != nil {
		raw, e = os.ReadFile(filepath.Join(dir, "generated/intraday-evidence-policy-v1.json"))
	}
	var p struct {
		Policy string `json:"policy"`
	}
	if e != nil || json.Unmarshal(raw, &p) != nil || p.Policy != PolicyGeneration {
		return nil, "generation_unavailable:policy"
	}
	c, e := New(schema, us)
	if e != nil {
		return nil, "invalid_producer_context"
	}
	return c, ""
}
func whitespace(b byte) bool { return b == ' ' || b == '\n' || b == '\r' || b == '\t' }
func quotedEnd(b []byte, i int) (int, error) {
	if i >= len(b) || b[i] != '"' {
		return i, fmt.Errorf("object key")
	}
	for i++; i < len(b); i++ {
		if b[i] == '\\' {
			i++
			continue
		}
		if b[i] == '"' {
			return i + 1, nil
		}
	}
	return i, fmt.Errorf("unterminated string")
}
func valueEnd(b []byte, i int) (int, error) {
	if i >= len(b) {
		return i, fmt.Errorf("missing value")
	}
	if b[i] == '"' {
		return quotedEnd(b, i)
	}
	if b[i] != '{' && b[i] != '[' {
		for i < len(b) && b[i] != ',' && b[i] != '}' {
			i++
		}
		j := i
		for j > 0 && whitespace(b[j-1]) {
			j--
		}
		return j, nil
	}
	depth := 0
	for i < len(b) {
		switch b[i] {
		case '"':
			n, e := quotedEnd(b, i)
			if e != nil {
				return i, e
			}
			i = n
			continue
		case '{', '[':
			depth++
		case '}', ']':
			depth--
			if depth == 0 {
				return i + 1, nil
			}
		}
		i++
	}
	return i, fmt.Errorf("unterminated container")
}

// Extract mutates only the caller-owned body buffer. Metadata raw gets one
// bounded copy; other fields keep their original bytes and legacy parser rules.
type span struct{ start, end int }

func Extract(body []byte) ([]byte, Transport, error) { return extract(body, nil) }

// ReadOnly retains the pre-existing decoder's caller-buffer contract. A reader
// over original non-metadata spans replaces a full base-history byte clone.
func ReadOnly(body []byte) (func(any) error, Transport, error) {
	var fields []span
	_, transport, err := extract(body, &fields)
	if err != nil {
		return nil, transport, err
	}
	decode := func(out any) error {
		readers := []io.Reader{strings.NewReader("{")}
		for index, s := range fields {
			if index > 0 {
				readers = append(readers, strings.NewReader(","))
			}
			readers = append(readers, bytes.NewReader(body[s.start:s.end]))
		}
		readers = append(readers, strings.NewReader("}"))
		d := json.NewDecoder(io.MultiReader(readers...))
		if err := d.Decode(out); err != nil {
			return err
		}
		var rest any
		if err := d.Decode(&rest); err != io.EOF {
			return fmt.Errorf("trailing base JSON")
		}
		return nil
	}
	return decode, transport, nil
}
func extract(body []byte, readonly *[]span) ([]byte, Transport, error) {
	// Syntax failure remains the legacy HTTP parse failure. Schema/UTF8/scalar
	// rejection of a syntactically valid optional value is handled separately.
	if !json.Valid(body) {
		return nil, Transport{}, fmt.Errorf("invalid outer JSON")
	}
	fields := []span{}
	raws := map[string][]byte{}
	seen := map[string]bool{}
	invalid := false
	totalMetadata := 0
	i := 0
	for i < len(body) && whitespace(body[i]) {
		i++
	}
	if i >= len(body) || body[i] != '{' {
		return nil, Transport{}, fmt.Errorf("expected object")
	}
	i++
	for {
		for i < len(body) && whitespace(body[i]) {
			i++
		}
		if i >= len(body) {
			return nil, Transport{}, fmt.Errorf("incomplete object")
		}
		if body[i] == '}' {
			i++
			break
		}
		start := i
		end, e := quotedEnd(body, i)
		if e != nil {
			return nil, Transport{}, e
		}
		var key string
		if json.Unmarshal(body[i:end], &key) != nil {
			return nil, Transport{}, fmt.Errorf("key")
		}
		i = end
		for i < len(body) && whitespace(body[i]) {
			i++
		}
		if i >= len(body) || body[i] != ':' {
			return nil, Transport{}, fmt.Errorf("colon")
		}
		i++
		for i < len(body) && whitespace(body[i]) {
			i++
		}
		valueStart := i
		end, e = valueEnd(body, i)
		if e != nil {
			return nil, Transport{}, e
		}
		if end <= valueStart {
			return nil, Transport{}, fmt.Errorf("value")
		}
		if key == EvidenceKey || key == ResultKey {
			if seen[key] {
				invalid = true
			}
			seen[key] = true
			totalMetadata += end - valueStart
			if invalid || totalMetadata > 2097152 {
				invalid = true
			} else {
				raws[key] = append([]byte(nil), body[valueStart:end]...)
			}
		} else {
			fields = append(fields, span{start, end})
		}
		i = end
		for i < len(body) && whitespace(body[i]) {
			i++
		}
		if i < len(body) && body[i] == ',' {
			i++
			j := i
			for j < len(body) && whitespace(body[j]) {
				j++
			}
			if j >= len(body) || body[j] == '}' {
				return nil, Transport{}, fmt.Errorf("trailing comma")
			}
			continue
		}
		if i < len(body) && body[i] == '}' {
			i++
			break
		}
		return nil, Transport{}, fmt.Errorf("separator")
	}
	for i < len(body) && whitespace(body[i]) {
		i++
	}
	if i != len(body) {
		return nil, Transport{}, fmt.Errorf("trailing bytes")
	}
	if readonly != nil {
		*readonly = fields
	}
	if !seen[EvidenceKey] && !seen[ResultKey] {
		return body, Transport{}, nil
	}
	base := body
	if readonly == nil {
		n := 1
		body[0] = '{'
		for j, s := range fields {
			if j > 0 {
				body[n] = ','
				n++
			}
			n += copy(body[n:], body[s.start:s.end])
		}
		body[n] = '}'
		base = body[:n+1]
	}
	if invalid || seen[EvidenceKey] && seen[ResultKey] {
		return base, Unavailable("invalid_evidence"), nil
	}
	if !seen[EvidenceKey] && !seen[ResultKey] {
		return base, Transport{}, nil
	}
	if seen[ResultKey] {
		raw := raws[ResultKey]
		if !scalarJSON(raw) {
			return base, Unavailable("invalid_evidence"), nil
		}
		entries, parseErr := rawEntries(raw)
		owned := map[string]bool{}
		if parseErr != nil {
			return base, Unavailable("invalid_evidence"), nil
		}
		for _, entry := range entries {
			if entry.key == "error" || entry.key == "evidence" {
				if owned[entry.key] {
					return base, Unavailable("invalid_evidence"), nil
				}
				owned[entry.key] = true
			}
		}
		var m map[string]json.RawMessage
		if json.Unmarshal(raw, &m) != nil {
			return base, Unavailable("invalid_evidence"), nil
		}
		var reason string
		if json.Unmarshal(m["error"], &reason) != nil || reason == "" || !bytes.Equal(bytes.TrimSpace(m["evidence"]), []byte("null")) {
			return base, Unavailable("invalid_evidence"), nil
		}
		return base, Unavailable(reason), nil
	}
	codec, err := RuntimeCodec()
	if codec == nil {
		return base, Unavailable(err), nil
	}
	raw := raws[EvidenceKey]
	verdict := codec.Decode(raw, nil)
	if verdict.WireJSON == nil {
		return base, Unavailable(fmt.Sprint(verdict.Reason)), nil
	}
	return base, Transport{Wire: raw, Verdict: verdict}, nil
}
func (t Transport) CheckIdentity(want Object) Transport {
	if t.Wire == nil {
		return t
	}
	id := obj(t.Verdict.Evidence["identity"])
	for k, v := range want {
		if id[k] != v {
			return Unavailable("identity_mismatch")
		}
	}
	return t
}
func Attach(payload map[string]any, t Transport) {
	delete(payload, EvidenceKey)
	delete(payload, ResultKey)
	if t.Wire != nil {
		payload[EvidenceKey] = &t
	} else if t.Failure != nil {
		payload[ResultKey] = &t
	}
}
func FromPayload(p map[string]any) Transport {
	for _, k := range []string{EvidenceKey, ResultKey} {
		if t, ok := p[k].(*Transport); ok && t != nil {
			return *t
		}
	}
	return Transport{}
}
func MarshalPayload(payload map[string]any) ([]byte, error) {
	t := FromPayload(payload)
	base := make(map[string]any, len(payload))
	for k, v := range payload {
		if k != EvidenceKey && k != ResultKey {
			base[k] = v
		}
	}
	b, e := json.Marshal(base)
	if e != nil {
		return nil, e
	}
	key := ""
	var raw []byte
	if t.Wire != nil {
		key = EvidenceKey
		raw = t.Wire
	} else if t.Failure != nil {
		key = ResultKey
		raw, e = json.Marshal(t.Failure)
		if e != nil {
			return nil, e
		}
	}
	if key == "" {
		return b, nil
	}
	out := b[:len(b)-1]
	if len(base) > 0 {
		out = append(out, ',')
	}
	out = append(out, '"')
	out = append(out, key...)
	out = append(out, '"', ':')
	out = append(out, raw...)
	out = append(out, '}')
	return out, nil
}

func (t Transport) CheckRows(kind string, rows any) Transport {
	if t.Wire == nil {
		return t
	}
	r, e := RowsBindingNative(rows)
	if e != nil {
		return Unavailable("invalid_evidence")
	}
	got, e := ResponseBinding(kind, t.Verdict.Evidence, r)
	if e != nil || obj(t.Verdict.Evidence["generation"])["response"] != got {
		return Unavailable("generation_changed")
	}
	return t
}

// These are independently projected base-response facts, not a trusted proof
// context copied from evidence. A mismatch invalidates the optional pairing.
func (t Transport) CheckBase(payload map[string]any) Transport {
	if t.Wire == nil || payload["mode"] != "today" {
		return t
	}
	id := obj(t.Verdict.Evidence["identity"])
	window := obj(payload["window"])
	expected := Object{"symbol": payload["symbol"], "venue": payload["venue"], "trading_date": payload["trading_date"], "from_ts": window["start_ts"], "to_ts": window["end_ts"]}
	for key, want := range expected {
		if id[key] != want {
			return Unavailable("identity_mismatch")
		}
	}
	g := obj(t.Verdict.Evidence["generation"])
	proof := obj(payload["calendar_proof"])
	if g["calendar"] != proof["proof_id"] || g["slot_contract"] != payload["candle_slot_contract_sha256"] {
		return Unavailable("generation_changed")
	}
	source := SourceBinding(obj(payload["source_generation"]))
	var want any
	if source != nil {
		want = *source
	}
	if g["source"] != want {
		return Unavailable("generation_changed")
	}
	return t
}
