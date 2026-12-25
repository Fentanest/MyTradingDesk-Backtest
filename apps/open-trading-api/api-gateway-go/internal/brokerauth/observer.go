package brokerauth

import "sync"

// CredentialObserver stores the shared credential-outcome callback used by the
// broker clients. The observer never receives paths, payloads, raw errors,
// tokens, or app keys.
type CredentialObserver struct {
	mu sync.RWMutex
	fn func(logicalCredential, operationClass, resultClass string)
}

// SetCredentialObserver replaces the current callback.
func (o *CredentialObserver) SetCredentialObserver(observer func(logicalCredential, operationClass, resultClass string)) {
	o.mu.Lock()
	defer o.mu.Unlock()
	o.fn = observer
}

// ObserveCredential emits one sanitized outcome to the installed callback.
func (o *CredentialObserver) ObserveCredential(logicalCredential, operationClass, resultClass string) {
	o.mu.RLock()
	observer := o.fn
	o.mu.RUnlock()
	if observer != nil {
		observer(logicalCredential, operationClass, resultClass)
	}
}
