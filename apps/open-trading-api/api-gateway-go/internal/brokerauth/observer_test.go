package brokerauth

import "testing"

func TestCredentialObserver(t *testing.T) {
	var observer CredentialObserver
	observer.ObserveCredential("x", "token", "success") // nil observer is a no-op
	var got string
	observer.SetCredentialObserver(func(label, op, result string) {
		got = label + "|" + op + "|" + result
	})
	observer.ObserveCredential("kiwoom:prod", "token", "success")
	if got != "kiwoom:prod|token|success" {
		t.Fatalf("observer got %q", got)
	}
}
