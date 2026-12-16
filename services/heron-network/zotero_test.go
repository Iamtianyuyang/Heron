package main

import (
	"encoding/json"
	"io"
	"net/http"
	"strings"
	"testing"
)

func TestZoteroLocalSearch(t *testing.T) {
	payload := `[{"key":"A1","data":{"itemType":"journalArticle","title":"DDPM","creators":[{"creatorType":"author","lastName":"Ho"}],"tags":[{"tag":"AI"}],"extra":"secret","abstractNote":"secret"}},{"key":"A2","data":{"itemType":"note","title":"secret","note":"secret"}}]`
	status := 200
	calls := 0
	client := &http.Client{Transport: researchTransport(func(req *http.Request) (*http.Response, error) {
		calls++
		if req.Method != "GET" || req.URL.Host != "127.0.0.1:23119" || req.URL.Path != "/api/users/0/items/top" ||
			req.URL.Query().Get("q") != "DDPM&limit=99" || req.URL.Query().Get("limit") != "20" || req.Header.Get("Cookie") != "" {
			t.Fatal(req.URL)
		}
		return &http.Response{StatusCode: status, Header: http.Header{"Location": []string{"https://example.com/"}}, Body: io.NopCloser(strings.NewReader(payload))}, nil
	})}
	var cache researchCache
	if _, err := cache.lookup(client, "zotero: ", 0); err == nil || calls > 0 {
		t.Fatal("empty search")
	}
	call := func() (any, error) { return cache.lookup(client, "zotero:DDPM&limit=99", 0) }
	result, err := call()
	if err != nil {
		t.Fatal(err)
	}
	data, _ := json.Marshal(result)
	if !strings.Contains(string(data), "Ho") || !strings.Contains(string(data), "A1") || strings.Contains(string(data), "secret") {
		t.Fatal("unexpected metadata", string(data))
	}
	status = 403
	if _, err = call(); err == nil || !strings.Contains(err.Error(), "JSON") {
		t.Fatal("expected offline fallback")
	}
	status = 302
	if _, err = call(); err == nil || calls != 3 {
		t.Fatal("accepted redirect")
	}
}
