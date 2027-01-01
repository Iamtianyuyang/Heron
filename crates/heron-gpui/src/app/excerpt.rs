//! `app.rs` 拆出的摘录与高亮。

use super::*;

impl HeronApp {
    pub(crate) fn refresh_highlight(&mut self) {
        self.highlight = None;
        let (Some(session), Some(document)) = (&self.session, &self.document) else {
            return;
        };
        if document.is_pdf {
            return;
        }
        let Some(region_id) = &self.selected_region else {
            return;
        };
        let Some(region) = session
            .registry()
            .file
            .regions
            .iter()
            .find(|region| &region.id == region_id)
        else {
            return;
        };
        if normalize_path(&region.theory.path) != normalize_path(&document.path) {
            return;
        }
        let needle = region.theory.start.text.trim();
        if needle.is_empty() {
            return;
        }
        let start = document
            .lines
            .iter()
            .position(|line| line.contains(needle))
            .map(|index| index + 1);
        let end = if region.theory.end.text.trim().is_empty() {
            None
        } else {
            document
                .lines
                .iter()
                .position(|line| line.contains(region.theory.end.text.trim()))
                .map(|index| index + 1)
        };
        if let Some(start) = start {
            self.highlight = Some((start, end.unwrap_or(start).max(start)));
        }
    }

    pub(crate) fn excerpt_link(&self) -> Option<&Link> {
        self.excerpt_link_for(
            self.selected_link.as_deref(),
            self.selected_region.as_deref(),
        )
    }

    pub(crate) fn excerpt_link_for(
        &self,
        link_id: Option<&str>,
        region_id: Option<&str>,
    ) -> Option<&Link> {
        let links = &self.session.as_ref()?.registry().file.links;
        if let Some(id) = link_id {
            return links.iter().find(|link| link.id == id);
        }
        let region = region_id?;
        links
            .iter()
            .find(|link| link.region_id.as_deref() == Some(region))
    }

    pub(crate) fn refresh_excerpt(&mut self) {
        self.excerpt = None;
        let (Some(session), Some(link)) = (&self.session, self.excerpt_link()) else {
            return;
        };
        let file = &session.registry().file;
        if self.snapshot_ui.checkpoint_blocks(&link.id) {
            return;
        }
        let region = link
            .region_id
            .as_ref()
            .and_then(|id| file.regions.iter().find(|item| &item.id == id));
        if self.check_pdf_excerpt(link, region) {
            self.excerpt = Some(self.pdf_excerpt(session, link));
            return;
        }
        let (start, end) = self.snapshot_ui.checkpoint_lines(link);
        let start = start.max(1);
        let end = end.max(start);
        match session.read_text_file(&link.code.path) {
            Ok(document) => {
                let lines = document
                    .text
                    .split('\n')
                    .enumerate()
                    .filter(|(index, _)| {
                        let number = index + 1;
                        number >= start as usize && number <= end as usize
                    })
                    .map(|(index, line)| {
                        (
                            index + 1,
                            line.strip_suffix('\r').unwrap_or(line).to_string(),
                        )
                    })
                    .collect();
                self.excerpt = Some(CodeExcerpt {
                    checked_link: None,
                    path: link.code.path.clone(),
                    start,
                    end,
                    lines,
                    error: None,
                });
            }
            Err(error) => {
                self.excerpt = Some(CodeExcerpt {
                    checked_link: None,
                    path: link.code.path.clone(),
                    start,
                    end,
                    lines: Vec::new(),
                    error: Some(error.to_string()),
                });
            }
        }
    }

    pub(crate) fn sanitize_selection(&mut self, cx: &mut Context<Self>) {
        self.set_selected_source_code_link(None);
        if let Some(session) = &self.session {
            let file = &session.registry().file;
            if let Some(id) = &self.selected_region {
                if !file.regions.iter().any(|region| &region.id == id) {
                    self.selected_region = None;
                }
            }
            if let Some(id) = &self.selected_link {
                if !file.links.iter().any(|link| &link.id == id) {
                    self.selected_link = None;
                }
            }
            if let Some(id) = &self.selected_frame_link {
                if !file.frame_links.iter().any(|link| &link.id == id) {
                    self.selected_frame_link = None;
                }
            }
        }
        self.refresh_highlight();
        self.refresh_excerpt();
        self.sync_pdf_selection_inner(cx, false);
    }

    pub(crate) fn restore_selection_after_history(
        &mut self,
        history: &HistoryEntry,
        cx: &mut Context<Self>,
    ) {
        if let Some(sticky) = history
            .entities
            .iter()
            .find(|item| item.kind == HistoryEntityKind::Sticky)
        {
            self.refresh_sticky_history(&sticky.id);
            if history
                .entities
                .iter()
                .all(|item| item.kind == HistoryEntityKind::Sticky)
            {
                cx.notify();
                return;
            }
        }
        self.sanitize_selection(cx);
        if history.label == "edit_pdf_area" && self.reading_pair.is_some() {
            return;
        }
        let mut link_ids = Vec::new();
        let mut region_ids = Vec::new();
        let mut frame_link_ids = Vec::new();
        let mut code_id = None;
        {
            let Some(session) = &self.session else {
                return;
            };
            let file = &session.registry().file;
            for entity in &history.entities {
                match entity.kind {
                    HistoryEntityKind::Link => {
                        if file.links.iter().any(|link| link.id == entity.id)
                            && !link_ids.contains(&entity.id)
                        {
                            link_ids.push(entity.id.clone());
                        }
                    }
                    HistoryEntityKind::Region => {
                        if file.regions.iter().any(|region| region.id == entity.id)
                            && !region_ids.contains(&entity.id)
                        {
                            region_ids.push(entity.id.clone());
                        }
                    }
                    HistoryEntityKind::Evidence => {
                        if let Some(evidence) = file
                            .evidence
                            .iter()
                            .find(|evidence| evidence.id == entity.id)
                        {
                            if let Some(link_id) = &evidence.link_id {
                                if file.links.iter().any(|link| &link.id == link_id)
                                    && !link_ids.contains(link_id)
                                {
                                    link_ids.push(link_id.clone());
                                }
                            }
                            if let Some(region_id) = &evidence.region_id {
                                if file.regions.iter().any(|region| &region.id == region_id)
                                    && !region_ids.contains(region_id)
                                {
                                    region_ids.push(region_id.clone());
                                }
                            }
                        }
                    }
                    HistoryEntityKind::MarginPosition => {
                        let position = serde_json::from_str::<(String, String)>(&entity.id).ok();
                        let note_key = position
                            .as_ref()
                            .map_or(entity.id.as_str(), |(_, key)| key.as_str());
                        if let Some(link_id) = note_key
                            .strip_prefix("link-note:")
                            .or_else(|| note_key.strip_prefix("pdf-link-note:"))
                        {
                            if file.links.iter().any(|link| link.id == link_id)
                                && !link_ids.iter().any(|id| id == link_id)
                            {
                                link_ids.push(link_id.to_string());
                            }
                        } else {
                            let region_id = note_key
                                .strip_prefix("pdf-region-note:")
                                .unwrap_or(note_key);
                            if file.regions.iter().any(|region| region.id == region_id)
                                && !region_ids.iter().any(|id| id == region_id)
                            {
                                region_ids.push(region_id.to_owned());
                            }
                        }
                    }
                    HistoryEntityKind::Sticky => {}
                    HistoryEntityKind::FrameLink => {
                        if let Some(frame_link) = file
                            .frame_links
                            .iter()
                            .find(|frame_link| frame_link.id == entity.id)
                        {
                            if !frame_link_ids.contains(&entity.id) {
                                frame_link_ids.push(entity.id.clone());
                            }
                            for region_id in [&frame_link.from_region_id, &frame_link.to_region_id]
                            {
                                if file.regions.iter().any(|region| &region.id == region_id)
                                    && !region_ids.contains(region_id)
                                {
                                    region_ids.push(region_id.clone());
                                }
                            }
                        }
                    }
                    HistoryEntityKind::CodeBlock => {
                        if file.code_blocks.iter().any(|block| block.id == entity.id) {
                            code_id = Some(entity.id.clone());
                        }
                    }
                }
            }
        }
        self.select_code_block(code_id);
        if history.label == "create_pdf_block" {
            if let Some(region) = region_ids.first() {
                self.select_region(region, cx);
            } else {
                self.save_current_reading_selection();
            }
            return;
        }
        if let Some(frame_link_id) = frame_link_ids.first() {
            self.select_code_block(None);
            self.selected_region = None;
            self.selected_link = None;
            self.selected_frame_link = Some(frame_link_id.clone());
            self.refresh_highlight();
            self.refresh_excerpt();
            self.sync_pdf_selection(cx);
            return;
        }
        if matches!(
            history.label.as_str(),
            "create_region_link" | "connect_blocks" | "disconnect_blocks" | "rewire_link"
        ) {
            if let Some(link_id) = link_ids.first() {
                self.select_link(link_id, cx);
            } else if let Some(region) = region_ids
                .first()
                .filter(|_| history.label == "disconnect_blocks")
            {
                self.select_region(region, cx);
            } else {
                self.save_current_reading_selection();
            }
            return;
        }
        let region_centric =
            history.label.contains("region") || history.label.contains("canvas_layout");
        if region_centric {
            if let Some(region_id) = region_ids.first() {
                self.selected_region = Some(region_id.clone());
                self.selected_link = None;
                self.selected_frame_link = None;
                self.refresh_highlight();
                self.refresh_excerpt();
            }
            return;
        }
        if let Some(link_id) = link_ids.first() {
            let link_region = self.session.as_ref().and_then(|session| {
                session
                    .registry()
                    .file
                    .links
                    .iter()
                    .find(|link| &link.id == link_id)
                    .and_then(|link| link.region_id.clone())
            });
            self.selected_link = Some(link_id.clone());
            self.selected_frame_link = None;
            if let Some(region_id) = link_region {
                self.selected_region = Some(region_id);
            }
            self.refresh_highlight();
            self.refresh_excerpt();
            return;
        }
        if let Some(region_id) = region_ids.first() {
            self.selected_region = Some(region_id.clone());
            self.selected_link = None;
            self.selected_frame_link = None;
            self.refresh_highlight();
            self.refresh_excerpt();
        }
    }
}
