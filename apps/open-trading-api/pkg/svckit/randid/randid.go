// Package randid provides cryptographically random hex IDs and UUIDv4 values.
package randid

import (
	"crypto/rand"
	"encoding/hex"
	"errors"
	"io"
)

// Hex returns nBytes of crypto-random data encoded as lowercase hex.
func Hex(nBytes int) (string, error) {
	if nBytes <= 0 {
		return "", errors.New("randid: byte length must be positive")
	}
	buf := make([]byte, nBytes)
	if _, err := rand.Read(buf); err != nil {
		return "", err
	}
	return hex.EncodeToString(buf), nil
}

// HexFrom reads nBytes from r and encodes them as lowercase hex.
func HexFrom(r io.Reader, nBytes int) (string, error) {
	if nBytes <= 0 {
		return "", errors.New("randid: byte length must be positive")
	}
	buf := make([]byte, nBytes)
	if _, err := io.ReadFull(r, buf); err != nil {
		return "", err
	}
	return hex.EncodeToString(buf), nil
}

// Prefixed returns prefix followed by Hex(nBytes).
func Prefixed(prefix string, nBytes int) (string, error) {
	value, err := Hex(nBytes)
	if err != nil {
		return "", err
	}
	return prefix + value, nil
}

// FormatUUIDv4 formats 16 raw bytes as a canonical UUIDv4 string, setting the
// version and variant bits.
func FormatUUIDv4(raw [16]byte) string {
	raw[6] = (raw[6] & 0x0f) | 0x40
	raw[8] = (raw[8] & 0x3f) | 0x80
	buf := make([]byte, 36)
	hex.Encode(buf[0:8], raw[0:4])
	buf[8] = '-'
	hex.Encode(buf[9:13], raw[4:6])
	buf[13] = '-'
	hex.Encode(buf[14:18], raw[6:8])
	buf[18] = '-'
	hex.Encode(buf[19:23], raw[8:10])
	buf[23] = '-'
	hex.Encode(buf[24:36], raw[10:16])
	return string(buf)
}

// UUIDv4FromReader reads 16 bytes from r and formats them as UUIDv4.
func UUIDv4FromReader(r io.Reader) (string, error) {
	var raw [16]byte
	if _, err := io.ReadFull(r, raw[:]); err != nil {
		return "", err
	}
	return FormatUUIDv4(raw), nil
}

// UUIDv4 returns a crypto-random UUIDv4 string.
func UUIDv4() (string, error) { return UUIDv4FromReader(rand.Reader) }
