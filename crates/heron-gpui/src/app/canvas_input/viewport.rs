use super::*;

impl HeronApp {
    pub(in crate::app) fn canvas_viewport(&self) -> (CanvasBounds, CanvasViewport) {
        let captured = self.canvas.bounds.get();
        let width = if captured.width > 1.0 {
            captured.width
        } else {
            804.0
        };
        let height = if captured.height > 1.0 {
            captured.height
        } else {
            700.0
        };
        (
            captured,
            CanvasViewport {
                width: width.round().max(1.0) as u32,
                height: height.round().max(1.0) as u32,
            },
        )
    }

    pub(in crate::app) fn sync_canvas_positions(&mut self) {
        self.canvas_positions = self
            .session
            .as_ref()
            .map(|session| {
                session
                    .margin_positions()
                    .iter()
                    .map(CanvasSavedPosition::from)
                    .collect()
            })
            .unwrap_or_default();
        self.canvas.scene.borrow_mut().take();
    }

    pub(in crate::app) fn sync_canvas_position(&mut self, path: &str, note: &str) {
        let current = self
            .session
            .as_ref()
            .and_then(|session| session.margin_position(path, note));
        let index = self.canvas_positions.binary_search_by(|item| {
            (item.document_path.as_str(), item.note_key.as_str()).cmp(&(path, note))
        });
        match (index, current) {
            (Ok(index), Some(position)) => self.canvas_positions[index] = position.into(),
            (Err(index), Some(position)) => self.canvas_positions.insert(index, position.into()),
            (Ok(index), None) => {
                self.canvas_positions.remove(index);
            }
            (Err(_), None) => {}
        }
        self.canvas.scene.borrow_mut().take();
    }

    pub(in crate::app) fn sync_history_positions(&mut self, history: &heron_store::HistoryEntry) {
        for entity in &history.entities {
            if entity.kind != heron_store::HistoryEntityKind::MarginPosition {
                continue;
            }
            let Ok((path, note)) = serde_json::from_str::<(String, String)>(&entity.id) else {
                self.sync_canvas_positions();
                return;
            };
            self.sync_canvas_position(&path, &note);
        }
    }

    pub(in crate::app) fn canvas_select_region_in_memory(&mut self, id: &str) -> bool {
        if self.inspector_has_unsaved_changes()
            && (self.selected_region.as_deref() != Some(id) || self.selected_link.is_some())
        {
            self.guard_dirty_inspector("切换区域");
            return false;
        }
        self.discard_inspector_edit();
        self.set_selected_source_code_link(None);
        self.selected_region = Some(id.to_string());
        self.selected_link = None;
        self.refresh_highlight();
        self.refresh_excerpt();
        true
    }

    pub(in crate::app) fn canvas_select_link_in_memory(&mut self, id: &str) -> bool {
        if self.inspector_has_unsaved_changes() && self.selected_link.as_deref() != Some(id) {
            self.guard_dirty_inspector("切换关联");
            return false;
        }
        self.discard_inspector_edit();
        self.set_selected_source_code_link(None);
        self.selected_link = Some(id.to_string());
        if let Some(session) = &self.session {
            if let Some(link) = session
                .registry()
                .file
                .links
                .iter()
                .find(|link| link.id == id)
            {
                if let Some(region_id) = &link.region_id {
                    self.selected_region = Some(region_id.clone());
                }
            }
        }
        self.refresh_highlight();
        self.refresh_excerpt();
        true
    }

    pub(in crate::app) fn selected_canvas_target(&self) -> Option<CanvasTarget> {
        if let Some(link_id) = &self.selected_link {
            return Some(CanvasTarget::LinkNote {
                link_id: link_id.clone(),
            });
        }
        self.selected_region
            .as_ref()
            .map(|id| CanvasTarget::Region { id: id.clone() })
    }
}
