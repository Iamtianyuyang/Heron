package main

import (
	"encoding/json"
	"fmt"
	"io"
	"net/http"
	"strings"
	"testing"
)

func TestRepositoryVersions(t *testing.T) {
	first, second := strings.Repeat("a", 40), strings.Repeat("b", 40)
	n := 0
	client := &http.Client{Transport: researchTransport(func(req *http.Request) (*http.Response, error) {
		n++
		if req.URL.Host != "api.github.com" || req.URL.Scheme != "https" || req.Method != "GET" || req.Header.Get("Authorization") != "" || req.Body != nil {
			t.Fatal(req.URL)
		}
		base := "/repos/org/name/"
		var body string
		switch req.URL.RequestURI() {
		case base + "branches?per_page=30&page=2":
			body = fmt.Sprintf(`[{"name":"feature/read","commit":{"sha":"%s"}}]`, first)
		case base + "tags?per_page=30&page=2":
			body = "[]"
		case base + "commits?per_page=30&page=3":
			body = fmt.Sprintf(`[{"sha":"%s","commit":{"message":"release","author":{"date":"2026-12-01","email":"private@example.test"}}}]`, first)
		case base + "commits?per_page=1&sha=feature%2Fread", base + "commits?per_page=1":
			body = fmt.Sprintf(`[{"sha":"%s"}]`, second)
		case base + "compare/" + first + "..." + second + "?page=1&per_page=1":
			body = fmt.Sprintf(`{"base_commit":{"sha":"%s"},"status":"ahead","ahead_by":2,"behind_by":0,"files":[{"filename":"train.py","status":"modified","patch":"UNUSED_PATCH","additions":8,"deletions":2}]}`, first)
		default:
			t.Fatal(req.URL)
		}
		return &http.Response{StatusCode: 200, Body: io.NopCloser(strings.NewReader(body)), ContentLength: int64(len(body))}, nil
	})}
	var cache researchCache
	for _, example := range []struct {
		q        string
		offset   int
		expected string
	}{
		{"github-page:org/name:branches", 2, "feature/read"}, {"github-page:org/name:tags", 2, "[]"},
		{"github-page:org/name:commits", 3, "2026-12-01"}, {"github-tip:org/name:feature/read", 0, second},
		{"github-tip:org/name:", 0, second}, {"github-diff:org/name:" + first + ":" + second, 0, "train.py"},
	} {
		data, err := cache.lookup(client, example.q, example.offset)
		if err != nil {
			t.Fatal(err)
		}
		body, _ := json.Marshal(data)
		text := string(body)
		if !strings.Contains(text, example.expected) || strings.Contains(text, "private@example.test") || strings.Contains(text, "UNUSED_PATCH") {
			t.Fatal(text)
		}
	}
	for _, q := range []string{
		"github-page:org/name:commits", "github-page:org/name:contents", "github-tip:../name:",
		"github-tip:org/name:feature?sha=evil", "github-tip:org/name:x..y", "github-tip:org/name:https://example.test",
		"github-diff:org/name:" + first + ":HEAD", "github-diff:org/name:" + first + ":" + second + ":extra",
	} {
		if _, e := cache.lookup(client, q, 0); e == nil {
			t.Fatal("accepted", q)
		}
	}
	for _, offset := range []int{-1, 10001} {
		if _, e := cache.lookup(client, "github-page:org/name:commits", offset); e == nil {
			t.Fatal(offset)
		}
	}
	if n != 6 {
		t.Fatal(n)
	}
}

func TestRepositoryComparisonRejectsIncompleteData(t *testing.T) {
	first, second := strings.Repeat("a", 40), strings.Repeat("b", 40)
	paths := strings.Repeat(`{"filename":"a","status":"added"},`, 299) + `{"filename":"last"}`
	body := func(base string, items string) string {
		return fmt.Sprintf(`{"base_commit":{"sha":"%s"},"status":"ahead","ahead_by":8,"behind_by":0,"files":%s}`, base, items)
	}
	for _, entry := range []struct {
		data string
		ok   bool
	}{
		{body(first, "["+paths+"]"), true}, {body(second, "[]"), false}, {body(first, "null"), false},
		{body(first, "["+paths+`,{"filename":"extra"}]`), false},
	} {
		client := &http.Client{Transport: researchTransport(func(*http.Request) (*http.Response, error) {
			return &http.Response{StatusCode: 200, Body: io.NopCloser(strings.NewReader(entry.data))}, nil
		})}
		data, err := repositoryChanges(client, "org/name", first, second)
		if (err == nil) != entry.ok || entry.ok && !data.(publicComparison).Partial {
			t.Fatalf("partial or invalid response mishandled: %v", err)
		}
	}
}
