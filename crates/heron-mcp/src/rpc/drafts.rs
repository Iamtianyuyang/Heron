use super::args::*;
use super::patch::*;
use super::preview::*;
use super::*;

pub(super) struct DraftChange {
    link_id: String,
    before: String,
    after: String,
}

pub(super) struct DraftGroup {
    title: String,
    links: Vec<String>,
    requires: Vec<String>,
}

pub(super) fn prepare_draft_tool(
    arguments: &Map<String, Value>,
    server: &Server,
) -> RpcResult<Result<Value, String>> {
    expect_keys(
        arguments,
        &["challenge", "purpose", "evidence", "changes", "groups"],
    )?;
    let challenge = match arguments.get("challenge") {
        None => None,
        Some(_) => Some(required_uuid(arguments, "challenge")?),
    };
    let store = server.store();
    let purpose = required_trimmed(arguments, "purpose", 512)?;
    let evidence = required_trimmed(arguments, "evidence", 2048)?;
    let changes_value = arguments
        .get("changes")
        .and_then(Value::as_array)
        .filter(|changes| (1..=12).contains(&changes.len()))
        .ok_or_else(|| {
            (
                -32602,
                "changes must contain between 1 and 12 entries".to_string(),
            )
        })?;
    let mut changes = Vec::with_capacity(changes_value.len());
    for change in changes_value {
        let object = change
            .as_object()
            .ok_or_else(|| (-32602, "Each change must be an object".to_string()))?;
        expect_keys(object, &["linkId", "before", "after"])?;
        let link_id = required_str(object, "linkId", 1, 256)?.to_string();
        let before = required_str(object, "before", 1, 6000)?.to_string();
        let after = match object.get("after").and_then(Value::as_str) {
            Some(after) if after.len() <= 12000 => after.to_string(),
            _ => return Err((-32602, "after is invalid or too long".into())),
        };
        changes.push(DraftChange {
            link_id,
            before,
            after,
        });
    }
    let groups = match arguments.get("groups") {
        None => None,
        Some(value) => {
            let list = value
                .as_array()
                .filter(|list| (1..=12).contains(&list.len()))
                .ok_or_else(|| (-32602, "groups must contain 1 to 12 entries".into()))?;
            let mut groups = Vec::with_capacity(list.len());
            for group in list {
                let object = group
                    .as_object()
                    .ok_or_else(|| (-32602, "Each group must be an object".into()))?;
                expect_keys(object, &["title", "links", "requires"])?;
                let title = required_trimmed(object, "title", 256)?.to_string();
                let links = string_array(object, "links", true)?;
                let requires = string_array(object, "requires", false)?;
                groups.push(DraftGroup {
                    title,
                    links,
                    requires,
                });
            }
            Some(groups)
        }
    };
    let result = (|| {
        let loaded = store.snapshot().map_err(snapshot_error)?;
        let (_, links, visible) = visible_parts(&loaded.file);
        let mut used = HashSet::new();
        let mut ranges: Vec<DraftRange> = Vec::new();
        let mut entries = Vec::new();
        let project = ProjectView::new(store.root().to_path_buf());
        for edit in &changes {
            if !used.insert(edit.link_id.clone()) {
                return Err("Select distinct confirmed links.".to_string());
            }
            let link = links
                .iter()
                .copied()
                .find(|link| link.id == edit.link_id && link.review == Review::Confirmed)
                .ok_or_else(|| "Select distinct confirmed links.".to_string())?;
            let region = link
                .region_id
                .as_deref()
                .and_then(|id| visible.get(id).copied())
                .filter(|region| region.review == Review::Confirmed)
                .ok_or_else(|| "Select distinct confirmed links.".to_string())?;
            if !is_review_source(&link.code.path) {
                return Err("This source is not editable in the desktop.".to_string());
            }
            let source = project.resolve_link(link, true, None);
            let source_object = source
                .as_object()
                .ok_or_else(|| "Cannot resolve this source.".to_string())?;
            if source_object.get("excerpt").and_then(Value::as_str) != Some(edit.before.as_str())
                || source_object.get("truncated").and_then(Value::as_bool) == Some(true)
                || edit.after == edit.before
            {
                return Err(
                    "Reread the complete, unchanged excerpt and propose an actual change."
                        .to_string(),
                );
            }
            if source_object.contains_key("startColumn")
                && !keeps_outside_selection(&edit.before, &edit.after, &source)
            {
                return Err(
                    "Edit only the selected range. Keep text before and after the selection unchanged."
                        .to_string(),
                );
            }
            let start = source_object
                .get("start")
                .and_then(Value::as_u64)
                .ok_or_else(|| "Cannot resolve this source range.".to_string())?;
            let end = source_object
                .get("end")
                .and_then(Value::as_u64)
                .ok_or_else(|| "Cannot resolve this source range.".to_string())?;
            let columns = source_object
                .get("startColumn")
                .and_then(Value::as_u64)
                .zip(source_object.get("endColumn").and_then(Value::as_u64));
            let candidate = (link.code.path.to_ascii_lowercase(), start, end, columns);
            if ranges
                .iter()
                .any(|existing| draft_ranges_overlap(existing, &candidate))
            {
                return Err(
                    "Draft selections overlap. Choose distinct parameters or one enclosing block."
                        .to_string(),
                );
            }
            ranges.push(candidate);
            entries.push(json!({
                "linkId": edit.link_id,
                "before": edit.before,
                "after": edit.after,
                "file": link.code.path,
                "card": region.id,
                "paper": region.theory.path,
                "quote": region.theory.start.text
            }));
        }
        if let Some(groups) = &groups {
            validate_draft_groups(groups, &used)?;
        }
        let mut packet = Map::new();
        packet.insert("format".into(), json!("heron-draft-v1"));
        packet.insert("purpose".into(), json!(purpose));
        packet.insert("evidence".into(), json!(evidence));
        packet.insert("changes".into(), Value::Array(entries));
        if let Some(groups) = groups {
            packet.insert(
                "groups".into(),
                Value::Array(
                    groups
                        .into_iter()
                        .map(|group| {
                            json!({
                                "title": group.title,
                                "links": group.links,
                                "requires": group.requires
                            })
                        })
                        .collect(),
                ),
            );
        }
        let packet = Value::Object(packet);
        match challenge {
            Some(challenge) => server.identity().seal(packet, &challenge),
            None => Ok(packet),
        }
    })();
    Ok(result)
}

pub(super) fn validate_draft_groups(
    groups: &[DraftGroup],
    changed: &HashSet<String>,
) -> Result<(), String> {
    let mut owner: HashMap<&str, usize> = HashMap::new();
    for (index, group) in groups.iter().enumerate() {
        if group.title.trim().is_empty() {
            return Err("Each group needs a title.".to_string());
        }
        for link_id in &group.links {
            if !changed.contains(link_id) || owner.insert(link_id.as_str(), index).is_some() {
                return Err(
                    "Each changed link must appear exactly once. Refer only to changed link IDs in other groups."
                        .to_string(),
                );
            }
        }
    }
    if owner.len() != changed.len() {
        return Err(
            "Each changed link must appear exactly once. Refer only to changed link IDs in other groups."
                .to_string(),
        );
    }
    let mut edges: Vec<Vec<usize>> = vec![Vec::new(); groups.len()];
    for (index, group) in groups.iter().enumerate() {
        for required in &group.requires {
            let Some(other) = owner.get(required.as_str()).copied() else {
                return Err(
                    "Each changed link must appear exactly once. Refer only to changed link IDs in other groups."
                        .to_string(),
                );
            };
            if other == index {
                return Err("A group cannot require itself.".to_string());
            }
            edges[index].push(other);
        }
    }
    let mut state = vec![0u8; groups.len()];
    fn visit(index: usize, edges: &[Vec<usize>], state: &mut [u8]) -> bool {
        state[index] = 1;
        for next in &edges[index] {
            if state[*next] == 1 || (state[*next] == 0 && visit(*next, edges, state)) {
                return true;
            }
        }
        state[index] = 2;
        false
    }
    for index in 0..groups.len() {
        if state[index] == 0 && visit(index, &edges, &mut state) {
            return Err("Group dependencies contain a cycle.".to_string());
        }
    }
    Ok(())
}

pub(super) fn draft_ranges_overlap(left: &DraftRange, right: &DraftRange) -> bool {
    if left.0 != right.0 || left.1 > right.2 || right.1 > left.2 {
        return false;
    }
    if left.1 != left.2 || right.1 != right.2 {
        return true;
    }
    match (left.3, right.3) {
        (Some((left_start, left_end)), Some((right_start, right_end))) => {
            left_start < right_end && right_start < left_end
        }
        _ => true,
    }
}
