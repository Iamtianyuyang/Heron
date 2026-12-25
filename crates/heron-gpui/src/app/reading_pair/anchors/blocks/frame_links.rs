use super::*;
use heron_domain::links::FrameLink;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FrameEnd {
    From,
    To,
}

impl HeronApp {
    fn frame_link_blocked(&self, action: &str) -> Option<String> {
        if self.pair_menu_open() {
            return Some(format!("无法{action} · 请先关闭当前菜单"));
        }
        if self.research_copy_open() {
            return Some(format!("无法{action} · 请先关闭研究复制"));
        }
        if self.editing_paper_note() {
            return Some(format!("无法{action} · 请先完成批注编辑"));
        }
        if self.picking_parameter() {
            return Some(format!("无法{action} · 请先完成或取消参数配对"));
        }
        if self.confirming_file_reload() {
            return Some(format!("无法{action} · 请先处理文件重载"));
        }
        if self.session.is_none() || self.reading_pair.is_none() {
            return Some(format!("无法{action} · 项目已关闭"));
        }
        None
    }

    fn sync_frame_link_edit(&mut self, cx: &mut Context<Self>) {
        self.prepare_paper_anchors();
        cx.notify();
    }

    pub(super) fn connect_frame_link(
        &mut self,
        from: &ports::Endpoint,
        from_port: Option<String>,
        to: &ports::Endpoint,
        to_port: Option<String>,
        cx: &mut Context<Self>,
    ) {
        if let Some(message) = self.frame_link_blocked("连接框") {
            self.port_edit_error(message, cx);
            return;
        }
        if !from.paper || !to.paper {
            self.port_edit_error("无法连接框 · 请在两个框之间连线".into(), cx);
            return;
        }
        if from.id == to.id {
            self.port_edit_error("无法连接框 · 不能连接同一个框".into(), cx);
            return;
        }
        let id = match records::new_id("flk_gpui") {
            Ok(id) => id,
            Err(message) => {
                self.port_edit_error(format!("无法连接框 · {message}"), cx);
                return;
            }
        };
        let frame_link = FrameLink {
            id: id.clone(),
            from_region_id: from.id.clone(),
            to_region_id: to.id.clone(),
            from_port,
            to_port,
            color: None,
            created_at: String::new(),
            updated_at: String::new(),
        };
        let outcome = self
            .session
            .as_mut()
            .expect("checked session")
            .upsert_frame_link(frame_link)
            .map(|_| ())
            .map_err(|error| error.to_string());
        match outcome {
            Ok(()) => {
                self.select_frame_link_in_memory(&id, cx);
                self.status = Status {
                    tone: Tone::Success,
                    message: "已连接框 · 可撤销".into(),
                };
                self.sync_frame_link_edit(cx);
            }
            Err(message) => self.port_edit_error(format!("无法连接框 · {message}"), cx),
        }
    }

    pub(super) fn remove_frame_link_action(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(message) = self.frame_link_blocked("断开框间关联") {
            self.port_edit_error(message, cx);
            return;
        }
        let outcome = self
            .session
            .as_mut()
            .expect("checked session")
            .remove_frame_link(id)
            .map(|_| ())
            .map_err(|error| error.to_string());
        match outcome {
            Ok(()) => {
                self.begin_wire_retract(id, cx);
                if self.selected_frame_link.as_deref() == Some(id) {
                    self.selected_frame_link = None;
                    self.refresh_highlight();
                    self.refresh_excerpt();
                    self.sync_pdf_selection(cx);
                }
                self.status = Status {
                    tone: Tone::Success,
                    message: "已断开框间关联（可撤销）".into(),
                };
                self.sync_frame_link_edit(cx);
            }
            Err(message) => self.port_edit_error(format!("无法断开框间关联 · {message}"), cx),
        }
    }

    pub(in crate::app::reading_pair::anchors) fn frame_link_color(&self, id: &str) -> Option<u8> {
        self.session
            .as_ref()?
            .registry()
            .file
            .frame_links
            .iter()
            .find(|link| link.id == id)
            .and_then(|link| link.color)
    }

    pub(in crate::app::reading_pair::anchors) fn set_frame_link_color(
        &mut self,
        id: &str,
        color: Option<u8>,
        cx: &mut Context<Self>,
    ) {
        if let Some(message) = self.frame_link_blocked("改线色") {
            self.port_edit_error(message, cx);
            return;
        }
        if color.is_some_and(|t| t >= 8) {
            self.port_edit_error("无法改线色 · 颜色档超出范围".into(), cx);
            return;
        }
        let Some(mut frame_link) = self.session.as_ref().and_then(|session| {
            session
                .registry()
                .file
                .frame_links
                .iter()
                .find(|link| link.id == id)
                .cloned()
        }) else {
            return;
        };
        if frame_link.color == color {
            return;
        }
        frame_link.color = color;
        let outcome = self
            .session
            .as_mut()
            .expect("checked session")
            .upsert_frame_link(frame_link)
            .map(|_| ())
            .map_err(|error| error.to_string());
        match outcome {
            Ok(()) => {
                // 卡片不关、选中不变：写库推进了 registry_revision，把菜单 stamp 同步到新 revision。
                self.refresh_frame_wire_card(cx);
                self.status = Status {
                    tone: Tone::Success,
                    message: "已改线色（可撤销）".into(),
                };
                self.sync_frame_link_edit(cx);
            }
            Err(message) => self.port_edit_error(format!("无法改线色 · {message}"), cx),
        }
    }

    pub(super) fn rewire_frame_link_action(
        &mut self,
        id: &str,
        end: FrameEnd,
        endpoint: &ports::Endpoint,
        port: Option<String>,
        cx: &mut Context<Self>,
    ) {
        if let Some(message) = self.frame_link_blocked("改接框间关联") {
            self.port_edit_error(message, cx);
            return;
        }
        if !endpoint.paper {
            self.port_edit_error("无法改接框间关联 · 请选择另一个框".into(), cx);
            return;
        }
        let Some(mut frame_link) = self.session.as_ref().and_then(|session| {
            session
                .registry()
                .file
                .frame_links
                .iter()
                .find(|link| link.id == id)
                .cloned()
        }) else {
            self.port_edit_error("无法改接框间关联 · 关联已不存在".into(), cx);
            return;
        };
        match end {
            FrameEnd::From => {
                if frame_link.to_region_id == endpoint.id {
                    self.port_edit_error("无法改接框间关联 · 两端不能是同一个框".into(), cx);
                    return;
                }
                frame_link.from_region_id = endpoint.id.clone();
                frame_link.from_port = port;
            }
            FrameEnd::To => {
                if frame_link.from_region_id == endpoint.id {
                    self.port_edit_error("无法改接框间关联 · 两端不能是同一个框".into(), cx);
                    return;
                }
                frame_link.to_region_id = endpoint.id.clone();
                frame_link.to_port = port;
            }
        }
        frame_link.updated_at = String::new();
        let outcome = self
            .session
            .as_mut()
            .expect("checked session")
            .upsert_frame_link(frame_link)
            .map(|_| ())
            .map_err(|error| error.to_string());
        match outcome {
            Ok(()) => {
                self.select_frame_link_in_memory(id, cx);
                self.status = Status {
                    tone: Tone::Success,
                    message: "已改接框间关联（可撤销）".into(),
                };
                self.sync_frame_link_edit(cx);
            }
            Err(message) => self.port_edit_error(format!("无法改接框间关联 · {message}"), cx),
        }
    }
}
