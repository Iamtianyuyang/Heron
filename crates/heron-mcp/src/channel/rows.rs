use super::*;

pub(super) fn public_rows(value: Option<&Value>) -> Option<Vec<Value>> {
    let rows = value?.as_array()?;
    if rows.len() > 8 {
        return None;
    }
    let mut output = Vec::with_capacity(rows.len());
    for row in rows {
        let object = row.as_object()?;
        let title = object.get("title")?.as_str()?;
        let text = object.get("text")?.as_str()?;
        if utf16_len(title) > 1024 || utf16_len(text) > 8192 {
            return None;
        }
        output.push(json!({ "title": title, "text": text }));
    }
    let size = serde_json::to_vec(&output).ok()?.len();
    (size <= 65_536).then_some(output)
}

/// Paths a successful selection share touched, in the shape `Server::record_tool`
/// already collects. Only `shared` results carry this, so a declined, expired or
/// consumed ticket never writes a path into the desktop audit list.
pub(crate) fn selection_audit_items(selection: &Value) -> Vec<Value> {
    let path_of = |value: &Value| {
        value
            .get("path")
            .and_then(Value::as_str)
            .map(str::to_string)
    };
    let theory = selection.get("theoryRanges").and_then(Value::as_array);
    let code = selection.get("codeRanges").and_then(Value::as_array);
    let mut rows: Vec<(Option<String>, Option<String>)> = Vec::new();
    let mut paired_theory = HashSet::new();
    let mut paired_code = HashSet::new();
    for pairing in selection
        .get("pairings")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
    {
        let theory_index = pairing
            .get("theoryIndex")
            .and_then(Value::as_u64)
            .map(|index| index as usize);
        let code_index = pairing
            .get("codeIndex")
            .and_then(Value::as_u64)
            .map(|index| index as usize);
        let document = theory_index
            .and_then(|index| theory.and_then(|rows| rows.get(index)))
            .and_then(path_of);
        let path = code_index
            .and_then(|index| code.and_then(|rows| rows.get(index)))
            .and_then(path_of);
        paired_theory.extend(theory_index);
        paired_code.extend(code_index);
        rows.push((path, document));
    }
    for (index, item) in theory
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .enumerate()
    {
        if !paired_theory.contains(&index) {
            rows.push((None, path_of(item)));
        }
    }
    for (index, item) in code
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .enumerate()
    {
        if !paired_code.contains(&index) {
            rows.push((path_of(item), None));
        }
    }
    if let Some(links) = selection.get("links").and_then(Value::as_array) {
        for link in links {
            let path = path_of(&link["code"]);
            if path.is_some() && !rows.iter().any(|(code, _)| *code == path) {
                rows.push((path, path_of(&link["theory"])));
            }
        }
    }
    rows.into_iter()
        .filter(|(path, document)| path.is_some() || document.is_some())
        .map(|(path, document)| {
            let mut object = serde_json::Map::new();
            if let Some(path) = path {
                object.insert("path".into(), json!(path));
            }
            if let Some(document) = document {
                object.insert("document".into(), json!(document));
            }
            Value::Object(object)
        })
        .collect()
}

pub(crate) fn safely_relative_path(path: &str) -> bool {
    !path.is_empty()
        && path.len() <= 1024
        && !path.starts_with('/')
        && !path.starts_with('\\')
        && !path.contains(['\\', ':', '\0'])
        && !path.chars().any(|character| character <= '\u{1f}')
        && path
            .split('/')
            .all(|part| !part.is_empty() && !part.starts_with('.'))
}

pub(crate) fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}
