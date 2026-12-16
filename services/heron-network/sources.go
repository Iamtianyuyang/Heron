package main

import (
	"archive/tar"
	"bytes"
	"compress/gzip"
	"encoding/json"
	"errors"
	"io"
	"io/fs"
	"net/http"
	"net/url"
	"path"
	"strings"
	"unicode/utf8"
)

type sourceSnapshot struct {
	Repository string      `json:"repository"`
	Commit     string      `json:"commit"`
	Files      [][2]string `json:"files"`
	Skipped    int         `json:"skipped"`
}

// No extraction on the network side. Parse only source text and documentation.
func sourceText(name string) bool {
	switch strings.ToLower(path.Base(name)) {
	case "license", "readme", "copying", "notice", "makefile", "dockerfile":
		return true
	}
	switch strings.ToLower(path.Ext(name)) {
	case ".py", ".pyi", ".cu", ".cuh", ".c", ".cpp", ".cc", ".cxx", ".h", ".hpp", ".m", ".jl", ".rs", ".go", ".r", ".java", ".kt", ".swift", ".js", ".ts", ".jsx", ".tsx", ".vue", ".mjs", ".lua", ".sh", ".scala", ".ipynb", ".md", ".rst", ".tex", ".bib", ".txt", ".json", ".toml", ".yaml", ".yml", ".cfg", ".lock", ".mod", ".sum", ".ini", ".csv", ".tsv":
		return true
	}
	return false
}

func decodeSource(data []byte, repo, commit string) ([]byte, error) {
	stream, err := gzip.NewReader(bytes.NewReader(data))
	if err != nil {
		return nil, err
	}
	defer stream.Close()
	decoded := &io.LimitedReader{R: stream, N: (128 << 20) + 1}
	r := tar.NewReader(decoded)
	expected := strings.SplitN(repo, "/", 2)[1] + "-" + commit
	snapshot := sourceSnapshot{Repository: repo, Commit: commit}
	var total int64
	for n := 0; ; n++ {
		h, err := r.Next()
		if err == io.EOF {
			break
		}
		if err != nil {
			return nil, err
		}
		if n >= 10000 {
			return nil, errors.New("too many archive entries")
		}
		if h.Typeflag == tar.TypeXGlobalHeader {
			if hash := h.PAXRecords["comment"]; hash != "" && hash != commit {
				return nil, errors.New("archive commit mismatch")
			}
			continue
		}
		if h.Typeflag != tar.TypeReg && h.Typeflag != tar.TypeDir {
			return nil, errors.New("unsupported archive link or special file")
		}
		root, rel, ok := strings.Cut(h.Name, "/")
		if !ok || !strings.EqualFold(root, expected) {
			return nil, errors.New("archive version mismatch")
		}
		if h.Typeflag == tar.TypeDir {
			rel = strings.TrimSuffix(rel, "/")
			if rel == "" {
				continue
			}
		}
		if !fs.ValidPath(rel) || rel == "." || strings.ContainsAny(rel, "\\:\x00") || len(rel) > 1024 || strings.Count(rel, "/") > 39 {
			return nil, errors.New("invalid archive path")
		}
		if h.Typeflag == tar.TypeDir {
			continue
		}
		skip := !sourceText(rel) || h.Size > 2<<20
		for _, s := range strings.Split(rel, "/") {
			switch strings.ToLower(s) {
			case "node_modules", "target", "build", "dist", "venv", "__pycache__", "__macosx":
				skip = true
			}
			if strings.HasPrefix(s, ".") {
				skip = true
			}
		}
		if skip {
			snapshot.Skipped++
			continue
		}
		body, err := io.ReadAll(r)
		if err != nil {
			return nil, err
		}
		if bytes.Contains(body, []byte{0}) || !utf8.Valid(body) || bytes.HasPrefix(body, []byte("version https://git-lfs.github.com/spec/v1")) {
			snapshot.Skipped++
			continue
		}
		total += int64(len(body))
		if total > 16<<20 {
			return nil, errors.New("oversize source")
		}
		snapshot.Files = append(snapshot.Files, [2]string{rel, string(body)})
	}
	if _, err = io.Copy(io.Discard, decoded); err != nil {
		return nil, err
	}
	if decoded.N == 0 || len(snapshot.Files) == 0 {
		return nil, errors.New("oversized archive or no importable text")
	}
	encoded, err := json.Marshal(snapshot)
	if err != nil || len(encoded) > 32<<20 {
		return nil, errors.New("source package exceeds 32 MiB")
	}
	return encoded, nil
}

func (cache *researchCache) startSource(client *http.Client, query string) error {
	repo, sha, ok := strings.Cut(strings.TrimPrefix(query, "source:"), "@")
	if !ok || !publicRepo.MatchString(repo) || !commitPattern.MatchString(sha) {
		return errors.New("expected owner/repository and commit SHA")
	}
	cache.close()
	data, err := researchGet(client, "https://codeload.github.com/"+repo+"/tar.gz/"+sha, 32<<20)
	if err != nil {
		return err
	}
	encoded, err := decodeSource(data, repo, sha)
	if err != nil {
		return err
	}
	cache.id = query
	cache.paper = io.NopCloser(bytes.NewReader(encoded))
	cache.total = len(encoded)
	return nil
}

func findRepositories(client *http.Client, search string) (any, error) {
	search = strings.TrimSpace(search)
	if len(search) == 0 || len(search) > 180 || strings.ContainsAny(search, "\r\n\x00") {
		return nil, errors.New("invalid search")
	}
	data, err := researchGet(client, "https://api.github.com/search/repositories?per_page=8&q="+url.QueryEscape(search), 1<<20)
	if err != nil {
		return nil, err
	}
	var results struct {
		Items []struct {
			Name        string `json:"full_name"`
			Description string `json:"description"`
		} `json:"items"`
	}
	if err = json.Unmarshal(data, &results); err != nil {
		return nil, err
	}
	return results, nil
}
