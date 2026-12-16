package main

import (
	"bytes"
	"encoding/json"
	"errors"
	"io"
	"math"
	"net/http"
	"regexp"
	"slices"
	"strings"
	"time"
)

type localModel struct {
	Name         string   `json:"name"`
	Digest       string   `json:"digest"`
	Remote       string   `json:"remote_host"`
	RemoteModel  string   `json:"remote_model"`
	Capabilities []string `json:"capabilities"`
}

var modelName = regexp.MustCompile("^[a-zA-Z0-9_][a-zA-Z0-9_./:-]{0,159}$")
var modelDigest = regexp.MustCompile("^[0-9a-f]{64}$")

func localAI(client *http.Client, route string, payload, out any) error {
	local := *client
	local.Jar = nil
	local.Timeout = 35 * time.Second
	if route == "generate" {
		local.Timeout = 90 * time.Second
	}
	local.CheckRedirect = func(_ *http.Request, _ []*http.Request) error { return http.ErrUseLastResponse }
	if local.Transport == nil {
		local.Transport = &http.Transport{DisableKeepAlives: true}
	}
	method := http.MethodGet
	var body io.Reader
	if payload != nil {
		method = http.MethodPost
		data, err := json.Marshal(payload)
		if err != nil {
			return err
		}
		body = bytes.NewReader(data)
	}
	req, err := http.NewRequest(method, "http://127.0.0.1:11434/api/"+route, body)
	if err != nil {
		return err
	}
	req.Header.Set("Content-Type", "application/json")
	response, err := local.Do(req)
	if err != nil {
		return errors.New("本机 Ollama 不可用，仍可按关键词检索。")
	}
	defer response.Body.Close()
	if response.StatusCode != 200 {
		return errors.New("本机模型暂不可用，仍可按关键词检索。")
	}
	data, err := io.ReadAll(io.LimitReader(response.Body, (8<<20)+1))
	if err != nil || len(data) > 8<<20 || json.Unmarshal(data, out) != nil {
		return errors.New("本机模型返回格式异常。")
	}
	return nil
}

func modelList(client *http.Client) ([]localModel, error) {
	var tags struct {
		Models []localModel `json:"models"`
	}
	if err := localAI(client, "tags", nil, &tags); err != nil {
		return nil, err
	}
	var models []localModel
	for _, model := range tags.Models {
		if model.Remote != "" || model.RemoteModel != "" || !modelDigest.MatchString(model.Digest) || !modelName.MatchString(model.Name) || strings.Contains(strings.ToLower(model.Name), "cloud") || strings.Contains(model.Name, "..") {
			continue
		}
		models = append(models, localModel{Name: model.Name, Digest: model.Digest})
	}
	return models, nil
}

func similarity(a, b []float64) (float64, error) {
	var dot, aa, bb float64
	if len(a) == 0 || len(a) != len(b) || len(a) > 16384 {
		return 0, errors.New("本机模型向量维度异常。")
	}
	for i, v := range a {
		dot += v * b[i]
		aa += v * v
		bb += b[i] * b[i]
	}
	result := dot / (math.Sqrt(aa) * math.Sqrt(bb))
	if aa == 0 || bb == 0 || math.IsNaN(result) || math.IsInf(result, 0) {
		return 0, errors.New("本机模型向量不可用。")
	}
	return result, nil
}

// Resolve the selection again on each batch, before passing any text to a model.
// This is ranking only. Nothing is indexed, retained or dispatched by Heron.
func rankNotes(client *http.Client, raw string) (any, error) {
	var request struct {
		Model  string
		Digest string
		Input  []string
	}
	if len(raw) > 128<<10 || json.Unmarshal([]byte(raw), &request) != nil || len(request.Input) < 2 || len(request.Input) > 17 {
		return nil, errors.New("请缩小检索范围。")
	}
	for _, entry := range request.Input {
		if len(entry) > 6400 || strings.TrimSpace(entry) == "" {
			return nil, errors.New("请输入内容或缩短笔记。")
		}
	}
	info, err := resolveSelection(client, modelSelection(request))
	if err != nil {
		return nil, err
	}
	if !slices.Contains(info.Capabilities, "embedding") {
		return nil, errors.New("此模型没有可用的本机向量能力，已保留关键词结果。")
	}
	var response struct{ Embeddings [][]float64 }
	if err := localAI(client, "embed", map[string]any{"model": request.Model, "input": request.Input, "truncate": false}, &response); err != nil {
		return nil, err
	}
	if len(response.Embeddings) != len(request.Input) {
		return nil, errors.New("本机检索结果不完整。")
	}
	scores := make([]float64, len(request.Input)-1)
	for i, row := range response.Embeddings[1:] {
		score, err := similarity(response.Embeddings[0], row)
		if err != nil {
			return nil, err
		}
		scores[i] = score
	}
	return scores, nil
}
