use super::args::*;
use super::patch::*;
use super::preview::*;
use super::*;

pub(super) fn search_tool(
    arguments: &Map<String, Value>,
    store: &SnapshotStore,
) -> RpcResult<Result<Value, String>> {
    expect_keys(arguments, &["query", "parentId", "offset", "excludeRoots"])?;
    let query = optional_query(arguments)?;
    let parent_id = optional_lookup_id(arguments, "parentId")?;
    let offset = optional_offset(arguments)?;
    let excluded = parse_exclude_roots(arguments)?;
    let result = (|| {
        let loaded = store.snapshot().map_err(snapshot_error)?;
        let (regions, links, visible) = visible_parts(&loaded.file);
        let selected = links
            .iter()
            .copied()
            .filter(|link| !is_excluded(link, &excluded))
            .collect::<Vec<_>>();
        let mut grouped: HashMap<&str, Vec<&Link>> = HashMap::new();
        for link in &selected {
            if let Some(region_id) = link.region_id.as_deref() {
                grouped.entry(region_id).or_default().push(link);
            }
        }
        let terms = query
            .to_lowercase()
            .split_whitespace()
            .map(str::to_string)
            .collect::<Vec<_>>();
        let found = regions
            .iter()
            .copied()
            .filter(|region| {
                if let Some(parent) = parent_id {
                    if derived_parent_id(region, &visible) != Some(parent) {
                        return false;
                    }
                }
                let targets = grouped
                    .get(region.id.as_str())
                    .map_or(&[][..], Vec::as_slice);
                let mut haystack = format!(
                    "{} {} {} {} {}",
                    region.label,
                    region.summary,
                    region.theory.path,
                    region.theory.start.text,
                    region.theory.end.text
                );
                for target in targets {
                    haystack.push(' ');
                    if let Some(symbol) = &target.code.symbol {
                        haystack.push_str(symbol);
                        haystack.push(' ');
                    }
                    haystack.push_str(&target.code.path);
                    haystack.push(' ');
                    haystack.push_str(&target.note);
                }
                let haystack = haystack.to_lowercase();
                terms.iter().all(|term| haystack.contains(term))
            })
            .collect::<Vec<_>>();
        let cards = found
            .iter()
            .skip(offset)
            .take(20)
            .map(|region| {
                let mut card = preview_json(region, &visible);
                if let Some(object) = card.as_object_mut() {
                    object.insert(
                        "summary".into(),
                        json!(truncate_chars(&region.summary, 240)),
                    );
                    object.insert(
                        "targets".into(),
                        json!(grouped.get(region.id.as_str()).map_or(0, Vec::len)),
                    );
                }
                card
            })
            .collect::<Vec<_>>();
        let next = offset.checked_add(20).filter(|next| *next < found.len());
        Ok(json!({
            "total": found.len(),
            "nextOffset": next,
            "cards": cards
        }))
    })();
    Ok(result)
}

pub(super) fn notes_tool(
    arguments: &Map<String, Value>,
    store: &SnapshotStore,
) -> RpcResult<Result<Value, String>> {
    expect_keys(
        arguments,
        &["query", "regionId", "linkId", "offset", "excludeRoots"],
    )?;
    let query = optional_query(arguments)?;
    let region_filter = optional_lookup_id(arguments, "regionId")?;
    let link_filter = optional_lookup_id(arguments, "linkId")?;
    let offset = optional_offset(arguments)?;
    let excluded = parse_exclude_roots(arguments)?;
    let result = (|| {
        let loaded = store.snapshot().map_err(snapshot_error)?;
        let (regions, links, visible) = visible_parts(&loaded.file);
        let selected = links
            .iter()
            .copied()
            .filter(|link| !is_excluded(link, &excluded))
            .collect::<Vec<_>>();
        let mut grouped: HashMap<&str, Vec<&Link>> = HashMap::new();
        for link in &selected {
            if let Some(region_id) = link.region_id.as_deref() {
                grouped.entry(region_id).or_default().push(link);
            }
        }
        let terms = query
            .trim()
            .to_lowercase()
            .split_whitespace()
            .map(str::to_string)
            .collect::<Vec<_>>();
        let mut found: Vec<(usize, Option<usize>, String)> = Vec::new();
        for (region_index, region) in regions.iter().enumerate() {
            if region_filter.is_some_and(|filter| filter != region.id) {
                continue;
            }
            let add = |link_index: Option<usize>,
                       text: &str,
                       found: &mut Vec<(usize, Option<usize>, String)>| {
                if text.trim().is_empty() {
                    return;
                }
                let link = link_index.and_then(|index| selected.get(index));
                if link_filter.is_some() && link.is_none_or(|link| link.id != link_filter.unwrap())
                {
                    return;
                }
                if link_filter.is_some() && link.is_none() {
                    return;
                }
                let mut haystack = format!("{} {}", region.label, text);
                if let Some(symbol) = link.and_then(|link| link.code.symbol.as_deref()) {
                    haystack.push(' ');
                    haystack.push_str(symbol);
                }
                let haystack = haystack.to_lowercase();
                if terms.iter().all(|term| haystack.contains(term)) {
                    found.push((region_index, link_index, text.to_string()));
                }
            };
            add(None, &region.summary, &mut found);
            if let Some(targets) = grouped.get(region.id.as_str()) {
                for link in targets {
                    let Some(link_index) = selected
                        .iter()
                        .position(|candidate| std::ptr::eq(*candidate, *link))
                    else {
                        continue;
                    };
                    add(Some(link_index), &link.note, &mut found);
                }
            }
        }
        let project = ProjectView::new(store.root().to_path_buf());
        let mut items = Vec::new();
        for (region_index, link_index, text) in found.iter().skip(offset).take(10) {
            let region = regions[*region_index];
            let base = preview_json_without_id(region, &visible);
            let item = if let Some(link_index) = link_index {
                let link = selected[*link_index];
                let mut source = project
                    .resolve_link(link, false, None)
                    .as_object()
                    .cloned()
                    .unwrap_or_default();
                let link_id = source
                    .remove("id")
                    .and_then(|value| value.as_str().map(str::to_string))
                    .unwrap_or_default();
                let link_review = source
                    .remove("review")
                    .unwrap_or_else(|| json!("confirmed"));
                let mut item = base.clone();
                item.insert("kind".into(), json!("link"));
                item.insert("text".into(), json!(text));
                item.insert("linkId".into(), json!(link_id));
                item.insert("linkReview".into(), link_review);
                item.insert(
                    "mirrorsRegion".into(),
                    json!(text.trim() == region.summary.trim()),
                );
                for (key, value) in source {
                    item.insert(key, value);
                }
                item
            } else {
                let mut item = base;
                item.insert("kind".into(), json!("region"));
                item.insert("text".into(), json!(text));
                item
            };
            items.push(Value::Object(item));
        }
        let next = offset.checked_add(10).filter(|next| *next < found.len());
        Ok(json!({
            "items": items,
            "total": found.len(),
            "nextOffset": next
        }))
    })();
    Ok(result)
}

pub(super) fn context_tool(
    arguments: &Map<String, Value>,
    store: &SnapshotStore,
) -> RpcResult<Result<Value, String>> {
    expect_keys(arguments, &["regionId", "offset", "excludeRoots"])?;
    let region_id = required_lookup_id(arguments, "regionId")?;
    let offset = optional_offset(arguments)?;
    let excluded = parse_exclude_roots(arguments)?;
    let result = (|| {
        let loaded = store.snapshot().map_err(snapshot_error)?;
        let (regions, links, visible) = visible_parts(&loaded.file);
        let region = regions
            .iter()
            .copied()
            .find(|region| region.id == region_id)
            .ok_or_else(|| "Unknown or muted region.".to_string())?;
        let targets = links
            .iter()
            .copied()
            .filter(|link| {
                link.region_id.as_deref() == Some(region_id) && !is_excluded(link, &excluded)
            })
            .collect::<Vec<_>>();
        let project = ProjectView::new(store.root().to_path_buf());
        let sources = targets
            .iter()
            .skip(offset)
            .take(4)
            .map(|link| project.resolve_link(link, true, None))
            .collect::<Vec<_>>();
        let children = regions
            .iter()
            .copied()
            .filter(|child| derived_parent_id(child, &visible) == Some(region_id))
            .collect::<Vec<_>>();
        let mut result = json!({
            "card": full_card_json(region, &visible),
            "sources": sources,
            "children": children.iter().take(20).map(|child| preview_json(child, &visible)).collect::<Vec<_>>(),
            "childCount": children.len(),
            "nextOffset": offset.checked_add(4).filter(|next| *next < targets.len())
        });
        if let Some(area) = region.theory.area.as_ref() {
            result["paperExcerpt"] = project.pdf_excerpt(&region.theory.path, area);
        }
        Ok(result)
    })();
    Ok(result)
}

pub(super) fn lookup_line_tool(
    arguments: &Map<String, Value>,
    store: &SnapshotStore,
) -> RpcResult<Result<Value, String>> {
    expect_keys(arguments, &["file", "line", "column", "offset"])?;
    let file = required_str(arguments, "file", 1, 1024)?;
    let line = optional_u64(arguments, "line", 1)?;
    if arguments.get("line").is_none() || line == 0 {
        return Err((-32602, "line must be a positive integer".into()));
    }
    let column = match arguments.get("column") {
        None => None,
        Some(value) => Some(
            value
                .as_u64()
                .filter(|column| *column >= 1)
                .ok_or_else(|| (-32602, "column must be a positive integer".into()))?,
        ),
    };
    let offset = optional_offset(arguments)?;
    let result = (|| {
        if project_path_parts(file).is_none() || !is_code_path(file) {
            return Err("No registered links for this source.".to_string());
        }
        let loaded = store.snapshot().map_err(snapshot_error)?;
        let (_, links, visible) = visible_parts(&loaded.file);
        let matches = links
            .iter()
            .copied()
            .filter(|link| link.code.path == file)
            .collect::<Vec<_>>();
        if matches.is_empty() {
            return Err("No registered links for this source.".to_string());
        }
        let project = ProjectView::new(store.root().to_path_buf());
        let source = project
            .read_code_source(file)
            .map_err(|error| error.to_string())?;
        if let Some(column) = column {
            let rows = source
                .replace("\r\n", "\n")
                .replace('\r', "\n")
                .split('\n')
                .map(str::to_string)
                .collect::<Vec<_>>();
            let row = usize::try_from(line - 1)
                .ok()
                .and_then(|index| rows.get(index));
            let valid = row.is_some_and(|row| column <= utf16_len(row) as u64 + 1);
            if !valid {
                return Err("Column is outside the source line.".to_string());
            }
        }
        let mut hits = Vec::new();
        let mut stale = 0usize;
        for link in matches.iter().skip(offset).take(40) {
            let range = project.resolve_link(link, false, Some(&source));
            let Some(range_object) = range.as_object() else {
                stale += 1;
                continue;
            };
            let Some(start) = range_object.get("start").and_then(Value::as_u64) else {
                stale += 1;
                continue;
            };
            let Some(end) = range_object.get("end").and_then(Value::as_u64) else {
                stale += 1;
                continue;
            };
            if line < start || line > end {
                continue;
            }
            let start_column = range_object.get("startColumn").and_then(Value::as_u64);
            let end_column = range_object.get("endColumn").and_then(Value::as_u64);
            if let (Some(column), Some(start_column), Some(end_column)) =
                (column, start_column, end_column)
            {
                if (line == start && column < start_column) || (line == end && column >= end_column)
                {
                    continue;
                }
            }
            let Some(region) = link
                .region_id
                .as_deref()
                .and_then(|region_id| visible.get(region_id).copied())
            else {
                continue;
            };
            let mut hit = Map::new();
            hit.insert("regionId".into(), json!(region.id));
            hit.insert("label".into(), json!(truncate_chars(&region.label, 160)));
            hit.insert("document".into(), json!(region.theory.path));
            if let Some(parent) = derived_parent_id(region, &visible) {
                hit.insert("parentId".into(), json!(parent));
            }
            if let Some(area) = &region.theory.area {
                hit.insert("page".into(), json!(area.page));
            }
            hit.insert("hasNote".into(), json!(!link.note.trim().is_empty()));
            for (key, value) in range_object {
                hit.insert(key.clone(), value.clone());
            }
            hits.push(Value::Object(hit));
        }
        if column.is_some() {
            hits.sort_by_key(|hit| {
                let object = hit.as_object().unwrap();
                let has_columns = object.contains_key("startColumn");
                let start = object.get("start").and_then(Value::as_u64).unwrap_or(0);
                let end = object.get("end").and_then(Value::as_u64).unwrap_or(0);
                let width = object
                    .get("startColumn")
                    .and_then(Value::as_u64)
                    .zip(object.get("endColumn").and_then(Value::as_u64))
                    .map_or(0, |(start, end)| end.saturating_sub(start));
                (!has_columns, end.saturating_sub(start), width)
            });
        }
        Ok(json!({
            "hits": hits,
            "stale": stale,
            "nextOffset": offset.checked_add(40).filter(|next| *next < matches.len())
        }))
    })();
    Ok(result)
}

pub(super) fn propose_links_tool(
    arguments: &Map<String, Value>,
    store: &SnapshotStore,
) -> RpcResult<Result<Value, String>> {
    expect_keys(arguments, &["regionId", "candidates"])?;
    let region_id = required_lookup_id(arguments, "regionId")?;
    let candidates = arguments
        .get("candidates")
        .and_then(Value::as_array)
        .filter(|candidates| (1..=12).contains(&candidates.len()))
        .ok_or_else(|| {
            (
                -32602,
                "candidates must contain between 1 and 12 entries".to_string(),
            )
        })?;
    let mut validated = Vec::with_capacity(candidates.len());
    for candidate in candidates {
        match validate_candidate(candidate) {
            Ok(candidate) => validated.push(candidate),
            Err(error) => return Ok(Err(error.to_string())),
        }
    }
    let result = (|| {
        let loaded = store.snapshot().map_err(snapshot_error)?;
        let (regions, _, _) = visible_parts(&loaded.file);
        let region = regions
            .into_iter()
            .find(|region| region.id == region_id)
            .ok_or_else(|| "Unknown or muted region.".to_string())?;
        Ok(json!({
            "format": "heron-candidates-v1",
            "regionId": region_id,
            "paper": region.theory.path,
            "quote": region.theory.start.text,
            "endQuote": region.theory.end.text,
            "startHash": region.theory.start.hash,
            "endHash": region.theory.end.hash,
            "ordinal": region.theory.start.ordinal,
            "candidates": validated
        }))
    })();
    Ok(result)
}
