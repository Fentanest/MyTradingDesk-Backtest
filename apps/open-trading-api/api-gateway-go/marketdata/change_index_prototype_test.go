package marketdata

import (
	"encoding/json"
	"testing"
)

func TestN16D2AtomicSnapshotOverflowCrashAndFailClosed(t *testing.T) {
	row1 := json.RawMessage([]byte{123, 34, 116, 115, 34, 58, 49, 125})
	row2 := json.RawMessage([]byte{123, 34, 116, 115, 34, 58, 50, 125})
	source := D2SourceDescriptor{SchemaVersion: 1, SourceKind: "equity", Authority: true}
	index := NewD2ChangeIndex(2, 1024)
	if err := index.Apply(source, "upsert", "A", row1); err != nil {
		t.Fatal(err)
	}
	first := index.Snapshot()
	if first.SnapshotRevision != 1 || string(first.Rows["A"]) != string(row1) || first.OverlayStatus != "unavailable" {
		t.Fatal(first)
	}
	if err := index.Apply(source, "upsert", "B", row2); err != nil {
		t.Fatal(err)
	}
	if err := index.Apply(source, "delete", "A", nil); err != nil {
		t.Fatal(err)
	}
	overflow := index.Changes(first.StreamGeneration, first.SnapshotRevision)
	if !overflow.ResetRequired || overflow.OverlayStatus != "unavailable" {
		t.Fatal(overflow)
	}
	restarted := NewD2ChangeIndex(2, 1024)
	afterCrash := restarted.Changes(index.Snapshot().StreamGeneration, 0)
	if !afterCrash.ResetRequired || len(restarted.Snapshot().Rows) != 0 {
		t.Fatal(afterCrash)
	}
	for _, bad := range []D2SourceDescriptor{{SchemaVersion: 0, SourceKind: "equity", Authority: true}, {SchemaVersion: 1, SourceKind: "equity", Authority: false}, {SchemaVersion: 1, SourceKind: "index", Authority: true}} {
		if err := restarted.Apply(bad, "upsert", "X", row1); err == nil {
			t.Fatal("fail-open source", bad)
		}
	}
	if restarted.Snapshot().OverlayStatus != "unavailable" {
		t.Fatal("positive overlay activated")
	}
}
