package orderguard

// Duplicate keys and case aliases must be rejected before decoding into maps;
// checking a map after unmarshal irreversibly loses that evidence.
import (
	"bytes"
	"encoding/json"
	"fmt"
	"io"
	"strings"
)

func StrictJSON(raw []byte) error {
	d := json.NewDecoder(bytes.NewReader(raw))
	d.UseNumber()
	var walk func() error
	walk = func() error {
		t, e := d.Token()
		if e != nil {
			return e
		}
		delim, ok := t.(json.Delim)
		if !ok {
			return nil
		}
		switch delim {
		case '{':
			seen := map[string]bool{}
			for d.More() {
				k, e := d.Token()
				if e != nil {
					return e
				}
				s, ok := k.(string)
				if !ok {
					return Invalid()
				}
				// Broker and control protocol field names are ASCII. Unicode folding
				// (notably long-s/Kelvin) can otherwise alias encoding/json fields.
				for _, r := range s {
					if r > 127 {
						return Invalid()
					}
				}
				s = strings.ToLower(s)
				if seen[s] {
					return fmt.Errorf("duplicate or aliased JSON key")
				}
				seen[s] = true
				if e = walk(); e != nil {
					return e
				}
			}
		case '[':
			for d.More() {
				if e = walk(); e != nil {
					return e
				}
			}
		default:
			return Invalid()
		}
		_, e = d.Token()
		return e
	}
	if e := walk(); e != nil {
		return e
	}
	if _, e := d.Token(); e != io.EOF {
		return Invalid()
	}
	return nil
}
func StrictDecode(raw []byte, v any) error {
	if err := StrictJSON(raw); err != nil {
		return err
	}
	d := json.NewDecoder(bytes.NewReader(raw))
	d.DisallowUnknownFields()
	return d.Decode(v)
}
