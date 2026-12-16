package main

import (
	"encoding/json"
	"errors"
	"io"
	"net/http"
	"net/url"
	"strings"
	"time"
	"unicode/utf8"
)

// Keep note bodies, files, extra fields and sync metadata out of the renderer.
type localBibliography struct {
	Key  string `json:"key"`
	Data struct {
		ItemType string `json:"itemType"`
		Title    string `json:"title"`
		Creators []struct {
			Role  string `json:"creatorType"`
			First string `json:"firstName"`
			Last  string `json:"lastName"`
			Name  string `json:"name"`
		} `json:"creators"`
		Tags []struct {
			Tag string `json:"tag"`
		} `json:"tags"`
	} `json:"data"`
}

func zoteroItems(client *http.Client, term string, offset int) (any, error) {
	term = strings.TrimSpace(term)
	if len(term) < 2 || len(term) > 320 || strings.ContainsAny(term, "\r\n\x00") || offset != 0 {
		return nil, errors.New("请填写作者或题名关键词。")
	}
	fixed := *client
	fixed.Timeout = 5 * time.Second
	fixed.CheckRedirect = func(_ *http.Request, _ []*http.Request) error { return http.ErrUseLastResponse }
	fixed.Jar = nil
	// Production has no transport override. Do not use any proxy for loopback.
	if fixed.Transport == nil {
		t := &http.Transport{DisableKeepAlives: true}
		fixed.Transport = t
	}
	request, err := http.NewRequest(http.MethodGet, "http://127.0.0.1:23119/api/users/0/items/top?limit=20&q="+url.QueryEscape(term), nil)
	if err != nil {
		return nil, err
	}
	request.Header.Set("Zotero-API-Version", "3")
	response, err := fixed.Do(request)
	if err != nil {
		return nil, errors.New("无法连接本机 Zotero。请检查应用是否已打开，也可导入 JSON。")
	}
	defer response.Body.Close()
	if response.StatusCode == http.StatusForbidden {
		return nil, errors.New("Zotero 未允许本机读取。请在 Zotero 高级设置中检查本机通信权限，或改用 JSON 导入。")
	}
	if response.StatusCode != http.StatusOK {
		return nil, errors.New("本机 Zotero 暂不可用，请用 JSON 导入。")
	}
	data, err := io.ReadAll(io.LimitReader(response.Body, (2<<20)+1))
	var records []localBibliography
	if err != nil || len(data) > 2<<20 || !utf8.Valid(data) || json.Unmarshal(data, &records) != nil || len(records) > 20 {
		return nil, errors.New("Zotero 结果过多或格式不符，请缩小范围。")
	}
	visible := make([]localBibliography, 0, len(records))
	for _, item := range records {
		switch item.Data.ItemType {
		case "", "attachment", "note", "annotation":
			continue
		}
		if item.Key != "" && item.Data.Title != "" {
			visible = append(visible, item)
		}
	}
	encoded, err := json.Marshal(visible)
	if err != nil || len(encoded) > 512<<10 {
		return nil, errors.New("请缩小 Zotero 查询范围。")
	}
	return visible, nil
}
