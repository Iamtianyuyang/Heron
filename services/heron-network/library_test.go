package main

import (
	"archive/tar"
	"bytes"
	"compress/gzip"
	"fmt"
	"io"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

func archive(t *testing.T, name, contents string, kind byte) []byte {
	t.Helper()
	var buf bytes.Buffer
	gz := gzip.NewWriter(&buf)
	tarWriter := tar.NewWriter(gz)
	if err := tarWriter.WriteHeader(&tar.Header{Name: name, Mode: 0600, Size: int64(len(contents)), Typeflag: kind}); err != nil {
		t.Fatal(err)
	}
	if _, err := io.WriteString(tarWriter, contents); err != nil {
		t.Fatal(err)
	}
	if err := tarWriter.Close(); err != nil {
		t.Fatal(err)
	}
	if err := gz.Close(); err != nil {
		t.Fatal(err)
	}
	return buf.Bytes()
}

func TestInstallSkillPinsCommitAndPreservesChanges(t *testing.T) {
	body := archive(t, "repo-revision/skills/math/SKILL.md", "original", tar.TypeReg)
	commit := strings.Repeat("a", 40)
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path != "/owner/repo/tar.gz/"+commit {
			t.Errorf("unexpected path %s", r.URL.Path)
		}
		w.Write(body)
	}))
	defer server.Close()
	root := t.TempDir()
	if err := os.WriteFile(filepath.Join(root, "library.json"), []byte(`{"mcp":[{"name":"existing"}],"skills":[]}`), 0600); err != nil {
		t.Fatal(err)
	}
	item, err := installGitHubSkill(server.Client(), server.URL, root, "owner/repo", "skills/math", commit)
	if err != nil {
		t.Fatal(err)
	}
	file := filepath.Join(root, "skills", item.Directory, "SKILL.md")
	if err := os.WriteFile(file, []byte("edited"), 0600); err != nil {
		t.Fatal(err)
	}
	if _, err := installGitHubSkill(server.Client(), server.URL, root, "owner/repo", "skills/math", commit); err != nil {
		t.Fatal(err)
	}
	text, err := os.ReadFile(file)
	if err != nil || string(text) != "edited" {
		t.Fatalf("user changes lost: %s %v", text, err)
	}
	state, err := loadLibrary(root)
	if err != nil || len(state.Skills) != 1 || state.Skills[0].Commit != commit {
		t.Fatalf("bad state: %+v %v", state, err)
	}
	if !strings.Contains(string(state.Extra["mcp"]), "existing") {
		t.Fatalf("other library data lost: %s", state.Extra["mcp"])
	}
}

func TestExtractRejectsTraversal(t *testing.T) {
	data := archive(t, "repo/skill/../../outside", "bad", tar.TypeReg)
	if err := extractSkill(bytes.NewReader(data), t.TempDir(), "skill"); err == nil {
		t.Fatal("unsafe path accepted")
	}
}

func TestLoadLibraryBoundsStateFile(t *testing.T) {
	cases := []struct {
		name    string
		content []byte
		missing bool
		wantErr string
	}{
		{name: "small valid state", content: []byte(`{"skills":[]}`)},
		{name: "missing file", missing: true},
		{
			name:    "oversized file",
			content: bytes.Repeat([]byte("A"), maxLibraryBytes+1),
			wantErr: fmt.Sprintf("library state is too large (limit %d bytes)", maxLibraryBytes),
		},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			root := t.TempDir()
			if !tc.missing {
				if err := os.WriteFile(filepath.Join(root, "library.json"), tc.content, 0600); err != nil {
					t.Fatal(err)
				}
			}
			state, err := loadLibrary(root)
			if tc.wantErr != "" {
				if err == nil || !strings.Contains(err.Error(), tc.wantErr) {
					t.Fatalf("want error containing %q, got %v", tc.wantErr, err)
				}
				return
			}
			if err != nil {
				t.Fatal(err)
			}
			if state.Skills == nil || len(state.Skills) != 0 {
				t.Fatalf("want empty non-nil skills, got %#v", state.Skills)
			}
		})
	}
}
