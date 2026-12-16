package main

import (
	"archive/tar"
	"bytes"
	"compress/gzip"
	"encoding/base64"
	"encoding/json"
	"io"
	"net/http"
	"strings"
	"testing"
)

func TestSourceSnapshot(t *testing.T) {
	sha := strings.Repeat("a", 40)
	query := "source:test/demo@" + sha
	prefix := "demo-" + sha + "/"
	tarball := func(name string, flag byte) []byte {
		var buf bytes.Buffer
		z := gzip.NewWriter(&buf)
		w := tar.NewWriter(z)
		for _, file := range []string{".env", "dev/a.py", "lib/a.exe", "target/lib.rs", name} {
			body := "data"
			h := &tar.Header{Name: prefix + file, Typeflag: tar.TypeReg, Size: int64(len(body))}
			if file == name {
				h.Typeflag = flag
			}
			if h.Typeflag == tar.TypeSymlink {
				h.Size = 0
				h.Linkname = "/tmp"
				body = ""
			}
			if err := w.WriteHeader(h); err != nil {
				t.Fatal(err)
			}
			if _, err := w.Write([]byte(body)); err != nil {
				t.Fatal(err)
			}
		}
		if w.Close() != nil || z.Close() != nil {
			t.Fatal("incomplete fixture")
		}
		return buf.Bytes()
	}
	data := tarball("README.md", tar.TypeReg)
	hits := 0
	client := &http.Client{Transport: researchTransport(func(req *http.Request) (*http.Response, error) {
		hits++
		if req.URL.String() != "https://codeload.github.com/test/demo/tar.gz/"+sha {
			t.Fatal(req.URL)
		}
		return &http.Response{StatusCode: 200, Body: io.NopCloser(bytes.NewReader(data))}, nil
	})}
	var cache researchCache
	for _, input := range []string{"source:../tmp@" + sha, "source:test/demo@master", query + "?r=true", "source://test/demo@" + sha} {
		if _, err := cache.lookup(client, input, 0); err == nil {
			t.Fatal("invalid source", input)
		}
	}
	if hits != 0 {
		t.Fatal("invalid request went online")
	}
	got, err := cache.lookup(client, query, 0)
	if err != nil {
		t.Fatal(err)
	}
	body, err := base64.StdEncoding.DecodeString(got.(map[string]any)["data"].(string))
	var result sourceSnapshot
	if err != nil || json.Unmarshal(body, &result) != nil || result.Skipped != 3 || len(result.Files) != 2 || result.Files[0] != [2]string{"dev/a.py", "data"} || cache.paper != nil {
		t.Fatal("invalid import", string(body))
	}
	for _, bad := range [][]byte{data[:len(data)-3], tarball("../x.py", tar.TypeReg), tarball("lib/b.py", tar.TypeSymlink), tarball("C:/x.py", tar.TypeReg)} {
		if _, err = decodeSource(bad, "test/demo", sha); err == nil {
			t.Fatal("accepted unsafe archive")
		}
	}
	if _, err = decodeSource(data, "test/demo", strings.Repeat("b", 40)); err == nil {
		t.Fatal("wrong version")
	}
}

func TestSourceTotalLimit(t *testing.T) {
	sha := strings.Repeat("a", 40)
	var buf bytes.Buffer
	z := gzip.NewWriter(&buf)
	w := tar.NewWriter(z)
	body := bytes.Repeat([]byte{'X'}, 2<<20)
	for _, letter := range "abcdefghi" {
		if err := w.WriteHeader(&tar.Header{Name: "demo-" + sha + "/" + string(letter) + ".py", Typeflag: tar.TypeReg, Size: int64(len(body))}); err != nil {
			t.Fatal(err)
		}
		if _, err := w.Write(body); err != nil {
			t.Fatal(err)
		}
	}
	if w.Close() != nil || z.Close() != nil {
		t.Fatal("incomplete fixture")
	}
	if _, err := decodeSource(buf.Bytes(), "test/demo", sha); err == nil || err.Error() != "oversize source" {
		t.Fatal("missing aggregate limit", err)
	}
}

func TestPublicSearch(t *testing.T) {
	client := &http.Client{Transport: researchTransport(func(req *http.Request) (*http.Response, error) {
		if req.URL.Host != "api.github.com" || req.URL.Query().Get("q") != "one & two" || len(req.URL.Query()) != 2 {
			t.Fatal(req.URL)
		}
		return &http.Response{StatusCode: 200, Body: io.NopCloser(strings.NewReader(`{"items":[{"full_name":"owner/repo"}]}`))}, nil
	})}
	var cache researchCache
	if _, err := cache.lookup(client, "find:one & two", 0); err != nil {
		t.Fatal(err)
	}
}
