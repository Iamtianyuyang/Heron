package main

import (
	"encoding/json"
	"io"
	"net/http"
	"strings"
	"testing"
)

const zTestID = "LOCALTEST123"
const zPersonal = `{"key":"ARTICLE1","version":7,"data":{"itemType":"journalArticle","title":"Diffusion","creators":[{"creatorType":"author","name":"Ho"}],"tags":[{"tag":"paper","type":1}],"extra":"private"}}`
const zTestNote = `{"key":"NOTETEST","version":7,"data":{"itemType":"note","parentItem":"ARTICLE1","note":"<p>My &amp; notes<br/>line two</p>"}}`
const zTestAttachment = `{"key":"PDFITEM1","version":7,"data":{"itemType":"attachment","parentItem":"ARTICLE1","filename":"DDPM paper.pdf","contentType":"application/pdf","path":"private"}}`
const zTestAnnotation = `{"key":"HIGHLITE","version":7,"data":{"itemType":"annotation","parentItem":"PDFITEM1","annotationText":"quote","annotationComment":"comment","annotationPageLabel":"3","annotationPosition":"private"}}`

func zFixture(t *testing.T, respond func(*http.Request) (int, string)) *http.Client {
	t.Helper()
	return &http.Client{Transport: researchTransport(func(r *http.Request) (*http.Response, error) {
		if r.URL.Scheme != "http" || r.URL.Host != "127.0.0.1:23119" || !strings.HasPrefix(r.URL.Path, "/api/") || r.Header.Get("Cookie") != "" || r.Header.Get("Zotero-API-Version") != "3" {
			t.Fatalf("bad endpoint %s", r.URL)
		}
		status, payload := respond(r)
		h := http.Header{}
		h.Set("Zotero-Server-ID", zTestID)
		h.Set("Last-Modified-Version", "18")
		h.Set("Location", "https://example.invalid/path")
		return &http.Response{StatusCode: status, Body: io.NopCloser(strings.NewReader(payload)), Header: h}, nil
	})}
}
func zMarshal(t *testing.T, v any) string {
	t.Helper()
	b, e := json.Marshal(v)
	if e != nil {
		t.Fatal(e)
	}
	return string(b)
}
func TestZoteroScopesAndSubset(t *testing.T) {
	n := 0
	c := zFixture(t, func(r *http.Request) (int, string) {
		n++
		if r.Method != "GET" || r.Header.Get("Zotero-API-Key") != "" {
			t.Fatal("not a read")
		}
		switch r.URL.Path {
		case "/api/groups/82/items/top":
			if r.URL.Query().Get("q") != "DDPM&tag" || r.URL.Query().Get("start") != "20" {
				t.Fatal(r.URL)
			}
			return 200, "[" + zPersonal + "," + zTestNote + "," + zTestAnnotation + "]"
		case "/api/users/0/items/ARTICLE1/children":
			return 200, "[" + zTestAttachment + "," + zTestNote + "]"
		case "/api/users/0/items/PDFITEM1/children":
			return 200, "[" + zTestAnnotation + "]"
		}
		t.Fatal(r.URL)
		return 500, ""
	})
	for _, v := range []struct {
		req      zSelection
		expected string
	}{
		{zSelection{Action: "search", Group: "82", Start: 20, Query: "DDPM&tag"}, "Diffusion"},
		{zSelection{Action: "notes", Key: "ARTICLE1"}, "My \\u0026 notes"},
		{zSelection{Action: "attachments", Key: "ARTICLE1"}, "DDPM paper.pdf"},
		{zSelection{Action: "annotations", Key: "PDFITEM1"}, "comment"},
	} {
		r, err := zRead(c, zMarshal(t, v.req))
		if err != nil {
			t.Fatal(err)
		}
		data := zMarshal(t, r)
		if strings.Contains(data, "private") || !strings.Contains(data, v.expected) || len(r.(zResponse).Rows) != 1 {
			t.Fatal(data)
		}
	}
	for _, req := range []zSelection{{Action: "notes", Key: "../items"}, {Action: "item", Group: "0/42", Key: "ARTICLE1"}, {Action: "note", Key: "NOTETEST"}, {Action: "search", Query: "a", Server: "x\nX"}} {
		if _, e := zRead(c, zMarshal(t, req)); e == nil {
			t.Fatal(req)
		}
	}
	if n != 4 {
		t.Fatal(n)
	}
	if _, e := zRead(c, zMarshal(t, zSelection{Action: "attachments", Key: "ARTICLE1", Server: "AnotherDatabase"})); e != zChanged {
		t.Fatal(e)
	}
}
func TestZoteroAttachmentAndRedirect(t *testing.T) {
	uri := "file:///C:/papers/DDPM%20paper.pdf"
	code := 200
	count := 0
	c := zFixture(t, func(r *http.Request) (int, string) {
		count++
		if r.URL.Path == "/api/users/0/items/PDFITEM1" {
			return code, zTestAttachment
		}
		if r.URL.Path != "/api/users/0/items/PDFITEM1/file/view/url" {
			t.Fatal(r.URL)
		}
		return 200, uri
	})
	req := zMarshal(t, zSelection{Action: "file", Key: "PDFITEM1", Parent: "ARTICLE1"})
	r, err := zRead(c, req)
	if err != nil || r.(zResponse).File != uri {
		t.Fatal(r, err)
	}
	for _, bad := range []string{"file://peer/share/file.pdf", "file:///C:/foo/%2e%2e/data.pdf", "http://localhost/a.pdf", "file:///C:/t.txt", "file:////host/file.pdf", "file:///C:/file%00.pdf"} {
		uri = bad
		if _, e := zRead(c, req); e == nil {
			t.Fatal(bad)
		}
	}
	count = 0
	code = 302
	if _, e := zRead(c, req); e == nil || count != 1 {
		t.Fatal("redirect")
	}
}
func TestZoteroGuardedChanges(t *testing.T) {
	key := strings.Repeat("x", 32)
	for _, example := range []struct{ kind, name, before, after, field string }{
		{"tags", "ARTICLE1", "paper", "paper\nnew tag", "tags"},
		{"newNote", "ARTICLE1", "", "a < b\nx & y", "note"},
		{"note", "NOTETEST", "My & notes\nline two", "a < b\nx & y", "note"},
		{"annotation", "HIGHLITE", "comment", "replacement", "annotationComment"},
	} {
		t.Run(example.kind, func(t *testing.T) {
			grants, writes := 0, 0
			status := 204
			c := zFixture(t, func(r *http.Request) (int, string) {
				if r.Header.Get("Zotero-Server-ID") != zTestID {
					t.Fatal("server")
				}
				path := strings.TrimPrefix(r.URL.Path, "/api/")
				if path == "local/authorize" {
					grants++
					if r.Method != "POST" || r.Header.Get("Zotero-API-Key") != "" {
						t.Fatal("authorization request")
					}
					return 200, zMarshal(t, map[string]any{"key": key, "remember": true})
				}
				if !strings.HasPrefix(path, "groups/42/items") {
					t.Fatal(r.URL)
				}
				if r.Method == "GET" {
					if r.Header.Get("Zotero-API-Key") != "" {
						t.Fatal("credential in read")
					}
					return 200, map[string]string{"ARTICLE1": zPersonal, "NOTETEST": zTestNote, "PDFITEM1": zTestAttachment, "HIGHLITE": zTestAnnotation}[strings.TrimPrefix(path, "groups/42/items/")]
				}
				writes++
				if r.Header.Get("Zotero-API-Key") != key || strings.Contains(r.URL.String(), key) {
					t.Fatal("credential placement")
				}
				data, _ := io.ReadAll(r.Body)
				content := string(data)
				if !strings.Contains(content, example.field) || strings.Contains(content, "private") || strings.Contains(content, "annotationText") {
					t.Fatal(content)
				}
				if example.field == "note" && !strings.Contains(content, "lt;") {
					t.Fatal(content)
				}
				if example.field == "tags" && (!strings.Contains(content, "new tag") || !strings.Contains(content, `"type":1`)) {
					t.Fatal(content)
				}
				if example.kind == "newNote" {
					if r.Method != "POST" || r.Header.Get("If-Unmodified-Since-Version") != "18" || path != "groups/42/items" {
						t.Fatal("creation preconditions")
					}
					if status == 412 {
						return 412, ""
					}
					return 200, `{"successful":{"0":{"key":"CREATED1"}},"failed":{}}`
				}
				if r.Method != "PATCH" || !strings.HasSuffix(path, "/"+example.name) || r.Header.Get("If-Unmodified-Since-Version") != "7" {
					t.Fatal("precondition")
				}
				return status, ""
			})
			q := zChange{Server: zTestID, Action: example.kind, Group: "42", Key: example.name, Version: 7, Revision: 18,
				Parent: "ARTICLE1", Attachment: "PDFITEM1", Before: example.before, Text: example.after}
			r, err := zWrite(c, zMarshal(t, q))
			if err != nil || strings.Contains(zMarshal(t, r), key) || grants != 1 || writes != 1 {
				t.Fatal(r, err)
			}
			status = 412
			if _, err = zWrite(c, zMarshal(t, q)); err != zChanged || grants != 2 || writes != 2 {
				t.Fatal("no retry", err)
			}
			q.Version = 6
			if _, err = zWrite(c, zMarshal(t, q)); err != zChanged || grants != 2 {
				t.Fatal("old version authorized")
			}
			q.Version = 7
			q.Before = "wrong"
			if _, err = zWrite(c, zMarshal(t, q)); err == nil || grants != 2 {
				t.Fatal("wrong content authorized")
			}
			q.Before = example.before
			q.Server = ""
			if _, err = zWrite(c, zMarshal(t, q)); err == nil || grants != 2 {
				t.Fatal("old Zotero accepted")
			}
		})
	}
}
func TestZoteroPreservesRichTextAndHandlesDenied(t *testing.T) {
	if text, protect := zPlain("<p><strong>test</strong></p>"); !protect || text != "test" {
		t.Fatal(text)
	}
	for _, s := range []string{"Note\nx", "a < b && b > c", "<img src=foo>", "中文\n𝛽"} {
		if v, protect := zPlain(zNote(s)); v != s || protect {
			t.Fatal(v)
		}
	}
	c := zFixture(t, func(r *http.Request) (int, string) { return 403, "private" })
	if _, err := zRead(c, `{"action":"item","key":"ARTICLE1"}`); err != zDenied || strings.Contains(err.Error(), "private") {
		t.Fatal(err)
	}
}
