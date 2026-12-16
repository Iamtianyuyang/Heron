package main

import (
	"bytes"
	"encoding/json"
	"io"
	"net/http"
	"os"
	"slices"
	"strings"
	"testing"
)

func replyBody(v any) *http.Response {
	data, _ := json.Marshal(v)
	return &http.Response{StatusCode: 200, Header: make(http.Header), Body: io.NopCloser(bytes.NewReader(data))}
}

func TestLocalActions(t *testing.T) {
	hash := strings.Repeat("c", 64)
	capability := "completion"
	result := `{"card_B":10,"card_A":85}`
	blocked := false
	requests := 0
	client := &http.Client{Transport: researchTransport(func(req *http.Request) (*http.Response, error) {
		if req.URL.Scheme != "http" || req.URL.Host != "127.0.0.1:11434" || req.Header.Get("Authorization") != "" {
			t.Fatal("not local")
		}
		switch req.URL.Path {
		case "/api/tags":
			return replyBody(map[string]any{"models": []localModel{{Name: "local", Digest: hash}}}), nil
		case "/api/show":
			body, _ := io.ReadAll(req.Body)
			if bytes.Contains(body, []byte("topic")) {
				t.Fatal("passed data to probe")
			}
			info := localModel{Capabilities: []string{capability}}
			if blocked {
				info.RemoteModel = "online"
			}
			return replyBody(info), nil
		case "/api/generate":
			requests++
			var prompt map[string]any
			if json.NewDecoder(req.Body).Decode(&prompt) != nil || prompt["stream"] != false || prompt["think"] != false || !strings.Contains(prompt["prompt"].(string), "topic") {
				t.Fatal("bad prompt")
			}
			return replyBody(map[string]any{"done": true, "response": result}), nil
		case "/api/embed":
			return replyBody(map[string]any{"embeddings": [][]float64{{0, 1}, {1, 0}}}), nil
		default:
			t.Fatal(req.URL.Path)
			return nil, nil
		}
	})}
	var cache researchCache
	query := func(action string, input ...string) (any, error) {
		raw, _ := json.Marshal(modelSelection{"local", hash, input})
		return cache.lookup(client, "local-ai:"+action+":"+string(raw), 0)
	}
	if info, err := query("inspect"); err != nil || !info.(map[string]bool)["completion"] {
		t.Fatal(err)
	}
	if s, err := query("relevance", "topic", "paper", "math"); err != nil || !slices.Equal(s.([]float64), []float64{0.85, 0.1}) {
		t.Fatal(s, err)
	}
	for _, invalid := range []string{`{"card_A":10}`, `{"card_A":10,"card_Z":0}`, `{"card_A":10,"card_B":null}`, `{"card_A":15,"card_B":101}`, `{"card_A":0.4,"card_B":2}`, "incomplete"} {
		result = invalid
		if _, err := query("relevance", "topic", "one", "two"); err == nil {
			t.Fatal("bad scores")
		}
	}
	result = "new"
	if v, err := query("write", "topic"); err != nil || v != "new" {
		t.Fatal(v, err)
	}
	before := requests
	blocked = true
	if _, err := query("write", "topic"); err == nil {
		t.Fatal("remote")
	}
	blocked = false
	capability = "embedding"
	if _, err := query("write", "topic"); err == nil || before != requests {
		t.Fatal("wrong capability")
	}
	if _, err := query("vectors", "abc", "def"); err != nil {
		t.Fatal(err)
	}
	if _, err := validateVectors([][]float64{{1, 0}, {1}}, 2); err == nil {
		t.Fatal("dimension mismatch")
	}
}

func TestBoundedExternalEmbedding(t *testing.T) {
	// A fixture token only, with a local in-process transport on every branch.
	token := "sk-" + strings.Repeat("0", 44)
	invalid := ""
	calls := 0
	client := &http.Client{Transport: researchTransport(func(req *http.Request) (*http.Response, error) {
		calls++
		if req.URL.String() != "https://api.openai.com/v1/embeddings" || req.Method != "POST" || req.Header.Get("Authorization") != "Bearer "+token {
			t.Fatal("unexpected destination")
		}
		var data map[string]any
		if json.NewDecoder(req.Body).Decode(&data) != nil || data["model"] != remoteModel || len(data) != 3 {
			t.Fatal("unexpected fields")
		}
		a, b := make([]float64, 1536), make([]float64, 1536)
		a[0] = 1
		b[1] = 1
		n := 0
		if invalid == "duplicate" {
			n = 1
		}
		if invalid == "redirect" {
			res := replyBody(nil)
			res.StatusCode = 307
			res.Header.Set("Location", "https://example.invalid/")
			return res, nil
		}
		if invalid == "leak" {
			res := replyBody(token)
			res.StatusCode = 401
			return res, nil
		}
		if invalid == "zero" {
			a[0] = 0
		}
		if invalid == "short" {
			a = a[:2]
		}
		return replyBody(map[string]any{"model": remoteModel, "data": []any{
			map[string]any{"index": 1, "embedding": b}, map[string]any{"index": n, "embedding": a}}}), nil
	})}
	if _, err := remoteVectors(client, "", []string{"hello"}); err == nil || calls != 0 {
		t.Fatal("missing credential")
	}
	var cache researchCache
	if _, err := cache.lookup(client, "local-ai:remote:{}", 0); err == nil || calls != 0 {
		t.Fatal("renderer reached paid endpoint")
	}
	input := []string{"alpha", "beta"}
	if rows, err := remoteVectors(client, token, input); err != nil || rows[0][0] != 1 || rows[1][1] != 1 {
		t.Fatal(err)
	}
	for _, bad := range []string{"duplicate", "redirect", "leak", "zero", "short"} {
		invalid = bad
		if _, err := remoteVectors(client, token, input); err == nil || strings.Contains(err.Error(), token) {
			t.Fatal("incorrect transport rejection", bad)
		}
	}
	if calls != 6 {
		t.Fatal("unexpected retry or redirect")
	}
}

func TestOptInLocalRelevance(t *testing.T) {
	if os.Getenv("HERON_TEST_LOCAL_RELEVANCE") != "1" {
		t.Skip("requires a trusted local Ollama completion model")
	}
	client := &http.Client{}
	models, err := modelList(client)
	if err != nil {
		t.Fatal(err)
	}
	for _, m := range models {
		selection := modelSelection{m.Name, m.Digest, []string{"how to remove noise and generate an image one step at a time", "文献\n论文的参考文献著录格式", "图论\n贝叶斯网络的图着色问题", "反向过程\n反向扩散：从随机噪声逐步预测并去掉每一步的噪声，采样生成图像。"}}
		info, err := resolveSelection(client, selection)
		if err != nil || !slices.Contains(info.Capabilities, "completion") {
			continue
		}
		for i := 2; i >= 0; i-- {
			scores, err := relevance(client, selection)
			if err != nil {
				t.Fatal(err)
			}
			t.Logf("Expected card %d, got scores %v", i, scores)
			for j, value := range scores {
				if i != j && scores[i] <= value {
					t.Errorf("unrelated result %d", j)
				}
			}
			if i > 0 {
				selection.Input[i], selection.Input[i+1] = selection.Input[i+1], selection.Input[i]
			}
		}
		return
	}
	t.Fatal("no local completion model")
}
