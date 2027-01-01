//! `workspace.rs` 的这一组辅助函数：从原文件原样切出，只是挪到了子模块。

use super::*;
use rusqlite::{named_params, params};
pub(crate) fn finish_change(
    connection: &Connection,
    project_key: &str,
    label: &str,
    rows: Vec<ChangeRow>,
) -> Result<ProjectState, WorkspaceError> {
    delete_unapplied_changes(connection, project_key)?;
    connection.execute(
        "INSERT INTO workspace_changes (project_key, applied, label, created_at)
         VALUES (?1, 1, ?2, ?3)",
        params![project_key, label, now_ms()],
    )?;
    let change_id = connection.last_insert_rowid();
    for (index, row) in rows.iter().enumerate() {
        connection.execute(
            "INSERT INTO workspace_change_rows
                (change_id, seq, entity_kind, entity_id, before_json, after_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                change_id,
                index as i64,
                row.kind.as_str(),
                row.id,
                row.before,
                row.after
            ],
        )?;
    }
    bump_revision(connection, project_key)
}

pub(crate) fn bump_revision(
    connection: &Connection,
    project_key: &str,
) -> Result<ProjectState, WorkspaceError> {
    connection.execute(
        "UPDATE workspace_projects
         SET registry_schema = CASE
                 WHEN registry_schema = ?6 THEN ?6
                 WHEN EXISTS (SELECT 1 FROM workspace_frame_links WHERE project_key = ?1) THEN ?6
                 WHEN registry_schema = ?5 THEN ?5
                 WHEN frame_ports <> '[]' OR port_bindings <> '[]' THEN ?5
                 WHEN registry_schema = ?3 THEN ?3
                 WHEN EXISTS (SELECT 1 FROM workspace_code_blocks WHERE project_key = ?1)
                   OR EXISTS (SELECT 1 FROM workspace_regions
                              WHERE project_key = ?1 AND area_page IS NOT NULL)
                 THEN ?3
                 ELSE ?4
             END,
             registry_revision = registry_revision + 1,
             updated_at = ?2
         WHERE project_key = ?1",
        params![
            project_key,
            now_ms(),
            DRAWING_SCHEMA as i64,
            LINKS_SCHEMA as i64,
            CUSTOM_PORTS_SCHEMA as i64,
            FRAME_LINKS_SCHEMA as i64
        ],
    )?;
    require_project(connection, project_key)
}

pub(crate) fn delete_unapplied_changes(
    connection: &Connection,
    project_key: &str,
) -> Result<(), WorkspaceError> {
    connection.execute(
        "DELETE FROM workspace_change_rows
         WHERE change_id IN (
             SELECT change_id FROM workspace_changes
             WHERE project_key = ?1 AND applied = 0
         )",
        params![project_key],
    )?;
    connection.execute(
        "DELETE FROM workspace_changes WHERE project_key = ?1 AND applied = 0",
        params![project_key],
    )?;
    Ok(())
}

pub(crate) fn clear_changes(
    connection: &Connection,
    project_key: &str,
) -> Result<(), WorkspaceError> {
    connection.execute(
        "DELETE FROM workspace_change_rows
         WHERE change_id IN (SELECT change_id FROM workspace_changes WHERE project_key = ?1)",
        params![project_key],
    )?;
    connection.execute(
        "DELETE FROM workspace_changes WHERE project_key = ?1",
        params![project_key],
    )?;
    Ok(())
}

pub(crate) fn delete_entity(
    connection: &Connection,
    project_key: &str,
    kind: EntityKind,
    id: &str,
) -> Result<(), WorkspaceError> {
    let table = match kind {
        EntityKind::Region => "workspace_regions",
        EntityKind::CodeBlock => "workspace_code_blocks",
        EntityKind::Link => "workspace_links",
        EntityKind::Evidence => "workspace_evidence",
        EntityKind::Sticky => "workspace_stickies",
        EntityKind::PdfAnnotation => "workspace_pdf_annotations",
        EntityKind::FrameLink => "workspace_frame_links",
        EntityKind::MarginPosition => {
            let (document_path, note_key) = decode_margin_position_entity_id(id)?;
            return delete_margin_position_row(connection, project_key, &document_path, &note_key);
        }
        EntityKind::CustomPorts => {
            connection.execute(
                "UPDATE workspace_projects
                 SET frame_ports = '[]', port_bindings = '[]'
                 WHERE project_key = ?1",
                params![project_key],
            )?;
            return Ok(());
        }
    };
    connection.execute(
        &format!("DELETE FROM {table} WHERE project_key = ?1 AND id = ?2"),
        params![project_key, id],
    )?;
    Ok(())
}

pub(crate) fn row_exists(
    connection: &Connection,
    table: &str,
    project_key: &str,
    id: &str,
) -> Result<bool, WorkspaceError> {
    let exists: i64 = connection.query_row(
        &format!("SELECT EXISTS(SELECT 1 FROM {table} WHERE project_key = ?1 AND id = ?2)"),
        params![project_key, id],
        |row| row.get(0),
    )?;
    Ok(exists != 0)
}

pub(crate) fn validate_region_parent(
    connection: &Connection,
    project_key: &str,
    region: &Region,
) -> Result<(), WorkspaceError> {
    let Some(parent_id) = &region.parent_id else {
        return Ok(());
    };
    if parent_id == &region.id {
        return Err(WorkspaceError::Validation(format!(
            "region `{}` cannot be its own parent",
            region.id
        )));
    }
    if !row_exists(connection, "workspace_regions", project_key, parent_id)? {
        return Err(WorkspaceError::Validation(format!(
            "region `{}` references missing parent `{parent_id}`",
            region.id
        )));
    }
    let cycle: i64 = connection.query_row(
        "WITH RECURSIVE chain(id) AS (
             SELECT ?2
             UNION
             SELECT region.parent_id FROM workspace_regions region
             JOIN chain ON region.id = chain.id
             WHERE region.project_key = ?1 AND region.parent_id IS NOT NULL
         )
         SELECT EXISTS(SELECT 1 FROM chain WHERE id = ?3)",
        params![project_key, parent_id, region.id],
        |row| row.get(0),
    )?;
    if cycle != 0 {
        return Err(WorkspaceError::Validation(format!(
            "region `{}` has a parent cycle",
            region.id
        )));
    }
    Ok(())
}

pub(crate) fn write_all_records(
    connection: &Connection,
    project_key: &str,
    file: &LinksFile,
) -> Result<(), WorkspaceError> {
    for table in [
        "workspace_regions",
        "workspace_code_blocks",
        "workspace_links",
        "workspace_evidence",
        "workspace_frame_links",
    ] {
        connection.execute(
            &format!("DELETE FROM {table} WHERE project_key = ?1"),
            params![project_key],
        )?;
    }
    for region in &file.regions {
        upsert_region_row(connection, project_key, region)?;
    }
    for block in &file.code_blocks {
        upsert_code_block_row(connection, project_key, block)?;
    }
    for link in &file.links {
        upsert_link_row(connection, project_key, link)?;
    }
    for evidence in &file.evidence {
        upsert_evidence_row(connection, project_key, evidence)?;
    }
    for frame_link in &file.frame_links {
        upsert_frame_link_row(connection, project_key, frame_link)?;
    }
    let custom_ports = CustomPortsState {
        frame_ports: file.frame_ports.clone(),
        port_bindings: file.port_bindings.clone(),
    };
    ports::write_custom_ports(connection, project_key, &custom_ports)?;
    Ok(())
}

pub(crate) fn region_kind_text(kind: RegionKind) -> &'static str {
    match kind {
        RegionKind::Assumption => "assumption",
        RegionKind::Definition => "definition",
        RegionKind::Derivation => "derivation",
        RegionKind::Objective => "objective",
        RegionKind::Algorithm => "algorithm",
        RegionKind::Experiment => "experiment",
        RegionKind::Caveat => "caveat",
        RegionKind::Other => "other",
    }
}

pub(crate) fn region_kind_from(value: &str) -> rusqlite::Result<RegionKind> {
    match value {
        "assumption" => Ok(RegionKind::Assumption),
        "definition" => Ok(RegionKind::Definition),
        "derivation" => Ok(RegionKind::Derivation),
        "objective" => Ok(RegionKind::Objective),
        "algorithm" => Ok(RegionKind::Algorithm),
        "experiment" => Ok(RegionKind::Experiment),
        "caveat" => Ok(RegionKind::Caveat),
        "other" => Ok(RegionKind::Other),
        other => Err(invalid_enum("region kind", other)),
    }
}

pub(crate) fn role_text(role: Role) -> &'static str {
    match role {
        Role::Implements => "implements",
        Role::Assumes => "assumes",
        Role::Validates => "validates",
        Role::Caveat => "caveat",
        Role::Reference => "reference",
    }
}

pub(crate) fn role_from(value: &str) -> rusqlite::Result<Role> {
    match value {
        "implements" => Ok(Role::Implements),
        "assumes" => Ok(Role::Assumes),
        "validates" => Ok(Role::Validates),
        "caveat" => Ok(Role::Caveat),
        "reference" => Ok(Role::Reference),
        other => Err(invalid_enum("link role", other)),
    }
}

pub(crate) fn source_text(source: Source) -> &'static str {
    match source {
        Source::User => "user",
        Source::Agent => "agent",
        Source::Import => "import",
    }
}

pub(crate) fn source_from(value: &str) -> rusqlite::Result<Source> {
    match value {
        "user" => Ok(Source::User),
        "agent" => Ok(Source::Agent),
        "import" => Ok(Source::Import),
        other => Err(invalid_enum("source", other)),
    }
}

pub(crate) fn review_text(review: Review) -> &'static str {
    match review {
        Review::Draft => "draft",
        Review::Confirmed => "confirmed",
    }
}

pub(crate) fn review_from(value: &str) -> rusqlite::Result<Review> {
    match value {
        "draft" => Ok(Review::Draft),
        "confirmed" => Ok(Review::Confirmed),
        other => Err(invalid_enum("review", other)),
    }
}

pub(crate) fn invalid_enum(field: &str, value: &str) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(
        0,
        rusqlite::types::Type::Text,
        Box::new(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("invalid {field} `{value}`"),
        )),
    )
}

pub(crate) fn json_column<T: serde::de::DeserializeOwned>(text: &str) -> rusqlite::Result<T> {
    serde_json::from_str(text).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(error))
    })
}

pub(crate) fn region_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Region> {
    let heading_json: String = row.get("theory_heading")?;
    let area = match (
        row.get::<_, Option<i64>>("area_page")?,
        row.get::<_, Option<i64>>("area_left")?,
        row.get::<_, Option<i64>>("area_top")?,
        row.get::<_, Option<i64>>("area_right")?,
        row.get::<_, Option<i64>>("area_bottom")?,
        row.get::<_, Option<String>>("area_digest")?,
    ) {
        (Some(page), Some(left), Some(top), Some(right), Some(bottom), Some(digest)) => {
            Some(PageArea {
                page: page as u32,
                left: left as u32,
                top: top as u32,
                right: right as u32,
                bottom: bottom as u32,
                digest,
            })
        }
        (None, None, None, None, None, None) => None,
        _ => {
            return Err(invalid_enum(
                "region area",
                "partially populated PDF area columns",
            ))
        }
    };
    Ok(Region {
        id: row.get("id")?,
        parent_id: row.get("parent_id")?,
        theory: TheoryRange {
            path: row.get("theory_path")?,
            heading: json_column(&heading_json)?,
            start: QuoteAnchor {
                text: row.get("start_text")?,
                prefix: row.get("start_prefix")?,
                suffix: row.get("start_suffix")?,
                ordinal: row.get::<_, i64>("start_ordinal")? as u32,
                hash: row.get("start_hash")?,
            },
            end: QuoteAnchor {
                text: row.get("end_text")?,
                prefix: row.get("end_prefix")?,
                suffix: row.get("end_suffix")?,
                ordinal: row.get::<_, i64>("end_ordinal")? as u32,
                hash: row.get("end_hash")?,
            },
            area,
        },
        kind: region_kind_from(&row.get::<_, String>("kind")?)?,
        label: row.get("label")?,
        summary: row.get("summary")?,
        source: source_from(&row.get::<_, String>("source")?)?,
        review: review_from(&row.get::<_, String>("review")?)?,
        muted: row.get::<_, i64>("muted")? != 0,
        color: row.get::<_, Option<i64>>("color")?.map(|value| value as u8),
        created_at: row.get("created_at")?,
        updated_at: row.get("updated_at")?,
    })
}

pub(crate) fn upsert_region_row(
    connection: &Connection,
    project_key: &str,
    region: &Region,
) -> Result<(), WorkspaceError> {
    let heading = serde_json::to_string(&region.theory.heading)
        .map_err(|error| WorkspaceError::Database(error.to_string()))?;
    let area = region.theory.area.as_ref();
    connection.execute(
        "INSERT INTO workspace_regions (
            project_key, id, parent_id, theory_path, theory_heading,
            start_text, start_prefix, start_suffix, start_ordinal, start_hash,
            end_text, end_prefix, end_suffix, end_ordinal, end_hash,
            area_page, area_left, area_top, area_right, area_bottom, area_digest,
            kind, label, summary, source, review, muted, color, created_at, updated_at
         ) VALUES (
            :project_key, :id, :parent_id, :theory_path, :theory_heading,
            :start_text, :start_prefix, :start_suffix, :start_ordinal, :start_hash,
            :end_text, :end_prefix, :end_suffix, :end_ordinal, :end_hash,
            :area_page, :area_left, :area_top, :area_right, :area_bottom, :area_digest,
            :kind, :label, :summary, :source, :review, :muted, :color, :created_at, :updated_at
         )
         ON CONFLICT(project_key, id) DO UPDATE SET
            parent_id = excluded.parent_id,
            theory_path = excluded.theory_path,
            theory_heading = excluded.theory_heading,
            start_text = excluded.start_text,
            start_prefix = excluded.start_prefix,
            start_suffix = excluded.start_suffix,
            start_ordinal = excluded.start_ordinal,
            start_hash = excluded.start_hash,
            end_text = excluded.end_text,
            end_prefix = excluded.end_prefix,
            end_suffix = excluded.end_suffix,
            end_ordinal = excluded.end_ordinal,
            end_hash = excluded.end_hash,
            area_page = excluded.area_page,
            area_left = excluded.area_left,
            area_top = excluded.area_top,
            area_right = excluded.area_right,
            area_bottom = excluded.area_bottom,
            area_digest = excluded.area_digest,
            kind = excluded.kind,
            label = excluded.label,
            summary = excluded.summary,
            source = excluded.source,
            review = excluded.review,
            muted = excluded.muted,
            color = excluded.color,
            created_at = excluded.created_at,
            updated_at = excluded.updated_at",
        named_params! {
            ":project_key": project_key,
            ":id": &region.id,
            ":parent_id": &region.parent_id,
            ":theory_path": &region.theory.path,
            ":theory_heading": &heading,
            ":start_text": &region.theory.start.text,
            ":start_prefix": &region.theory.start.prefix,
            ":start_suffix": &region.theory.start.suffix,
            ":start_ordinal": region.theory.start.ordinal as i64,
            ":start_hash": &region.theory.start.hash,
            ":end_text": &region.theory.end.text,
            ":end_prefix": &region.theory.end.prefix,
            ":end_suffix": &region.theory.end.suffix,
            ":end_ordinal": region.theory.end.ordinal as i64,
            ":end_hash": &region.theory.end.hash,
            ":area_page": area.map(|value| value.page as i64),
            ":area_left": area.map(|value| value.left as i64),
            ":area_top": area.map(|value| value.top as i64),
            ":area_right": area.map(|value| value.right as i64),
            ":area_bottom": area.map(|value| value.bottom as i64),
            ":area_digest": area.map(|value| value.digest.as_str()),
            ":kind": region_kind_text(region.kind),
            ":label": &region.label,
            ":summary": &region.summary,
            ":source": source_text(region.source),
            ":review": review_text(region.review),
            ":muted": if region.muted { 1i64 } else { 0i64 },
            ":color": region.color.map(i64::from),
            ":created_at": &region.created_at,
            ":updated_at": &region.updated_at,
        },
    )?;
    Ok(())
}

pub(crate) fn code_block_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<CodeBlock> {
    Ok(CodeBlock {
        id: row.get("id")?,
        color: row.get::<_, i64>("color")? as u8,
        code: CodeAnchor {
            path: row.get("code_path")?,
            symbol: row.get("symbol")?,
            language: row.get("language")?,
            start: row.get::<_, i64>("start_line")? as u32,
            end: row.get::<_, i64>("end_line")? as u32,
            start_column: row.get::<_, Option<i64>>("start_column")?.map(|v| v as u32),
            end_column: row.get::<_, Option<i64>>("end_column")?.map(|v| v as u32),
            snippet: row.get("snippet")?,
            hash: row.get("hash")?,
        },
    })
}

pub(crate) fn upsert_code_block_row(
    connection: &Connection,
    project_key: &str,
    block: &CodeBlock,
) -> Result<(), WorkspaceError> {
    connection.execute(
        "INSERT INTO workspace_code_blocks (
            project_key, id, color, code_path, symbol, language,
            start_line, end_line, start_column, end_column, snippet, hash
         ) VALUES (
            :project_key, :id, :color, :code_path, :symbol, :language,
            :start_line, :end_line, :start_column, :end_column, :snippet, :hash
         )
         ON CONFLICT(project_key, id) DO UPDATE SET
            color = excluded.color,
            code_path = excluded.code_path,
            symbol = excluded.symbol,
            language = excluded.language,
            start_line = excluded.start_line,
            end_line = excluded.end_line,
            start_column = excluded.start_column,
            end_column = excluded.end_column,
            snippet = excluded.snippet,
            hash = excluded.hash",
        named_params! {
            ":project_key": project_key,
            ":id": &block.id,
            ":color": block.color as i64,
            ":code_path": &block.code.path,
            ":symbol": &block.code.symbol,
            ":language": &block.code.language,
            ":start_line": block.code.start as i64,
            ":end_line": block.code.end as i64,
            ":start_column": block.code.start_column.map(i64::from),
            ":end_column": block.code.end_column.map(i64::from),
            ":snippet": &block.code.snippet,
            ":hash": &block.code.hash,
        },
    )?;
    Ok(())
}

pub(crate) fn link_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Link> {
    let heading_json: String = row.get("theory_heading")?;
    Ok(Link {
        id: row.get("id")?,
        region_id: row.get("region_id")?,
        role: role_from(&row.get::<_, String>("role")?)?,
        theory: TheoryAnchor {
            path: row.get("theory_path")?,
            heading: json_column(&heading_json)?,
            quote: QuoteAnchor {
                text: row.get("theory_text")?,
                prefix: row.get("theory_prefix")?,
                suffix: row.get("theory_suffix")?,
                ordinal: row.get::<_, i64>("theory_ordinal")? as u32,
                hash: row.get("theory_hash")?,
            },
        },
        code: CodeAnchor {
            path: row.get("code_path")?,
            symbol: row.get("code_symbol")?,
            language: row.get("code_language")?,
            start: row.get::<_, i64>("code_start")? as u32,
            end: row.get::<_, i64>("code_end")? as u32,
            start_column: row
                .get::<_, Option<i64>>("code_start_column")?
                .map(|v| v as u32),
            end_column: row
                .get::<_, Option<i64>>("code_end_column")?
                .map(|v| v as u32),
            snippet: row.get("code_snippet")?,
            hash: row.get("code_hash")?,
        },
        note: row.get("note")?,
        source: source_from(&row.get::<_, String>("source")?)?,
        review: review_from(&row.get::<_, String>("review")?)?,
        muted: row.get::<_, i64>("muted")? != 0,
        created_at: row.get("created_at")?,
        updated_at: row.get("updated_at")?,
    })
}

pub(crate) fn upsert_link_row(
    connection: &Connection,
    project_key: &str,
    link: &Link,
) -> Result<(), WorkspaceError> {
    let heading = serde_json::to_string(&link.theory.heading)
        .map_err(|error| WorkspaceError::Database(error.to_string()))?;
    let association = association_identity(link);
    connection.execute(
        "INSERT INTO workspace_links (
            project_key, id, region_id, role, association_key,
            theory_path, theory_heading, theory_text, theory_prefix, theory_suffix,
            theory_ordinal, theory_hash,
            code_path, code_symbol, code_language, code_start, code_end,
            code_start_column, code_end_column, code_snippet, code_hash,
            note, source, review, muted, created_at, updated_at
         ) VALUES (
            :project_key, :id, :region_id, :role, :association_key,
            :theory_path, :theory_heading, :theory_text, :theory_prefix, :theory_suffix,
            :theory_ordinal, :theory_hash,
            :code_path, :code_symbol, :code_language, :code_start, :code_end,
            :code_start_column, :code_end_column, :code_snippet, :code_hash,
            :note, :source, :review, :muted, :created_at, :updated_at
         )
         ON CONFLICT(project_key, id) DO UPDATE SET
            region_id = excluded.region_id,
            role = excluded.role,
            association_key = excluded.association_key,
            theory_path = excluded.theory_path,
            theory_heading = excluded.theory_heading,
            theory_text = excluded.theory_text,
            theory_prefix = excluded.theory_prefix,
            theory_suffix = excluded.theory_suffix,
            theory_ordinal = excluded.theory_ordinal,
            theory_hash = excluded.theory_hash,
            code_path = excluded.code_path,
            code_symbol = excluded.code_symbol,
            code_language = excluded.code_language,
            code_start = excluded.code_start,
            code_end = excluded.code_end,
            code_start_column = excluded.code_start_column,
            code_end_column = excluded.code_end_column,
            code_snippet = excluded.code_snippet,
            code_hash = excluded.code_hash,
            note = excluded.note,
            source = excluded.source,
            review = excluded.review,
            muted = excluded.muted,
            created_at = excluded.created_at,
            updated_at = excluded.updated_at",
        named_params! {
            ":project_key": project_key,
            ":id": &link.id,
            ":region_id": &link.region_id,
            ":role": role_text(link.role),
            ":association_key": &association,
            ":theory_path": &link.theory.path,
            ":theory_heading": &heading,
            ":theory_text": &link.theory.quote.text,
            ":theory_prefix": &link.theory.quote.prefix,
            ":theory_suffix": &link.theory.quote.suffix,
            ":theory_ordinal": link.theory.quote.ordinal as i64,
            ":theory_hash": &link.theory.quote.hash,
            ":code_path": &link.code.path,
            ":code_symbol": &link.code.symbol,
            ":code_language": &link.code.language,
            ":code_start": link.code.start as i64,
            ":code_end": link.code.end as i64,
            ":code_start_column": link.code.start_column.map(i64::from),
            ":code_end_column": link.code.end_column.map(i64::from),
            ":code_snippet": &link.code.snippet,
            ":code_hash": &link.code.hash,
            ":note": &link.note,
            ":source": source_text(link.source),
            ":review": review_text(link.review),
            ":muted": if link.muted { 1i64 } else { 0i64 },
            ":created_at": &link.created_at,
            ":updated_at": &link.updated_at,
        },
    )?;
    Ok(())
}
