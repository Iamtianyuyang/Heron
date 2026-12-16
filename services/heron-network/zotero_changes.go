package main

import (
	"encoding/json"
	"errors"
	"net/http"
	"strconv"
	"strings"
)

type zChange struct {
	Action     string `json:"action"`
	Server     string `json:"server"`
	Group      string `json:"group"`
	Key        string `json:"key"`
	Parent     string `json:"parent"`
	Attachment string `json:"attachment"`
	Version    int64  `json:"version"`
	Revision   int64  `json:"revision"`
	Before     string `json:"before"`
	Text       string `json:"text"`
}

func zAddTags(tags []zTag, proposed string) ([]zTag, error) {
	seen := map[string]bool{}
	for _, v := range tags {
		seen[v.Tag] = true
	}
	if len(proposed) > 8192 {
		return nil, zTooLarge
	}
	n := len(tags)
	for _, text := range strings.Split(proposed, "\n") {
		label := strings.TrimSpace(text)
		if len(label) > 250 {
			return nil, zTooLarge
		}
		if label == "" || seen[label] {
			continue
		}
		tags = append(tags, zTag{Tag: label})
		seen[label] = true
	}
	if n == len(tags) {
		return nil, errors.New("目标已包含这些标签。")
	}
	if len(tags) > 512 {
		return nil, zTooLarge
	}
	return tags, nil
}

// A fresh local authorization is requested only after all preconditions hold.
// Keys never enter the JSON-lines protocol, even when the user picks "Always".
func zWrite(client *http.Client, raw string) (any, error) {
	var req zChange
	if len(raw) > 300000 || json.Unmarshal([]byte(raw), &req) != nil || !zServer.MatchString(req.Server) ||
		!zKey.MatchString(req.Key) || !zKey.MatchString(req.Parent) || req.Version <= 0 ||
		len(req.Text) > 48000 || len(req.Before) > 48000 || strings.TrimSpace(req.Text) == "" || strings.ContainsAny(req.Text, "\x00\r") {
		return nil, zMalformed
	}
	scope, err := zScope(req.Group)
	if err != nil {
		return nil, err
	}
	item, err := zGet(client, req.Server, scope, req.Key)
	if err != nil {
		return nil, err
	}
	if item.Version != req.Version {
		return nil, zChanged
	}
	method, route, version := "PATCH", scope+"/items/"+req.Key, req.Version
	var payload any
	switch req.Action {
	case "newNote", "tags":
		row, ok := zProjectItem(item, "item")
		if !ok || req.Key != req.Parent {
			return nil, zChanged
		}
		if req.Action == "newNote" {
			if req.Revision <= 0 || req.Before != "" {
				return nil, zChanged
			}
			method, route, version = "POST", scope+"/items", req.Revision
			payload = []any{map[string]string{"itemType": "note", "parentItem": req.Parent, "note": zNote(req.Text)}}
		} else {
			if req.Before != strings.Join(row.Tags, "\n") {
				return nil, zChanged
			}
			tags, err := zAddTags(item.Data.Tags, req.Text)
			if err != nil {
				return nil, err
			}
			payload = map[string]any{"tags": tags}
		}
	case "note":
		row, ok := zProjectItem(item, "notes")
		if !ok || row.Parent != req.Parent || row.Protected || row.Text != req.Before || req.Text == req.Before {
			return nil, zChanged
		}
		payload = map[string]string{"note": zNote(req.Text)}
	case "annotation":
		row, ok := zProjectItem(item, "annotations")
		if !ok || !zKey.MatchString(req.Attachment) || row.Parent != req.Attachment || row.Text != req.Before || req.Text == req.Before {
			return nil, zChanged
		}
		attachment, err := zGet(client, req.Server, scope, req.Attachment)
		if err != nil {
			return nil, err
		}
		if _, ok := zProjectItem(attachment, "attachments"); !ok || attachment.Data.ParentItem != req.Parent {
			return nil, zChanged
		}
		payload = map[string]string{"annotationComment": req.Text}
	default:
		return nil, zMalformed
	}
	body, err := json.Marshal(payload)
	if err != nil || len(body) > 320000 {
		return nil, zTooLarge
	}
	grant, err := zHTTP(client, req.Server, "POST", "local/authorize", []byte(`{"appName":"Heron"}`), nil)
	if err != nil {
		return nil, err
	}
	var auth struct{ Key string }
	if json.Unmarshal(grant.body, &auth) != nil || len(auth.Key) != 32 || !zServer.MatchString(auth.Key) {
		return nil, zDenied
	}
	packet, err := zHTTP(client, req.Server, method, route, body, map[string]string{
		"Zotero-API-Key":              auth.Key,
		"If-Unmodified-Since-Version": strconv.FormatInt(version, 10),
	})
	if err != nil {
		return nil, err
	}
	confirmed := req.Key
	if method == "POST" {
		var answer struct {
			Successful map[string]struct{ Key string }
			Success    map[string]string
			Failed     map[string]json.RawMessage
		}
		if json.Unmarshal(packet.body, &answer) != nil || len(answer.Failed) > 0 {
			return nil, zChanged
		}
		confirmed = answer.Successful["0"].Key
		if confirmed == "" {
			confirmed = answer.Success["0"]
		}
		if !zKey.MatchString(confirmed) {
			return nil, errors.New("尚未核实新笔记，请先刷新核对，避免重复添加。")
		}
	} else if len(packet.body) != 0 {
		return nil, errors.New("回写应答异常，请先核对目标。")
	}
	return map[string]string{"saved": confirmed, "server": packet.server}, nil
}
