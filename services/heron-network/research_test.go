package main

import (
	"io"
	"net/http"
	"strings"
	"testing"
)

type researchTransport func(*http.Request) (*http.Response, error)

func (f researchTransport) RoundTrip(req *http.Request) (*http.Response, error) { return f(req) }
func TestResearchRead(t *testing.T) {
	hits := 0
	client := &http.Client{Transport: researchTransport(func(req *http.Request) (*http.Response, error) {
		hits++
		if req.URL.String() != "https://arxiv.org/pdf/2006.11239v2" {
			t.Fatal(req.URL)
		}
		return &http.Response{StatusCode: 200, ContentLength: pdfChunk + 5, Body: io.NopCloser(strings.NewReader("%PDF-" + strings.Repeat("a", pdfChunk)))}, nil
	})}
	var cache researchCache
	for _, query := range []string{"file:///test", "2006.11239?x=1", "github:../repo", "github:foo/../tmp", "github:/root"} {
		if _, err := cache.lookup(client, query, 0); err == nil {
			t.Fatal("accepted", query)
		}
	}
	if hits != 0 {
		t.Fatal("unexpected network request")
	}
	data, err := cache.lookup(client, "2006.11239v2", 0)
	if err != nil || data.(map[string]any)["next"] != pdfChunk {
		t.Fatal("missing first chunk")
	}
	if _, err = cache.lookup(client, "2006.11239v1", pdfChunk); err == nil {
		t.Fatal("mixed editions")
	}
	if _, err = cache.lookup(client, "2006.11239v2", pdfChunk); err != nil || cache.paper != nil || hits != 1 {
		t.Fatal("failed to release cache")
	}
}
func TestRejectResearchRedirect(t *testing.T) {
	client := &http.Client{Transport: researchTransport(func(req *http.Request) (*http.Response, error) {
		return &http.Response{StatusCode: 302, Body: io.NopCloser(strings.NewReader("")), Header: http.Header{"Location": []string{"http://localhost/"}}}, nil
	})}
	var cache researchCache
	if _, err := cache.lookup(client, "2006.11239", 0); err == nil {
		t.Fatal("redirect must fail")
	}
}
