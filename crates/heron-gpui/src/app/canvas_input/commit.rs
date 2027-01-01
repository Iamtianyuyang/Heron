use super::*;

impl HeronApp {
    #[allow(clippy::too_many_arguments)]
    pub(in crate::app) fn finish_canvas_drag_commit(
        &mut self,
        target: &CanvasTarget,
        mut preview: CanvasRect,
        drop_parent: Option<String>,
        followers: &[CanvasMovedRegion],
        resized: bool,
        scene: &super::super::canvas::CanvasBaseScene,
        bounds: CanvasBounds,
        viewport: CanvasViewport,
        _scroll_y: f32,
        _pointer: CanvasPoint,
        cx: &mut Context<Self>,
    ) {
        clamp_card_rect(&mut preview, bounds.width, bounds.height);
        let mut region_update: Option<Region> = None;
        if let CanvasTarget::Region { id } = target {
            if scene.region(id).is_some_and(|region| region.stale) {
                self.status = Status {
                    tone: Tone::Warn,
                    message: "PDF 指纹已变化，不能移动或缩放旧框".to_string(),
                };
                return;
            }
            if resized {
                let contains_children = scene
                    .regions
                    .iter()
                    .filter(|child| child.parent_id.as_deref() == Some(id.as_str()))
                    .all(|child| rect_contains_rect(preview, child.rect));
                if !contains_children {
                    self.status = Status {
                        tone: Tone::Warn,
                        message: "外框需要包含所有子区域，已保留原位置".to_string(),
                    };
                    return;
                }
                if let Some(parent_id) = scene
                    .region(id)
                    .and_then(|region| region.parent_id.as_deref())
                {
                    if scene
                        .region(parent_id)
                        .is_some_and(|parent| !rect_contains_rect(parent.rect, preview))
                    {
                        self.status = Status {
                            tone: Tone::Warn,
                            message: "子区域需要留在父区域内，已保留原位置".to_string(),
                        };
                        return;
                    }
                }
            }
            if !followers.is_empty()
                && !followers
                    .iter()
                    .all(|follower| rect_contains_rect(preview, follower.preview_rect))
            {
                self.status = Status {
                    tone: Tone::Warn,
                    message: "外框需要包含所有子区域，已保留原位置".to_string(),
                };
                return;
            }
            let parent_changed = scene
                .region(id)
                .is_some_and(|region| region.parent_id != drop_parent);
            if parent_changed {
                let Some(mut region) = self.session.as_ref().and_then(|session| {
                    session
                        .registry()
                        .file
                        .regions
                        .iter()
                        .find(|region| &region.id == id)
                        .cloned()
                }) else {
                    self.status = Status {
                        tone: Tone::Error,
                        message: "区域已不存在".to_string(),
                    };
                    return;
                };
                region.parent_id = drop_parent.clone();
                region_update = Some(region);
            }
        }
        let Some(document_path) = self.document.as_ref().map(|document| document.path.clone())
        else {
            return;
        };
        let page = self
            .document
            .as_ref()
            .and_then(|document| document.pdf.as_ref())
            .map(|pdf| pdf.current_page as u32 + 1)
            .unwrap_or(0);
        let normalized_document = super::super::normalize_path(&document_path);
        let mut targets = Vec::with_capacity(followers.len() + 1);
        targets.push((target.clone(), preview));
        targets.extend(followers.iter().map(|follower| {
            (
                CanvasTarget::Region {
                    id: follower.id.clone(),
                },
                follower.preview_rect,
            )
        }));
        let mut positions = Vec::new();
        for (position_target, rect) in targets {
            let Some(auto_rect) = scene.auto_rect_for_target(&position_target) else {
                return;
            };
            let Some(saved) = saved_position_from_rect(
                &document_path,
                &position_target,
                rect,
                auto_rect,
                viewport,
                page,
                false,
            ) else {
                return;
            };
            let unchanged = self.canvas_positions.iter().any(|position| {
                super::super::normalize_path(&position.document_path) == normalized_document
                    && position.note_key == saved.note_key
                    && position.page == saved.page
                    && position.x == saved.x
                    && position.y == saved.y
                    && position.width == saved.width
                    && position.height == saved.height
                    && position.inline == saved.inline
            });
            if unchanged {
                continue;
            }
            positions.push(MarginPosition {
                document_path: saved.document_path,
                note_key: saved.note_key,
                page: saved.page,
                x: saved.x,
                y: saved.y,
                width: saved.width,
                height: saved.height,
                inline: saved.inline,
                updated_at: 0,
            });
        }
        if positions.is_empty() && region_update.is_none() {
            return;
        }
        let result = self.session.as_mut().map(|session| match region_update {
            Some(region) if positions.is_empty() => session.upsert_region(region),
            region => session.upsert_canvas_layout(region, positions),
        });
        match result {
            Some(Ok(state)) => {
                self.sync_canvas_positions();
                self.canvas.hover = None;
                self.status = Status {
                    tone: Tone::Success,
                    message: format!("已保存布局（可撤销）· revision {}", state.registry_revision),
                };
                cx.notify();
            }
            Some(Err(error)) => {
                self.status = Status {
                    tone: Tone::Error,
                    message: error.to_string(),
                };
            }
            None => {}
        }
    }
}
