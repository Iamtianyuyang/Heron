use super::*;

impl HeronApp {
    /// 断线回缩的起点：拿上一帧画出来的几何当快照。线一删就没有别的来源了，
    /// 所以必须在删掉之前调用（design/s3-toggle-and-resize.md §四.2）。
    pub(in crate::app) fn begin_wire_retract(&mut self, id: &str, cx: &mut Context<Self>) {
        if cx.reduce_motion() {
            return;
        }
        let Some(pair) = &mut self.reading_pair else {
            return;
        };
        let route = pair.anchors.blocks.painted_routes.borrow().get(id).cloned();
        let Some(route) = route else {
            return;
        };
        let tone = pair
            .anchors
            .blocks
            .painted_tones
            .borrow()
            .get(id)
            .copied()
            .unwrap_or(crate::app::design::tokens::MUTED);
        let now = cx.background_executor().now();
        pair.anchors.motion.begin_retract(id, &route, tone, now);
        cx.notify();
    }

    pub(in crate::app) fn remove_desk_code_block(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.guard_paper_note("移除代码块", cx)
            || self.guard_paper_queue(cx)
            || self.guard_parked_source_drafts(cx)
        {
            return;
        }
        self.status = match self.remove_selected_code_block(id) {
            Ok(()) => {
                self.select_code_block(None);
                Status {
                    tone: Tone::Success,
                    message: "已移除代码块 · 源码和其他块均保留，可撤销".into(),
                }
            }
            Err(message) => Status {
                tone: Tone::Warn,
                message,
            },
        };
        cx.notify();
    }

    /// 选中连线后按 Delete：只断线，不碰两端挂着的框或代码块。
    ///
    /// 返回 Some(true) 表示这次按键已经被连线吃掉；None 表示没有选中的连线，
    /// 交回给原有的代码块删除路径。
    pub(in crate::app) fn delete_selected_wire(&mut self, cx: &mut Context<Self>) -> Option<bool> {
        if let Some(id) = self.selected_frame_link.clone() {
            self.remove_frame_link_action(&id, cx);
            return Some(true);
        }
        let id = self.selected_link.clone()?;
        Some(match self.wire_access(&id) {
            commands::RedirectAccess::Editable => {
                self.start_block_change(commit::Action::Disconnect(&id, false), cx);
                true
            }
            commands::RedirectAccess::SelectOnly => {
                self.status = Status {
                    tone: Tone::Warn,
                    message: WIRE_CONTENT_REFUSAL.into(),
                };
                cx.notify();
                true
            }
            commands::RedirectAccess::Blocked => {
                self.status = Status {
                    tone: Tone::Warn,
                    message: "此关联已变化 · 无法断开".into(),
                };
                cx.notify();
                true
            }
        })
    }

    pub(in crate::app) fn selected_code_block_delete_ready(&self) -> bool {
        self.selected_code_id()
            .is_some_and(|id| self.selected_code_block_delete_refusal(id).is_none())
    }

    pub(in crate::app) fn selected_code_block_delete_refusal(&self, id: &str) -> Option<String> {
        if self.has_parked_source_drafts() {
            return Some("其他源码有未保存修改，请点「草稿」切回并逐个保存（Ctrl+S）".into());
        }
        self.validate_selected_code_block_removal(id).err()
    }

    pub(in crate::app) fn selected_source_link_delete_refusal(
        &self,
        link_id: &str,
    ) -> Option<String> {
        if self.selected_source_code_link_id() != Some(link_id) {
            return None;
        }
        if self.has_parked_source_drafts() {
            return Some("其他源码有未保存修改，请点「草稿」切回并逐个保存（Ctrl+S）".into());
        }
        Some("此代码块仍有关联，请先断开连线或解除参数配对。".into())
    }

    fn validate_selected_code_block_removal(&self, id: &str) -> Result<(), String> {
        if self.paper_box_active()
            || self.pair_menu_open()
            || self.research_copy_open()
            || self.editing_paper_note()
            || self.editor_marked_range.is_some()
            || self.picking_parameter()
            || self
                .reading_pair
                .as_ref()
                .is_some_and(|pair| pair.anchors.blocks.busy())
            || self.selected_code_id() != Some(id)
        {
            return Err("请先结束当前操作，重新选择要移除的代码块".into());
        }
        let pair = self.reading_pair.as_ref().ok_or("对照已关闭")?;
        let session = self.session.as_ref().ok_or("项目已关闭")?;
        let file = &session.registry().file;
        let current = file.code_blocks.iter().any(|block| {
            block.id == id && block.code.path == pair.path && self.matches_code_anchor(&block.code)
        });
        if !current {
            return Err("代码块已变化，请保存源码后重新选择".into());
        }
        let block = file
            .code_blocks
            .iter()
            .find(|block| block.id == id)
            .ok_or("代码块已变化，请保存源码后重新选择")?;
        if file
            .links
            .iter()
            .any(|link| CodeKey::from(&link.code) == CodeKey::from(&block.code))
        {
            return Err("此代码块仍有关联，请先断开连线或解除参数配对。".into());
        }
        Ok(())
    }

    fn remove_selected_code_block(&mut self, id: &str) -> Result<(), String> {
        self.validate_selected_code_block_removal(id)?;
        self.session
            .as_mut()
            .ok_or("项目已关闭")?
            .remove_code_block(id)
            .map(|_| ())
            .map_err(|error| error.to_string())
    }
}
