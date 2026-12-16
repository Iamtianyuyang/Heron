package main

import (
	"bytes"
	"encoding/base64"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net/http"
	"regexp"
	"strings"
	"time"
)

const pdfChunk = 768 << 10
const paperMax = 64 << 20

var arxivID = regexp.MustCompile(`^[0-9]{4}\.[0-9]{4,5}(v[1-9][0-9]{0,3})?$`)
var publicRepo = regexp.MustCompile(`^[a-zA-Z0-9-]{1,39}/[a-zA-Z0-9_-][a-zA-Z0-9_.-]{0,99}$`)

type researchCache struct {
	id    string
	paper io.ReadCloser
	total int
	next  int
}

func researchGet(client *http.Client, endpoint string, limit int64) ([]byte, error) {
	req, err := http.NewRequest(http.MethodGet, endpoint, nil)
	if err != nil {
		return nil, err
	}
	req.Header.Set("User-Agent", "Heron-Desktop/1")
	c := *client
	c.CheckRedirect = func(_ *http.Request, _ []*http.Request) error { return http.ErrUseLastResponse }
	response, err := c.Do(req)
	if err != nil {
		return nil, err
	}
	defer response.Body.Close()
	if response.StatusCode != http.StatusOK {
		return nil, fmt.Errorf("public service returned %d", response.StatusCode)
	}
	if response.ContentLength > limit {
		return nil, errors.New("response exceeds size limit")
	}
	data, err := io.ReadAll(io.LimitReader(response.Body, limit+1))
	if err != nil {
		return nil, err
	}
	if int64(len(data)) > limit {
		return nil, errors.New("response exceeds size limit")
	}
	return data, nil
}

func (cache *researchCache) close() {
	if cache.paper != nil {
		cache.paper.Close()
	}
	*cache = researchCache{}
}

// One bounded PDF or source package per sidecar, delivered as base64 chunks under
// the existing protocol limit. No URL, destination or credentials from callers.
func (cache *researchCache) lookup(client *http.Client, query string, offset int) (any, error) {
	if strings.HasPrefix(query, "local-ai:") && offset == 0 {
		kind, body, ok := strings.Cut(strings.TrimPrefix(query, "local-ai:"), ":")
		if !ok {
			return nil, errors.New("无效的本机处理请求。")
		}
		return modelAction(client, kind, body)
	}
	if query == "local-models" && offset == 0 {
		return modelList(client)
	}
	if strings.HasPrefix(query, "rank:") && offset == 0 {
		return rankNotes(client, strings.TrimPrefix(query, "rank:"))
	}
	if strings.HasPrefix(query, "zotero:") {
		return zoteroItems(client, strings.TrimPrefix(query, "zotero:"), offset)
	}
	if strings.HasPrefix(query, "github-") {
		return versionQuery(client, query, offset)
	}
	if strings.HasPrefix(query, "github:") && offset == 0 {
		name := strings.TrimPrefix(query, "github:")
		if !publicRepo.MatchString(name) {
			return nil, errors.New("invalid public repository")
		}
		return previewRepository(client, name)
	}
	if strings.HasPrefix(query, "find:") && offset == 0 {
		return findRepositories(client, strings.TrimPrefix(query, "find:"))
	}
	source := strings.HasPrefix(query, "source:")
	if (!source && !arxivID.MatchString(query)) || offset < 0 {
		return nil, errors.New("invalid arXiv identifier")
	}
	if source && offset == 0 {
		if err := cache.startSource(client, query); err != nil {
			return nil, err
		}
	} else if offset == 0 {
		cache.close()
		c := *client
		c.Timeout = 10 * time.Minute
		c.CheckRedirect = func(_ *http.Request, _ []*http.Request) error { return http.ErrUseLastResponse }
		req, err := http.NewRequest(http.MethodGet, "https://arxiv.org/pdf/"+query, nil)
		if err != nil {
			return nil, err
		}
		req.Header.Set("User-Agent", "Heron-Desktop/1")
		req.Header.Set("Accept-Encoding", "identity")
		response, err := c.Do(req)
		if err != nil {
			return nil, err
		}
		if response.StatusCode != http.StatusOK || response.ContentLength > paperMax || response.ContentLength == 0 {
			response.Body.Close()
			return nil, fmt.Errorf("arXiv status %d, expected a PDF under 64 MiB", response.StatusCode)
		}
		cache.id = query
		cache.total = int(response.ContentLength)
		cache.paper = response.Body
	}
	if cache.id != query || cache.next != offset || cache.paper == nil {
		return nil, errors.New("restart the resource request")
	}
	data, err := io.ReadAll(io.LimitReader(cache.paper, pdfChunk))
	if err != nil {
		cache.close()
		return nil, err
	}
	end := offset + len(data)
	if end > paperMax || !source && offset == 0 && !bytes.HasPrefix(data, []byte("%PDF-")) || cache.total > 0 && (end > cache.total || end < cache.total && len(data) < pdfChunk) {
		cache.close()
		return nil, errors.New("invalid or incomplete PDF")
	}
	done := end == cache.total || len(data) < pdfChunk
	result := map[string]any{"data": base64.StdEncoding.EncodeToString(data), "total": cache.total, "next": end, "done": done}
	cache.next = end
	if done {
		cache.close()
	}
	return result, nil
}

func previewRepository(client *http.Client, name string) (any, error) {
	base := "https://api.github.com/repos/" + name
	data, err := researchGet(client, base, 512<<10)
	if err != nil {
		return nil, err
	}
	var repo struct {
		FullName string `json:"full_name"`
		Language string `json:"language"`
		License  *struct {
			ID string `json:"spdx_id"`
		} `json:"license"`
		LastPush    string `json:"pushed_at"`
		Branch      string `json:"default_branch"`
		Size        int64  `json:"size"`
		Description string `json:"description"`
	}
	if json.Unmarshal(data, &repo) != nil || !strings.EqualFold(repo.FullName, name) {
		return nil, errors.New("unverified GitHub repository")
	}
	result := map[string]any{"repository": repo}
	// Secondary metadata is optional. A partial result must never invent a version.
	if commits, e := repositoryPage(client, name, "commits", 1); e == nil {
		result["commits"] = commits
	}
	if data, err = researchGet(client, base+"/contents", 1<<20); err == nil {
		var contents []struct {
			Name string `json:"name"`
			Type string `json:"type"`
		}
		if json.Unmarshal(data, &contents) == nil {
			result["contents"] = contents
		}
	}
	if data, err = researchGet(client, base+"/readme", 512<<10); err == nil {
		var info struct {
			Content string `json:"content"`
		}
		if json.Unmarshal(data, &info) == nil {
			if body, e := base64.StdEncoding.DecodeString(info.Content); e == nil {
				result["readme"] = string(body[:min(len(body), 8000)])
			}
		}
	}
	for _, kind := range []string{"branches", "tags"} {
		if refs, e := repositoryPage(client, name, kind, 1); e == nil {
			result[kind] = refs
		}
	}
	return result, nil
}
