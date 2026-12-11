package main

import (
	"bytes"
	"encoding/json"
	"errors"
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

func TestServeAnswersOversizeLineAndContinues(t *testing.T) {
	oversized := strings.Repeat("A", maxRequestLine+1)
	input := strings.NewReader(oversized + "\n" + `{"id":7,"method":"library.list"}` + "\n")
	var out bytes.Buffer
	if err := serve(input, &out, http.DefaultClient, "", "", t.TempDir()); err != nil {
		t.Fatal(err)
	}
	decoder := json.NewDecoder(&out)
	var failure struct {
		ID    json.RawMessage `json:"id"`
		Error string          `json:"error"`
	}
	if err := decoder.Decode(&failure); err != nil {
		t.Fatal(err)
	}
	if string(failure.ID) != "null" || !strings.Contains(failure.Error, fmt.Sprintf("line exceeds %d bytes", maxRequestLine)) {
		t.Fatalf("unexpected oversize response: %+v", failure)
	}
	var next struct {
		ID     int `json:"id"`
		Result struct {
			Skills []installedSkill `json:"skills"`
		} `json:"result"`
	}
	if err := decoder.Decode(&next); err != nil || next.ID != 7 || len(next.Result.Skills) != 0 {
		t.Fatalf("the next request was not answered: %+v, %v", next, err)
	}
}

type failingReader struct{ err error }

func (r failingReader) Read([]byte) (int, error) {
	return 0, r.err
}

func TestServeReturnsReadError(t *testing.T) {
	err := serve(failingReader{err: errors.New("pipe failed")}, &bytes.Buffer{}, http.DefaultClient, "", "", t.TempDir())
	if err == nil || !strings.Contains(err.Error(), "pipe failed") {
		t.Fatalf("want the read error, got %v", err)
	}
}
