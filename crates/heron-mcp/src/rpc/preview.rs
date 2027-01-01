use super::*;

pub(super) fn visible_parts(
    file: &LinksFile,
) -> (Vec<&Region>, Vec<&Link>, HashMap<&str, &Region>) {
    let visible = file
        .regions
        .iter()
        .filter(|region| !region.muted)
        .map(|region| (region.id.as_str(), region))
        .collect::<HashMap<_, _>>();
    let links = file
        .links
        .iter()
        .filter(|link| {
            !link.muted
                && link
                    .region_id
                    .as_deref()
                    .is_some_and(|region_id| visible.contains_key(region_id))
                && !link.code.path.starts_with(".heron-ref/")
        })
        .collect::<Vec<_>>();
    (
        file.regions.iter().filter(|region| !region.muted).collect(),
        links,
        visible,
    )
}

pub(super) fn visible_file(file: &LinksFile) -> LinksFile {
    let (regions, links, visible) = visible_parts(file);
    let regions: Vec<Region> = regions
        .into_iter()
        .map(|region| {
            let mut region = region.clone();
            if derived_parent_id(&region, &visible).is_none() {
                region.parent_id = None;
            }
            region
        })
        .collect();
    let frame_links = file
        .frame_links
        .iter()
        .filter(|frame_link| {
            regions
                .iter()
                .any(|region| region.id == frame_link.from_region_id)
                && regions
                    .iter()
                    .any(|region| region.id == frame_link.to_region_id)
        })
        .cloned()
        .collect();
    LinksFile {
        schema: file.schema,
        regions,
        code_blocks: Vec::new(),
        links: links.into_iter().cloned().collect(),
        evidence: Vec::new(),
        frame_ports: Vec::new(),
        port_bindings: Vec::new(),
        frame_links,
    }
}

pub(super) fn derived_parent_id<'a>(
    region: &Region,
    visible: &HashMap<&str, &'a Region>,
) -> Option<&'a str> {
    let parent = region
        .parent_id
        .as_deref()
        .and_then(|id| visible.get(id).copied())?;
    (parent.id != region.id && parent.theory.path == region.theory.path)
        .then_some(parent.id.as_str())
}

pub(super) fn preview_json(region: &Region, visible: &HashMap<&str, &Region>) -> Value {
    let mut card = preview_json_without_id(region, visible);
    card.insert("id".into(), json!(region.id));
    Value::Object(card)
}

pub(super) fn preview_json_without_id(
    region: &Region,
    visible: &HashMap<&str, &Region>,
) -> Map<String, Value> {
    let mut card = Map::new();
    card.insert("label".into(), json!(truncate_chars(&region.label, 200)));
    card.insert("document".into(), json!(region.theory.path));
    card.insert("review".into(), json!(region.review));
    if let Some(parent) = derived_parent_id(region, visible) {
        card.insert("parentId".into(), json!(parent));
    }
    if let Some(area) = &region.theory.area {
        card.insert("page".into(), json!(area.page));
    }
    card
}

pub(super) fn full_card_json(region: &Region, visible: &HashMap<&str, &Region>) -> Value {
    let mut card = Map::new();
    card.insert("id".into(), json!(region.id));
    card.insert("label".into(), json!(region.label));
    card.insert("summary".into(), json!(region.summary));
    card.insert("review".into(), json!(region.review));
    if let Some(parent) = derived_parent_id(region, visible) {
        card.insert("parentId".into(), json!(parent));
    }
    if let Some(area) = &region.theory.area {
        card.insert(
            "area".into(),
            serde_json::to_value(area).unwrap_or(Value::Null),
        );
        card.insert("page".into(), json!(area.page));
    }
    card.insert("document".into(), json!(region.theory.path));
    card.insert("startQuote".into(), json!(region.theory.start.text));
    card.insert("endQuote".into(), json!(region.theory.end.text));
    card.insert("startHash".into(), json!(region.theory.start.hash));
    card.insert("endHash".into(), json!(region.theory.end.hash));
    card.insert("ordinal".into(), json!(region.theory.start.ordinal));
    Value::Object(card)
}

pub(super) fn is_excluded(link: &Link, excluded: &[String]) -> bool {
    excluded.iter().any(|root| {
        link.code
            .path
            .strip_prefix(root)
            .is_some_and(|rest| rest.starts_with('/'))
    })
}

pub(super) fn truncate_chars(text: &str, limit: usize) -> String {
    text.chars().take(limit).collect()
}

pub(super) fn tool_result(structured: Value) -> RpcResult<Value> {
    let text = serde_json::to_string(&structured)
        .map_err(|_| (-32603, "Cannot encode tool result".into()))?;
    if text.len() > MAX_RESULT_BYTES {
        return Ok(tool_error("Result too large. Narrow the query."));
    }
    Ok(json!({
        "structuredContent": structured,
        "content": [{ "type": "text", "text": text }]
    }))
}

pub(super) fn tool_error(message: &str) -> Value {
    json!({
        "isError": true,
        "content": [{ "type": "text", "text": message }]
    })
}

pub(super) fn error(id: Value, code: i32, message: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": { "code": code, "message": message }
    })
}

pub fn write_response(writer: &mut impl Write, response: &Value) -> io::Result<()> {
    serde_json::to_writer(&mut *writer, response)?;
    writer.write_all(b"\n")?;
    writer.flush()
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::{read_input_line, InputLine, MAX_REQUEST_BYTES};

    #[test]
    fn bounded_reader_preserves_the_next_request_after_an_oversized_line() {
        let mut input = vec![b'x'; MAX_REQUEST_BYTES + 20];
        input.extend_from_slice(b"\n{\"jsonrpc\":\"2.0\"}\n");
        let mut reader = Cursor::new(input);
        assert!(matches!(
            read_input_line(&mut reader).unwrap(),
            InputLine::TooLarge
        ));
        match read_input_line(&mut reader).unwrap() {
            InputLine::Line(line) => assert_eq!(line, b"{\"jsonrpc\":\"2.0\"}"),
            _ => panic!("expected the following request"),
        }
    }

    #[test]
    fn bounded_reader_accepts_the_exact_limit_and_crlf() {
        let mut input = vec![b'x'; MAX_REQUEST_BYTES];
        input.extend_from_slice(b"\r\n");
        let mut reader = Cursor::new(input);
        match read_input_line(&mut reader).unwrap() {
            InputLine::Line(line) => assert_eq!(line.len(), MAX_REQUEST_BYTES),
            _ => panic!("expected an exact-limit request"),
        }
    }
}
