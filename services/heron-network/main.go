package main

import (
	"bufio"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net/http"
	"net/url"
	"os"
	"regexp"
	"slices"
	"time"
)

type request struct {
	EmbeddingKey string          `json:"embeddingKey"`
	Input        []string        `json:"input"`
	Offset       int             `json:"offset"`
	ID           json.RawMessage `json:"id"`
	Method       string          `json:"method"`
	Query        string          `json:"query"`
	Repository   string          `json:"repository"`
	SkillPath    string          `json:"skillPath"`
	Commit       string          `json:"commit"`
}

type response struct {
	ID     json.RawMessage `json:"id"`
	Result any             `json:"result,omitempty"`
	Error  string          `json:"error,omitempty"`
}

type skill struct {
	Source   string `json:"source"`
	SkillID  string `json:"skillId"`
	Name     string `json:"name"`
	Installs int    `json:"installs"`
	Official bool   `json:"isOfficial,omitempty"`
}

var repoRe = regexp.MustCompile(`^[\w.-]+/[\w.-]+$`)

const maxRequestLine = 1 << 20

// Adapted from Magpie internal/library/market.go at fb711ae0fde792fce96f39035fe4cf98d69103ab; see LICENSE.magpie.
func searchSkills(client *http.Client, baseURL, query string) ([]skill, error) {
	u := baseURL + "/api/search?" + url.Values{"q": {query}, "limit": {"200"}}.Encode()
	req, err := http.NewRequest(http.MethodGet, u, nil)
	if err != nil {
		return nil, err
	}
	req.Header.Set("User-Agent", "Mozilla/5.0 Heron")
	req.Header.Set("Accept", "application/json")
	resp, err := client.Do(req)
	if err != nil {
		return nil, err
	}
	defer resp.Body.Close()
	if resp.StatusCode != http.StatusOK {
		return nil, fmt.Errorf("skills.sh returned %s", resp.Status)
	}
	const limit = 8 << 20
	data, err := io.ReadAll(io.LimitReader(resp.Body, limit+1))
	if err != nil {
		return nil, err
	}
	if len(data) > limit {
		return nil, errors.New("skills.sh response is too large")
	}
	var body struct {
		Skills []skill `json:"skills"`
	}
	if err := json.Unmarshal(data, &body); err != nil {
		return nil, err
	}
	return slices.DeleteFunc(body.Skills, func(s skill) bool {
		return !repoRe.MatchString(s.Source) || s.SkillID == ""
	}), nil
}

// Adapted from Magpie internal/library/market.go at fb711ae0fde792fce96f39035fe4cf98d69103ab; see LICENSE.magpie.
func searchServers(client *http.Client, registryURL, query string) ([]json.RawMessage, error) {
	u := registryURL + "?" + url.Values{"search": {query}, "limit": {"100"}, "version": {"latest"}}.Encode()
	req, err := http.NewRequest(http.MethodGet, u, nil)
	if err != nil {
		return nil, err
	}
	req.Header.Set("Accept", "application/json")
	resp, err := client.Do(req)
	if err != nil {
		return nil, err
	}
	defer resp.Body.Close()
	if resp.StatusCode != http.StatusOK {
		return nil, fmt.Errorf("MCP Registry returned %s", resp.Status)
	}
	const limit = 8 << 20
	data, err := io.ReadAll(io.LimitReader(resp.Body, limit+1))
	if err != nil {
		return nil, err
	}
	if len(data) > limit {
		return nil, errors.New("MCP Registry response is too large")
	}
	var body struct {
		Servers []struct {
			Server json.RawMessage `json:"server"`
			Meta   map[string]struct {
				Status string `json:"status"`
			} `json:"_meta"`
		} `json:"servers"`
	}
	if err := json.Unmarshal(data, &body); err != nil {
		return nil, err
	}
	items := make([]json.RawMessage, 0, len(body.Servers))
	for _, entry := range body.Servers {
		status := entry.Meta["io.modelcontextprotocol.registry/official"].Status
		if (status == "" || status == "active") && len(entry.Server) > 0 && string(entry.Server) != "null" {
			items = append(items, entry.Server)
		}
	}
	return items, nil
}

// readRequestLine reads one newline-terminated request line and strips the
// trailing newline, plus a carriage return when present, like bufio.ScanLines.
// A line whose content exceeds limit bytes is reported as oversize after the
// rest of that line is consumed, so the caller can answer once and keep
// reading. A genuine read error is returned; io.EOF means the input ended.
func readRequestLine(reader *bufio.Reader, limit int) ([]byte, bool, error) {
	line := make([]byte, 0, 4096)
	for {
		fragment, err := reader.ReadSlice('\n')
		terminated := err == nil
		content := fragment
		if terminated {
			content = fragment[:len(fragment)-1]
		}
		if len(line)+len(content) > limit {
			if !terminated {
				if discardErr := discardRequestLine(reader); discardErr != nil {
					return nil, true, discardErr
				}
			}
			return nil, true, nil
		}
		line = append(line, content...)
		switch {
		case terminated:
			return trimLineEnding(line), false, nil
		case errors.Is(err, bufio.ErrBufferFull):
			continue
		case errors.Is(err, io.EOF):
			if len(line) == 0 {
				return nil, false, io.EOF
			}
			return trimLineEnding(line), false, nil
		default:
			return nil, false, err
		}
	}
}

func trimLineEnding(line []byte) []byte {
	if len(line) > 0 && line[len(line)-1] == '\r' {
		return line[:len(line)-1]
	}
	return line
}

// discardRequestLine consumes the remainder of an over-limit line.
func discardRequestLine(reader *bufio.Reader) error {
	for {
		_, err := reader.ReadSlice('\n')
		switch {
		case err == nil, errors.Is(err, io.EOF):
			return nil
		case errors.Is(err, bufio.ErrBufferFull):
			continue
		default:
			return err
		}
	}
}

func serve(in io.Reader, out io.Writer, client *http.Client, baseURL string, registryURL string, libraryRoot string) error {
	reader := bufio.NewReader(in)
	encoder := json.NewEncoder(out)
	var cache researchCache
	defer cache.close()
	for {
		line, oversize, err := readRequestLine(reader, maxRequestLine)
		if errors.Is(err, io.EOF) {
			return nil
		}
		if err != nil {
			return err
		}
		var req request
		result := response{}
		if oversize {
			result.ID = json.RawMessage("null")
			result.Error = fmt.Sprintf("invalid request: line exceeds %d bytes", maxRequestLine)
		} else if err := json.Unmarshal(line, &req); err != nil {
			result.ID = json.RawMessage("null")
			result.Error = "invalid request"
		} else {
			result.ID = req.ID
			if len(result.ID) == 0 {
				result.ID = json.RawMessage("null")
			}
			switch req.Method {
			case "zotero.read", "zotero.change":
				operation := zRead
				if req.Method == "zotero.change" {
					operation = zWrite
				}
				value, err := operation(client, req.Query)
				if err != nil {
					result.Error = err.Error()
				} else {
					result.Result = value
				}
			case "research.embeddings":
				item, err := remoteVectors(client, req.EmbeddingKey, req.Input)
				if err != nil {
					result.Error = err.Error()
				} else {
					result.Result = item
				}
			case "research.lookup":
				item, err := cache.lookup(client, req.Query, req.Offset)
				if err != nil {
					result.Error = err.Error()
				} else {
					result.Result = item
				}
			case "skills.search":
				items, err := searchSkills(client, baseURL, req.Query)
				if err != nil {
					result.Error = err.Error()
				} else {
					result.Result = items
				}
			case "mcp.search":
				items, err := searchServers(client, registryURL, req.Query)
				if err != nil {
					result.Error = err.Error()
				} else {
					result.Result = items
				}
			case "library.list":
				if libraryRoot == "" {
					result.Error = "library root is not configured"
				} else if state, err := loadLibrary(libraryRoot); err != nil {
					result.Error = err.Error()
				} else {
					result.Result = state
				}
			case "library.installSkill":
				if libraryRoot == "" {
					result.Error = "library root is not configured"
				} else if err := os.MkdirAll(libraryRoot, 0o700); err != nil {
					result.Error = err.Error()
				} else if item, err := installGitHubSkill(client, "https://codeload.github.com", libraryRoot, req.Repository, req.SkillPath, req.Commit); err != nil {
					result.Error = err.Error()
				} else {
					result.Result = item
				}
			default:
				result.Error = "unknown method"
			}
		}
		if err := encoder.Encode(result); err != nil {
			return err
		}
	}
}

func main() {
	client := &http.Client{Timeout: 60 * time.Second}
	if err := serve(os.Stdin, os.Stdout, client, "https://www.skills.sh", "https://registry.modelcontextprotocol.io/v0/servers", os.Getenv("HERON_LIBRARY_ROOT")); err != nil {
		fmt.Fprintln(os.Stderr, err)
		os.Exit(1)
	}
}
