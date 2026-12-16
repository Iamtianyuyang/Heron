package main

import (
	"encoding/json"
	"errors"
	"fmt"
	"net/http"
	"net/url"
	"strings"
	"unicode"
	"unicode/utf8"
)

const versionPageSize = 30

type publicRevision struct {
	SHA    string `json:"sha"`
	Commit struct {
		Message string `json:"message"`
		Author  struct {
			Date string `json:"date"`
		} `json:"author"`
	} `json:"commit"`
}
type publicRef struct {
	Name   string `json:"name"`
	Commit struct {
		SHA string `json:"sha"`
	} `json:"commit"`
}
type shortChange struct {
	File     string `json:"filename"`
	Previous string `json:"previous_filename,omitempty"`
	Status   string `json:"status"`
	Added    int    `json:"additions"`
	Removed  int    `json:"deletions"`
}
type publicComparison struct {
	Status string `json:"status"`
	Ahead  int    `json:"ahead_by"`
	Behind int    `json:"behind_by"`
	Base   struct {
		SHA string `json:"sha"`
	} `json:"base_commit"`
	Files   []shortChange `json:"files"`
	Head    string        `json:"head"`
	Partial bool          `json:"partial"`
}

func readableRef(value string) bool {
	return value != "" && len(value) <= 512 && utf8.ValidString(value) &&
		!strings.Contains(value, "..") && !strings.Contains(value, "//") &&
		!strings.ContainsAny(value, " ~^:?*[\\") && !strings.HasPrefix(value, "/") &&
		!strings.HasSuffix(value, "/") && strings.IndexFunc(value, unicode.IsControl) < 0
}

// Only reconstruct URLs from validated fields. Never follow a server-provided
// pagination URL, relay credentials, or return patches and author addresses.
func repositoryPage(client *http.Client, repo, kind string, page int) (any, error) {
	if !publicRepo.MatchString(repo) || page < 1 || page > 10000 ||
		(kind != "commits" && kind != "branches" && kind != "tags") {
		return nil, errors.New("invalid repository version page")
	}
	endpoint := fmt.Sprintf("https://api.github.com/repos/%s/%s?per_page=%d&page=%d", repo, kind, versionPageSize, page)
	data, err := researchGet(client, endpoint, 2<<20)
	if err != nil {
		return nil, err
	}
	if kind == "commits" {
		var entries []publicRevision
		if json.Unmarshal(data, &entries) != nil || entries == nil || len(entries) > versionPageSize {
			return nil, errors.New("invalid public commits")
		}
		for i := range entries {
			if !commitPattern.MatchString(entries[i].SHA) {
				return nil, errors.New("invalid public commit")
			}
			message := entries[i].Commit.Message
			if len(message) > 1024 {
				entries[i].Commit.Message = strings.ToValidUTF8(message[:1024], "") + "…"
			}
		}
		return entries, nil
	}
	var entries []publicRef
	if json.Unmarshal(data, &entries) != nil || entries == nil || len(entries) > versionPageSize {
		return nil, errors.New("invalid public refs")
	}
	for _, entry := range entries {
		if !readableRef(entry.Name) || !commitPattern.MatchString(entry.Commit.SHA) {
			return nil, errors.New("invalid branch or tag")
		}
	}
	return entries, nil
}

func repositoryTip(client *http.Client, repo, branch string) (any, error) {
	if !publicRepo.MatchString(repo) || (branch != "" && !readableRef(branch)) {
		return nil, errors.New("invalid public branch")
	}
	endpoint := "https://api.github.com/repos/" + repo + "/commits?per_page=1"
	if branch != "" {
		endpoint += "&sha=" + url.QueryEscape(branch)
	}
	data, err := researchGet(client, endpoint, 512<<10)
	if err != nil {
		return nil, err
	}
	var result []struct {
		SHA string `json:"sha"`
	}
	if json.Unmarshal(data, &result) != nil || len(result) != 1 || !commitPattern.MatchString(result[0].SHA) {
		return nil, errors.New("branch head unavailable")
	}
	return result[0], nil
}

func repositoryChanges(client *http.Client, repo, base, head string) (any, error) {
	if !publicRepo.MatchString(repo) || !commitPattern.MatchString(base) || !commitPattern.MatchString(head) {
		return nil, errors.New("expected two complete commit SHAs")
	}
	endpoint := "https://api.github.com/repos/" + repo + "/compare/" + base + "..." + head + "?page=1&per_page=1"
	data, err := researchGet(client, endpoint, 5<<20)
	if err != nil {
		return nil, err
	}
	var result publicComparison
	if json.Unmarshal(data, &result) != nil || result.Base.SHA != base || result.Ahead < 0 || result.Behind < 0 ||
		len(result.Files) > 300 || result.Files == nil {
		return nil, errors.New("invalid comparison")
	}
	switch result.Status {
	case "identical", "ahead", "behind", "diverged":
	default:
		return nil, errors.New("unknown comparison status")
	}
	for _, file := range result.Files {
		if file.File == "" || len(file.File) > 1536 || len(file.Previous) > 1536 || file.Added < 0 || file.Removed < 0 {
			return nil, errors.New("invalid change entry")
		}
	}
	result.Head = head
	// GitHub returns a maximum of 300 changed paths on the first page.
	result.Partial = len(result.Files) == 300
	return result, nil
}

func versionQuery(client *http.Client, query string, offset int) (any, error) {
	pieces := strings.Split(query, ":")
	if len(pieces) == 3 {
		switch pieces[0] {
		case "github-page":
			return repositoryPage(client, pieces[1], pieces[2], offset)
		case "github-tip":
			if offset == 0 {
				return repositoryTip(client, pieces[1], pieces[2])
			}
		}
	}
	if len(pieces) == 4 && pieces[0] == "github-diff" && offset == 0 {
		return repositoryChanges(client, pieces[1], pieces[2], pieces[3])
	}
	return nil, errors.New("invalid version query")
}
