package main

import (
	"archive/tar"
	"bytes"
	"compress/gzip"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"io/fs"
	"net/http"
	"os"
	"path"
	"path/filepath"
	"regexp"
	"strings"
)

type skillSource struct {
	Kind string `json:"kind"`
	Repo string `json:"repo"`
	Ref  string `json:"ref"`
	Path string `json:"path"`
}

type installedSkill struct {
	Name      string      `json:"name"`
	Source    skillSource `json:"source"`
	Agents    []string    `json:"agents"`
	Commit    string      `json:"commit"`
	Directory string      `json:"directory"`
}

type libraryState struct {
	Skills []installedSkill           `json:"skills"`
	Extra  map[string]json.RawMessage `json:"-"`
}

const maxLibraryBytes = 4 << 20

var commitPattern = regexp.MustCompile(`^[0-9a-f]{40}$`)
var directoryPattern = regexp.MustCompile(`^[0-9a-f]{64}$`)
var repoPartPattern = regexp.MustCompile(`^[A-Za-z0-9_-][A-Za-z0-9_.-]*$`)

func validRepository(repo string) bool {
	parts := strings.Split(repo, "/")
	return len(parts) == 2 && repoPartPattern.MatchString(parts[0]) && repoPartPattern.MatchString(parts[1]) && parts[0] != "." && parts[0] != ".." && parts[1] != "." && parts[1] != ".."
}

func loadLibrary(root string) (libraryState, error) {
	var state libraryState
	file, err := os.Open(filepath.Join(root, "library.json"))
	if errors.Is(err, os.ErrNotExist) {
		return libraryState{Skills: []installedSkill{}}, nil
	}
	if err != nil {
		return state, err
	}
	defer file.Close()
	b, err := io.ReadAll(io.LimitReader(file, maxLibraryBytes+1))
	if err != nil {
		return state, err
	}
	if len(b) > maxLibraryBytes {
		return state, fmt.Errorf("library state is too large (limit %d bytes)", maxLibraryBytes)
	}
	if err := json.Unmarshal(b, &state); err != nil {
		return state, err
	}
	if err := json.Unmarshal(b, &state.Extra); err != nil {
		return state, err
	}
	if state.Extra == nil {
		return state, errors.New("invalid library state")
	}
	if raw := state.Extra["skills"]; len(raw) > 0 {
		decoder := json.NewDecoder(bytes.NewReader(raw))
		decoder.DisallowUnknownFields()
		var records []installedSkill
		if err := decoder.Decode(&records); err != nil {
			return state, fmt.Errorf("unsupported library skill record: %w", err)
		}
	}
	delete(state.Extra, "skills")
	for _, skill := range state.Skills {
		if skill.Source.Kind != "github" || !validRepository(skill.Source.Repo) || skill.Source.Ref != skill.Commit || !commitPattern.MatchString(skill.Commit) || !directoryPattern.MatchString(skill.Directory) {
			return state, errors.New("unsupported library skill record")
		}
	}
	if state.Skills == nil {
		state.Skills = []installedSkill{}
	}
	return state, nil
}

func saveLibrary(root string, state libraryState) error {
	fields := state.Extra
	if fields == nil {
		fields = make(map[string]json.RawMessage)
	}
	skills, err := json.Marshal(state.Skills)
	if err != nil {
		return err
	}
	fields["skills"] = skills
	data, err := json.MarshalIndent(fields, "", "  ")
	if err != nil {
		return err
	}
	file, err := os.CreateTemp(root, ".library-*.tmp")
	if err != nil {
		return err
	}
	defer os.Remove(file.Name())
	if _, err := file.Write(data); err != nil {
		file.Close()
		return err
	}
	if err := file.Sync(); err != nil {
		file.Close()
		return err
	}
	if err := file.Close(); err != nil {
		return err
	}
	return os.Rename(file.Name(), filepath.Join(root, "library.json"))
}

// Archive handling adapts Magpie internal/library/skills.go at fb711ae0fde792fce96f39035fe4cf98d69103ab; see LICENSE.magpie.
func installGitHubSkill(client *http.Client, baseURL, root, repo, skillPath, commit string) (installedSkill, error) {
	var result installedSkill
	if !validRepository(repo) || !commitPattern.MatchString(commit) || (skillPath != "." && (!fs.ValidPath(skillPath) || strings.Contains(skillPath, `\`))) {
		return result, errors.New("invalid repository, skill path or commit")
	}
	state, err := loadLibrary(root)
	if err != nil {
		return result, err
	}
	for _, s := range state.Skills {
		if s.Source.Repo == repo && s.Source.Path == skillPath && s.Commit == commit {
			return s, nil
		}
	}
	if err := os.MkdirAll(filepath.Join(root, "skills"), 0o700); err != nil {
		return result, err
	}
	info, err := os.Lstat(filepath.Join(root, "skills"))
	if err != nil || !info.IsDir() || info.Mode()&os.ModeSymlink != 0 {
		return result, errors.New("unsafe skills directory")
	}
	hash := sha256.Sum256([]byte(repo + "\x00" + skillPath + "\x00" + commit))
	dir := hex.EncodeToString(hash[:])
	name := path.Base(skillPath)
	if skillPath == "." {
		name = path.Base(repo)
	}
	result = installedSkill{Name: name, Source: skillSource{Kind: "github", Repo: repo, Ref: commit, Path: skillPath}, Agents: []string{}, Commit: commit, Directory: dir}
	final := filepath.Join(root, "skills", dir)
	if _, err := os.Lstat(final); err == nil {
		return installedSkill{}, errors.New("skill directory already exists")
	} else if !errors.Is(err, os.ErrNotExist) {
		return installedSkill{}, err
	}
	resp, err := client.Get(baseURL + "/" + repo + "/tar.gz/" + commit)
	if err != nil {
		return installedSkill{}, err
	}
	defer resp.Body.Close()
	if resp.StatusCode != http.StatusOK {
		return installedSkill{}, fmt.Errorf("GitHub returned %s", resp.Status)
	}
	stage, err := os.MkdirTemp(filepath.Join(root, "skills"), ".install-*")
	if err != nil {
		return installedSkill{}, err
	}
	defer os.RemoveAll(stage)
	if err := extractSkill(io.LimitReader(resp.Body, 64<<20), stage, skillPath); err != nil {
		return installedSkill{}, err
	}
	if err := os.Rename(stage, final); err != nil {
		return installedSkill{}, err
	}
	state.Skills = append(state.Skills, result)
	if err := saveLibrary(root, state); err != nil {
		if rollbackErr := os.Rename(final, stage); rollbackErr != nil {
			return installedSkill{}, fmt.Errorf("library record failed: %w; installed files remain at %s", err, final)
		}
		return installedSkill{}, fmt.Errorf("library record failed: %w", err)
	}
	return result, nil
}

func extractSkill(input io.Reader, dst, skillPath string) error {
	gz, err := gzip.NewReader(input)
	if err != nil {
		return err
	}
	defer gz.Close()
	decompressed := &io.LimitedReader{R: gz, N: 128<<20 + 1}
	tr := tar.NewReader(decompressed)
	var total int64
	var files int
	found := false
	for {
		header, err := tr.Next()
		if errors.Is(err, io.EOF) {
			break
		}
		if err != nil {
			return err
		}
		_, rel, ok := strings.Cut(header.Name, "/")
		if !ok || rel == "" {
			continue
		}
		if skillPath != "." {
			if !strings.HasPrefix(rel, skillPath+"/") {
				continue
			}
			rel = strings.TrimPrefix(rel, skillPath+"/")
		}
		if rel == "" || header.Typeflag == tar.TypeDir {
			continue
		}
		if !fs.ValidPath(rel) || strings.Contains(rel, `\`) || !filepath.IsLocal(filepath.FromSlash(rel)) || header.Typeflag != tar.TypeReg {
			return errors.New("archive contains an unsafe entry")
		}
		files++
		if files > 10000 {
			return errors.New("skill archive has too many files")
		}
		total += header.Size
		if header.Size < 0 || total > 32<<20 {
			return errors.New("skill archive is too large")
		}
		target := filepath.Join(dst, filepath.FromSlash(rel))
		if err := os.MkdirAll(filepath.Dir(target), 0o700); err != nil {
			return err
		}
		mode := os.FileMode(0o600)
		if header.Mode&0o111 != 0 {
			mode = 0o700
		}
		file, err := os.OpenFile(target, os.O_CREATE|os.O_EXCL|os.O_WRONLY, mode)
		if err != nil {
			return err
		}
		_, copyErr := io.Copy(file, tr)
		closeErr := file.Close()
		if copyErr != nil {
			return copyErr
		}
		if closeErr != nil {
			return closeErr
		}
		if path.Clean(rel) == "SKILL.md" {
			found = true
		}
	}
	if decompressed.N <= 1 {
		return errors.New("repository archive is too large")
	}
	if !found {
		return errors.New("skill path has no SKILL.md")
	}
	return nil
}
