package main

import (
	"bytes"
	"encoding/json"
	"fmt"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"
)

func TestServeSearch(t *testing.T) {
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path != "/api/search" || r.URL.Query().Get("q") != "science & math" {
			t.Errorf("unexpected request: %s", r.URL.String())
		}
		fmt.Fprint(w, `{"skills":[{"source":"owner/repo","skillId":"math","name":"Math"},{"source":"../bad/path","skillId":"bad"}]}`)
	}))
	defer server.Close()
	input := strings.NewReader("{\"id\":1,\"method\":\"skills.search\",\"query\":\"science & math\"}\n{\"id\":2,\"method\":\"unknown\"}\n")
	var out bytes.Buffer
	if err := serve(input, &out, server.Client(), server.URL, server.URL, t.TempDir()); err != nil {
		t.Fatal(err)
	}
	decoder := json.NewDecoder(&out)
	var first struct {
		ID     int     `json:"id"`
		Result []skill `json:"result"`
	}
	if err := decoder.Decode(&first); err != nil || first.ID != 1 || len(first.Result) != 1 || first.Result[0].SkillID != "math" {
		t.Fatalf("unexpected result: %+v, %v", first, err)
	}
	var second struct {
		ID    int    `json:"id"`
		Error string `json:"error"`
	}
	if err := decoder.Decode(&second); err != nil || second.ID != 2 || second.Error == "" {
		t.Fatalf("unexpected error response: %+v, %v", second, err)
	}
}

func TestSearchServers(t *testing.T) {
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Query().Get("search") != "docs" || r.URL.Query().Get("version") != "latest" {
			t.Errorf("unexpected request: %s", r.URL.String())
		}
		fmt.Fprint(w, `{"servers":[{"server":{"name":"active","version":"1.2"},"_meta":{"io.modelcontextprotocol.registry/official":{"status":"active"}}},{"server":{"name":"deleted"},"_meta":{"io.modelcontextprotocol.registry/official":{"status":"deleted"}}}]}`)
	}))
	defer server.Close()
	items, err := searchServers(server.Client(), server.URL, "docs")
	if err != nil || len(items) != 1 || !strings.Contains(string(items[0]), `"version":"1.2"`) {
		t.Fatalf("unexpected registry result: %s, %v", items, err)
	}
}

func TestSearchReportsUpstreamFailure(t *testing.T) {
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		http.Error(w, "unavailable", http.StatusServiceUnavailable)
	}))
	defer server.Close()
	if _, err := searchSkills(server.Client(), server.URL, "test"); err == nil {
		t.Fatal("expected upstream failure")
	}
}
