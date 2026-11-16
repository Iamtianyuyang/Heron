package main

import (
	"os"
	"path/filepath"
	"strings"
	"testing"
)

// A fresh checkout on Windows converts text to CRLF unless attributes say otherwise, and gofmt -l then reports every Go file.
func TestGoFilesUseLFInFreshCheckouts(t *testing.T) {
	data, err := os.ReadFile(filepath.Join("..", "..", ".gitattributes"))
	if err != nil {
		t.Fatalf("Go files need LF in fresh checkouts; add '*.go text eol=lf' to .gitattributes: %v", err)
	}
	for _, line := range strings.Split(string(data), "\n") {
		fields := strings.Fields(line)
		if len(fields) >= 2 && fields[0] == "*.go" && strings.Contains(line, "text") && strings.Contains(line, "eol=lf") {
			return
		}
	}
	t.Fatal("Go files need LF in fresh checkouts; add '*.go text eol=lf' to .gitattributes")
}
