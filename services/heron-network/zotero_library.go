package main

import (
	"bytes"
	"encoding/json"
	"errors"
	"html"
	"io"
	"net/http"
	"net/url"
	"regexp"
	"strconv"
	"strings"
	"time"
	"unicode/utf8"
)

// Local API only. The renderer cannot supply an origin, HTTP method, header,
// path, key file or redirect target. Read and write use distinct RPCs.
const zoteroBase = "http://127.0.0.1:23119/api/"

var (
	zKey       = regexp.MustCompile("^[0-9A-Z]{8}$")
	zServer    = regexp.MustCompile("^[A-Za-z0-9_-]{1,96}$")
	zGroup     = regexp.MustCompile("^[1-9][0-9]{0,14}$")
	zMalformed = errors.New("Zotero 返回的信息不完整，请检查文库和条目。")
	zChanged   = errors.New("文库或条目已变化，请重新预览并核对差异。")
	zDenied    = errors.New("Zotero 未允许此操作。可继续使用本机论文或导入 JSON。")
	zTooLarge  = errors.New("Zotero 返回内容过大，请缩小范围。")
	zMissing   = errors.New("未找到对应条目。保留两侧内容，不同步删除。")
	htmlBreak  = regexp.MustCompile("(?i)<br\\s*/?>")
	htmlTag    = regexp.MustCompile("<[^>]*>")
)

type zSelection struct {
	Action string `json:"action"`
	Group  string `json:"group"`
	Server string `json:"server"`
	Key    string `json:"key"`
	Parent string `json:"parent"`
	Query  string `json:"query"`
	Start  int    `json:"start"`
}
type zRow struct {
	Key       string   `json:"key"`
	Version   int64    `json:"version"`
	Parent    string   `json:"parent,omitempty"`
	Kind      string   `json:"kind"`
	Title     string   `json:"title,omitempty"`
	Text      string   `json:"text,omitempty"`
	Authors   string   `json:"authors,omitempty"`
	Tags      []string `json:"tags,omitempty"`
	Quote     string   `json:"quote,omitempty"`
	Page      string   `json:"page,omitempty"`
	Protected bool     `json:"protected,omitempty"`
}
type zResponse struct {
	Server   string `json:"server"`
	Rows     []zRow `json:"rows"`
	Revision int64  `json:"revision,omitempty"`
	More     bool   `json:"more,omitempty"`
	File     string `json:"file,omitempty"`
}
type zTag struct {
	Tag  string `json:"tag"`
	Type int    `json:"type,omitempty"`
}
type zRaw struct {
	Key     string
	Version int64
	Data    struct {
		ItemType, Title, Filename, ParentItem, ContentType           string
		Note, AnnotationComment, AnnotationText, AnnotationPageLabel string
		Tags                                                         []zTag
		Creators                                                     []struct{ FirstName, LastName, Name, CreatorType string }
		Deleted                                                      int
	}
}
type zPacket struct {
	server   string
	modified int64
	body     []byte
}

func zScope(group string) (string, error) {
	if group == "" {
		return "users/0", nil
	}
	if !zGroup.MatchString(group) {
		return "", zMalformed
	}
	return "groups/" + group, nil
}
func zHTTP(client *http.Client, server, method, route string, body []byte, headers map[string]string) (zPacket, error) {
	var out zPacket
	if server != "" && !zServer.MatchString(server) {
		return out, zMalformed
	}
	c := *client
	c.Timeout = 9 * time.Second
	if route == "local/authorize" {
		c.Timeout = 70 * time.Second
	}
	c.Jar = nil
	c.CheckRedirect = func(*http.Request, []*http.Request) error { return http.ErrUseLastResponse }
	if c.Transport == nil {
		c.Transport = &http.Transport{DisableKeepAlives: true}
	}
	req, err := http.NewRequest(method, zoteroBase+route, bytes.NewReader(body))
	if err != nil {
		return out, zMalformed
	}
	req.Header.Set("Zotero-API-Version", "3")
	if len(body) > 0 {
		req.Header.Set("Content-Type", "application/json")
	}
	if server != "" {
		req.Header.Set("Zotero-Server-ID", server)
	}
	for k, v := range headers {
		req.Header.Set(k, v)
	}
	resp, err := c.Do(req)
	if err != nil {
		return out, errors.New("未收到本机 Zotero 确认。若正在回写，请先核对目标再重试。")
	}
	defer resp.Body.Close()
	switch resp.StatusCode {
	case 401, 403:
		return out, zDenied
	case 404:
		return out, zMissing
	case 409, 412, 428:
		return out, zChanged
	case 429:
		return out, errors.New("Zotero 请求过多，请稍后重试。")
	case 200, 201, 204:
	default:
		return out, errors.New("本机 Zotero 不支持此操作或请求未完成，请先刷新核对。")
	}
	id := resp.Header.Get("Zotero-Server-ID")
	if (server != "" && id != server) || (id != "" && !zServer.MatchString(id)) {
		return out, zChanged
	}
	out.server = id
	if v := resp.Header.Get("Last-Modified-Version"); v != "" {
		if out.modified, err = strconv.ParseInt(v, 10, 64); err != nil || out.modified < 0 {
			return out, zMalformed
		}
	}
	const limit = 2 << 20
	data, err := io.ReadAll(io.LimitReader(resp.Body, limit+1))
	if err != nil || !utf8.Valid(data) {
		return out, zMalformed
	}
	if len(data) > limit {
		return out, zTooLarge
	}
	out.body = data
	return out, nil
}

// Preserve markup in Zotero. Only notes with Heron's exact plain text
// encoding are eligible for replacement. Other notes stay import-only.
func zNote(text string) string {
	return "<p>" + strings.ReplaceAll(html.EscapeString(text), "\n", "<br/>") + "</p>"
}
func zPlain(raw string) (string, bool) {
	body := strings.TrimSuffix(strings.TrimPrefix(raw, "<p>"), "</p>")
	text := html.UnescapeString(htmlTag.ReplaceAllString(htmlBreak.ReplaceAllString(strings.ReplaceAll(body, "</p>", "\n"), "\n"), ""))
	return text, zNote(text) != raw
}
func zProjectItem(item zRaw, kind string) (zRow, bool) {
	data := item.Data
	row := zRow{Key: item.Key, Version: item.Version, Kind: data.ItemType, Parent: data.ParentItem}
	if !zKey.MatchString(row.Key) || item.Version < 0 || data.Deleted != 0 {
		return row, false
	}
	switch kind {
	case "notes":
		if row.Kind != "note" {
			return row, false
		}
		row.Text, row.Protected = zPlain(data.Note)
	case "annotations":
		if row.Kind != "annotation" {
			return row, false
		}
		row.Text, row.Quote, row.Page = data.AnnotationComment, data.AnnotationText, data.AnnotationPageLabel
	case "attachments":
		if row.Kind != "attachment" || data.ContentType != "application/pdf" {
			return row, false
		}
		row.Title = data.Filename
		if row.Title == "" {
			row.Title = data.Title
		}
	default:
		if row.Parent != "" || row.Kind == "" || row.Kind == "attachment" || row.Kind == "note" || row.Kind == "annotation" || data.Title == "" {
			return row, false
		}
		row.Title = data.Title
		for _, v := range data.Tags {
			if v.Tag != "" {
				row.Tags = append(row.Tags, v.Tag)
			}
		}
		people := []string{}
		for _, p := range data.Creators {
			if p.CreatorType != "author" {
				continue
			}
			name := strings.TrimSpace(p.FirstName + " " + p.LastName)
			if p.Name != "" {
				name = p.Name
			}
			if name != "" {
				people = append(people, name)
			}
		}
		row.Authors = strings.Join(people, ", ")
	}
	return row, true
}
func zGet(client *http.Client, server, scope, key string) (zRaw, error) {
	var item zRaw
	if !zKey.MatchString(key) {
		return item, zMalformed
	}
	data, err := zHTTP(client, server, "GET", scope+"/items/"+key, nil, nil)
	if err != nil {
		return item, err
	}
	if json.Unmarshal(data.body, &item) != nil || item.Key != key || item.Data.ItemType == "" || item.Version < 0 {
		return item, zMalformed
	}
	if item.Data.Deleted != 0 {
		return item, zMissing
	}
	return item, nil
}
func zRead(client *http.Client, raw string) (any, error) {
	var req zSelection
	if len(raw) > 8192 || json.Unmarshal([]byte(raw), &req) != nil || req.Start < 0 || req.Start > 1000000 {
		return nil, zMalformed
	}
	scope, err := zScope(req.Group)
	if err != nil {
		return nil, err
	}
	route := scope + "/items/"
	values := url.Values{"limit": {"21"}, "start": {strconv.Itoa(req.Start)}}
	switch req.Action {
	case "search":
		term := strings.TrimSpace(req.Query)
		if term == "" || len(term) > 320 || strings.ContainsAny(term, "\n\r\x00") {
			return nil, zMalformed
		}
		values.Set("q", term)
		route += "top"
	case "notes", "annotations", "attachments":
		if !zKey.MatchString(req.Key) {
			return nil, zMalformed
		}
		values.Set("itemType", strings.TrimSuffix(req.Action, "s"))
		route += req.Key + "/children"
	case "item", "file":
		if !zKey.MatchString(req.Key) {
			return nil, zMalformed
		}
		route += req.Key
	default:
		return nil, zMalformed
	}
	if req.Action != "item" && req.Action != "file" {
		route += "?" + values.Encode()
	}
	packet, err := zHTTP(client, req.Server, "GET", route, nil, nil)
	if err != nil {
		return nil, err
	}
	out := zResponse{Rows: []zRow{}, Server: packet.server, Revision: packet.modified}
	if req.Action == "item" || req.Action == "file" {
		var item zRaw
		if json.Unmarshal(packet.body, &item) != nil || item.Key != req.Key {
			return nil, zMalformed
		}
		if req.Action == "item" {
			row, ok := zProjectItem(item, "item")
			if !ok {
				return nil, zMissing
			}
			out.Rows = append(out.Rows, row)
			return out, nil
		}
		if _, ok := zProjectItem(item, "attachments"); !ok || !zKey.MatchString(req.Parent) || item.Data.ParentItem != req.Parent {
			return nil, zChanged
		}
		file, err := zHTTP(client, packet.server, "GET", route+"/file/view/url", nil, nil)
		if err != nil {
			return nil, err
		}
		rawURL := strings.TrimSpace(string(file.body))
		u, err := url.Parse(rawURL)
		if err != nil || len(rawURL) > 8192 || !strings.HasPrefix(rawURL, "file:///") || u.Scheme != "file" || u.Host != "" || u.User != nil ||
			u.RawQuery != "" || u.Fragment != "" || !strings.HasSuffix(strings.ToLower(u.Path), ".pdf") || strings.HasPrefix(u.Path, "//") || strings.ContainsAny(u.Path, "\r\n\x00\\") {
			return nil, zMalformed
		}
		for _, p := range strings.Split(u.Path, "/") {
			if p == ".." || p == "." {
				return nil, zMalformed
			}
		}
		out.File = rawURL
		return out, nil
	}
	var list []zRaw
	if json.Unmarshal(packet.body, &list) != nil || list == nil {
		return nil, zMalformed
	}
	if len(list) > 20 {
		list = list[:20]
		out.More = true
	}
	for _, v := range list {
		if req.Action != "search" && v.Data.ParentItem != req.Key {
			continue
		}
		if row, ok := zProjectItem(v, req.Action); ok {
			out.Rows = append(out.Rows, row)
		}
	}
	return out, nil
}
