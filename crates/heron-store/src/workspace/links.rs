//! `workspace.rs` 的这一组辅助函数：从原文件原样切出，只是挪到了子模块。

use super::*;
use rusqlite::{named_params, params};

pub(crate) fn evidence_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Evidence> {
    Ok(Evidence {
        id: row.get("id")?,
        link_id: row.get("link_id")?,
        region_id: row.get("region_id")?,
        path: row.get("path")?,
        note: row.get("note")?,
        created_at: row.get("created_at")?,
    })
}

pub(crate) fn upsert_evidence_row(
    connection: &Connection,
    project_key: &str,
    evidence: &Evidence,
) -> Result<(), WorkspaceError> {
    connection.execute(
        "INSERT INTO workspace_evidence
            (project_key, id, link_id, region_id, path, note, created_at)
         VALUES (:project_key, :id, :link_id, :region_id, :path, :note, :created_at)
         ON CONFLICT(project_key, id) DO UPDATE SET
            link_id = excluded.link_id,
            region_id = excluded.region_id,
            path = excluded.path,
            note = excluded.note,
            created_at = excluded.created_at",
        named_params! {
            ":project_key": project_key,
            ":id": &evidence.id,
            ":link_id": &evidence.link_id,
            ":region_id": &evidence.region_id,
            ":path": &evidence.path,
            ":note": &evidence.note,
            ":created_at": &evidence.created_at,
        },
    )?;
    Ok(())
}

pub(crate) fn encode_margin_position_entity_id(
    document_path: &str,
    note_key: &str,
) -> Result<String, WorkspaceError> {
    encode_record(&(document_path, note_key))
}

pub(crate) fn decode_margin_position_entity_id(
    id: &str,
) -> Result<(String, String), WorkspaceError> {
    serde_json::from_str::<(String, String)>(id).map_err(|error| {
        WorkspaceError::Database(format!("cannot decode margin position journal id: {error}"))
    })
}

pub(crate) fn margin_position_from_row(
    row: &rusqlite::Row<'_>,
) -> rusqlite::Result<MarginPosition> {
    Ok(MarginPosition {
        document_path: row.get("document_path")?,
        note_key: row.get("note_key")?,
        page: row.get::<_, i64>("page")? as u32,
        x: row.get("x")?,
        y: row.get("y")?,
        width: row.get("width")?,
        height: row.get("height")?,
        inline: row.get::<_, i64>("inline")? != 0,
        updated_at: row.get("updated_at")?,
    })
}

pub(crate) fn load_margin_position_by_key(
    connection: &Connection,
    project_key: &str,
    document_path: &str,
    note_key: &str,
) -> Result<Option<MarginPosition>, WorkspaceError> {
    let position = connection
        .query_row(
            "SELECT document_path, note_key, page, x, y, width, height, inline, updated_at
             FROM workspace_margin_positions
             WHERE project_key = ?1 AND document_path = ?2 AND note_key = ?3",
            params![project_key, document_path, note_key],
            margin_position_from_row,
        )
        .optional()?;
    Ok(position)
}

pub(crate) fn delete_margin_position_row(
    connection: &Connection,
    project_key: &str,
    document_path: &str,
    note_key: &str,
) -> Result<(), WorkspaceError> {
    connection.execute(
        "DELETE FROM workspace_margin_positions
         WHERE project_key = ?1 AND document_path = ?2 AND note_key = ?3",
        params![project_key, document_path, note_key],
    )?;
    Ok(())
}

pub(crate) fn upsert_margin_position_row(
    connection: &Connection,
    project_key: &str,
    position: &MarginPosition,
) -> Result<(), WorkspaceError> {
    connection.execute(
        "INSERT INTO workspace_margin_positions
            (project_key, document_path, note_key, page, x, y, width, height, inline, updated_at)
         VALUES (
            :project_key, :document_path, :note_key, :page, :x, :y, :width, :height, :inline,
            :updated_at
         )
         ON CONFLICT(project_key, document_path, note_key) DO UPDATE SET
            page = excluded.page,
            x = excluded.x,
            y = excluded.y,
            width = excluded.width,
            height = excluded.height,
            inline = excluded.inline,
            updated_at = excluded.updated_at",
        named_params! {
            ":project_key": project_key,
            ":document_path": &position.document_path,
            ":note_key": &position.note_key,
            ":page": i64::from(position.page),
            ":x": i64::from(position.x),
            ":y": i64::from(position.y),
            ":width": i64::from(position.width),
            ":height": position.height.map(i64::from),
            ":inline": if position.inline { 1i64 } else { 0i64 },
            ":updated_at": position.updated_at,
        },
    )?;
    Ok(())
}

pub(crate) fn load_region_by_id(
    connection: &Connection,
    project_key: &str,
    id: &str,
) -> Result<Option<Region>, WorkspaceError> {
    let region = connection
        .query_row(
            "SELECT * FROM workspace_regions WHERE project_key = ?1 AND id = ?2",
            params![project_key, id],
            region_from_row,
        )
        .optional()?;
    Ok(region)
}

pub(crate) fn load_code_block_by_id(
    connection: &Connection,
    project_key: &str,
    id: &str,
) -> Result<Option<CodeBlock>, WorkspaceError> {
    let block = connection
        .query_row(
            "SELECT * FROM workspace_code_blocks WHERE project_key = ?1 AND id = ?2",
            params![project_key, id],
            code_block_from_row,
        )
        .optional()?;
    Ok(block)
}

pub(crate) fn load_link_by_id(
    connection: &Connection,
    project_key: &str,
    id: &str,
) -> Result<Option<Link>, WorkspaceError> {
    let link = connection
        .query_row(
            "SELECT * FROM workspace_links WHERE project_key = ?1 AND id = ?2",
            params![project_key, id],
            link_from_row,
        )
        .optional()?;
    Ok(link)
}

pub(crate) fn frame_link_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<FrameLink> {
    Ok(FrameLink {
        id: row.get("id")?,
        from_region_id: row.get("from_region_id")?,
        to_region_id: row.get("to_region_id")?,
        from_port: row.get("from_port")?,
        to_port: row.get("to_port")?,
        // 越界或超出 u8 的整数折成 u8::MAX，交给读侧 sanitize 归一为默认色并告警；
        // 不能直接 `as u8`，否则 256 会环绕成 0 被当成合法色。
        color: row
            .get::<_, Option<i64>>("color")?
            .map(|value| u8::try_from(value).unwrap_or(u8::MAX)),
        created_at: row.get("created_at")?,
        updated_at: row.get("updated_at")?,
    })
}

pub(crate) fn upsert_frame_link_row(
    connection: &Connection,
    project_key: &str,
    frame_link: &FrameLink,
) -> Result<(), WorkspaceError> {
    connection.execute(
        "INSERT INTO workspace_frame_links (
            project_key, id, from_region_id, to_region_id,
            from_port, to_port, color, created_at, updated_at
         ) VALUES (
            :project_key, :id, :from_region_id, :to_region_id,
            :from_port, :to_port, :color, :created_at, :updated_at
         )
         ON CONFLICT(project_key, id) DO UPDATE SET
            from_region_id = excluded.from_region_id,
            to_region_id = excluded.to_region_id,
            from_port = excluded.from_port,
            to_port = excluded.to_port,
            color = excluded.color,
            created_at = excluded.created_at,
            updated_at = excluded.updated_at",
        named_params! {
            ":project_key": project_key,
            ":id": &frame_link.id,
            ":from_region_id": &frame_link.from_region_id,
            ":to_region_id": &frame_link.to_region_id,
            ":from_port": &frame_link.from_port,
            ":to_port": &frame_link.to_port,
            ":color": frame_link.color.map(i64::from),
            ":created_at": &frame_link.created_at,
            ":updated_at": &frame_link.updated_at,
        },
    )?;
    Ok(())
}

pub(crate) fn load_frame_link_by_id(
    connection: &Connection,
    project_key: &str,
    id: &str,
) -> Result<Option<FrameLink>, WorkspaceError> {
    let mut frame_link = connection
        .query_row(
            "SELECT * FROM workspace_frame_links WHERE project_key = ?1 AND id = ?2",
            params![project_key, id],
            frame_link_from_row,
        )
        .optional()?;
    if let Some(frame_link) = frame_link.as_mut() {
        sanitize_frame_link_color(frame_link);
    }
    Ok(frame_link)
}

pub(crate) fn validate_frame_link(
    connection: &Connection,
    project_key: &str,
    frame_link: &FrameLink,
) -> Result<(), WorkspaceError> {
    if frame_link.id.is_empty() || frame_link.id.len() > 128 {
        return Err(WorkspaceError::Validation(
            "invalid frame link id".to_string(),
        ));
    }
    if !row_exists(
        connection,
        "workspace_regions",
        project_key,
        &frame_link.from_region_id,
    )? || !row_exists(
        connection,
        "workspace_regions",
        project_key,
        &frame_link.to_region_id,
    )? {
        return Err(WorkspaceError::Validation(format!(
            "frame link `{}` references a missing region",
            frame_link.id
        )));
    }
    if frame_link.from_region_id == frame_link.to_region_id {
        return Err(WorkspaceError::Validation(format!(
            "frame link `{}` connects a frame to itself",
            frame_link.id
        )));
    }
    if frame_link.color.is_some_and(|color| color > 7) {
        return Err(WorkspaceError::Validation(format!(
            "frame link `{}` color is out of range",
            frame_link.id
        )));
    }
    let ports = if frame_link.from_port.is_some() || frame_link.to_port.is_some() {
        Some(ports::read_custom_ports(connection, project_key)?)
    } else {
        None
    };
    if let Some(ports) = ports {
        for (port_id, region_id) in [
            (&frame_link.from_port, &frame_link.from_region_id),
            (&frame_link.to_port, &frame_link.to_region_id),
        ] {
            let Some(port_id) = port_id else {
                continue;
            };
            let owned = ports.frame_ports.iter().any(|set| {
                set.owner
                    == FrameOwner::Region {
                        id: region_id.clone(),
                    }
                    && set.ports.iter().any(|port| &port.id == port_id)
            });
            if !owned {
                return Err(WorkspaceError::Validation(format!(
                    "frame link `{}` port `{port_id}` does not belong to its frame",
                    frame_link.id
                )));
            }
        }
    }
    Ok(())
}

pub(crate) fn load_evidence_by_id(
    connection: &Connection,
    project_key: &str,
    id: &str,
) -> Result<Option<Evidence>, WorkspaceError> {
    let evidence = connection
        .query_row(
            "SELECT * FROM workspace_evidence WHERE project_key = ?1 AND id = ?2",
            params![project_key, id],
            evidence_from_row,
        )
        .optional()?;
    Ok(evidence)
}
