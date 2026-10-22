package handlers

import (
	"encoding/json"
	"os"
	"path/filepath"
	"testing"
)

func fixtureBytes(t *testing.T, trID, scenario string) []byte {
	t.Helper()

	path := filepath.Join("..", "..", "tests", "fixtures", "kis", trID, scenario+".json")
	body, err := os.ReadFile(path)
	if err != nil {
		t.Fatalf("read fixture %s: %v", path, err)
	}
	return body
}

func TestCapturedQuoteFixturesExposeSuccessfulPayloads(t *testing.T) {
	t.Parallel()

	type fixtureExpectation struct {
		trID         string
		scenario     string
		requiredKeys []string
	}

	fixtures := []fixtureExpectation{
		{trID: "FHKST03010100", scenario: "success", requiredKeys: []string{"output2"}},
		{trID: "FHKST03010230", scenario: "success", requiredKeys: []string{"output2"}},
		{trID: "FHKST03010200", scenario: "success", requiredKeys: []string{"output2"}},
		{trID: "HHDFS00000300", scenario: "success", requiredKeys: []string{"output"}},
		{trID: "HHDFS76950200", scenario: "success", requiredKeys: []string{"output2"}},
	}

	for _, fixture := range fixtures {
		fixture := fixture
		t.Run(fixture.trID, func(t *testing.T) {
			t.Parallel()

			var payload map[string]any
			if err := json.Unmarshal(fixtureBytes(t, fixture.trID, fixture.scenario), &payload); err != nil {
				t.Fatalf("unmarshal fixture %s/%s: %v", fixture.trID, fixture.scenario, err)
			}
			if payload["rt_cd"] != "0" {
				t.Fatalf("fixture %s/%s rt_cd=%v", fixture.trID, fixture.scenario, payload["rt_cd"])
			}
			for _, key := range fixture.requiredKeys {
				value, ok := payload[key]
				if !ok {
					t.Fatalf("fixture %s/%s missing %s", fixture.trID, fixture.scenario, key)
				}
				switch typed := value.(type) {
				case []any:
					if len(typed) == 0 {
						t.Fatalf("fixture %s/%s has empty %s", fixture.trID, fixture.scenario, key)
					}
				case map[string]any:
					if len(typed) == 0 {
						t.Fatalf("fixture %s/%s has empty %s", fixture.trID, fixture.scenario, key)
					}
				}
			}
		})
	}
}
