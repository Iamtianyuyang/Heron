package main

import (
	"encoding/json"
	"io"
	"net/http"
	"strings"
	"testing"
)

func TestLocalRank(t *testing.T) {
	hash := strings.Repeat("1", 64)
	mode := "completion"
	embedded := 0
	client := &http.Client{Transport: researchTransport(func(req *http.Request) (*http.Response, error) {
		if req.URL.Host != "127.0.0.1:11434" {
			t.Fatal(req.URL)
		}
		var response any
		switch req.URL.Path {
		case "/api/tags":
			response = map[string]any{"models": []localModel{
				{Name: "local", Digest: hash}, {Name: "online", Digest: hash, Remote: "example.com"}, {Name: "remote:cloud", Digest: hash}}}
		case "/api/show":
			data, _ := io.ReadAll(req.Body)
			if strings.Contains(string(data), "private") {
				t.Fatal("sent text in capability probe")
			}
			response = localModel{Capabilities: []string{mode}}
		case "/api/embed":
			embedded++
			data, _ := io.ReadAll(req.Body)
			if !strings.Contains(string(data), "private") {
				t.Fatal("missing sample")
			}
			response = map[string]any{"embeddings": [][]float64{{1, 0}, {0, 1}, {1, 0}}}
		default:
			t.Fatal(req.URL)
		}
		body, _ := json.Marshal(response)
		return &http.Response{StatusCode: 200, Body: io.NopCloser(strings.NewReader(string(body)))}, nil
	})}
	var cache researchCache
	request := func(name, digest string) (any, error) {
		raw, _ := json.Marshal(map[string]any{"model": name, "digest": digest, "input": []string{"question", "private A", "private B"}})
		return cache.lookup(client, "rank:"+string(raw), 0)
	}
	models, err := cache.lookup(client, "local-models", 0)
	if err != nil || len(models.([]localModel)) != 1 {
		t.Fatal("remote model not excluded")
	}
	if _, err = request("local", hash); err == nil {
		t.Fatal("wrong capability accepted")
	}
	mode = "embedding"
	for _, name := range []string{"remote:cloud", "online", "other"} {
		if _, err = request(name, hash); err == nil {
			t.Fatal("invalid model accepted")
		}
	}
	if _, err = request("local", strings.Repeat("2", 64)); err == nil || embedded > 0 {
		t.Fatal("unchecked model")
	}
	result, err := request("local", hash)
	if err != nil || embedded != 1 || result.([]float64)[0] != 0 || result.([]float64)[1] != 1 {
		t.Fatal("incorrect ranking", err)
	}
	if _, err = similarity([]float64{1}, []float64{0}); err == nil {
		t.Fatal("zero vector accepted")
	}
}
