use super::*;
use heron_app::FrameEndpoint;
use heron_domain::links::{FrameOwner, FrameSide};

fn endpoint_for(selection: &ports::CustomPortSelection) -> FrameEndpoint {
    if selection.endpoint.paper {
        FrameEndpoint::Region(selection.endpoint.id.clone())
    } else {
        FrameEndpoint::Code(selection.endpoint.id.clone())
    }
}

fn binding_for(file: &LinksFile, link_id: &str) -> (Option<String>, Option<String>) {
    file.port_binding(link_id).map_or((None, None), |binding| {
        (binding.paper_port.clone(), binding.code_port.clone())
    })
}

impl HeronApp {
    pub(super) fn port_edit_blocked(&self, action: &str) -> Option<String> {
        if self.pair_menu_open() {
            return Some(format!("无法{action} · 请先关闭当前菜单"));
        }
        if self.inline_actions_open() {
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
        if self.choosing_stroke() {
            return Some(format!("无法{action} · 请先关闭线型菜单"));
        }
        if self.confirming_file_reload() {
            return Some(format!("无法{action} · 请先处理文件重载"));
        }
        if self.editor_marked_range.is_some() {
            return Some(format!("无法{action} · 文件正在编辑输入"));
        }
        if let Some(error) = &self.editor_error {
            return Some(format!("无法{action} · {error}"));
        }
        let Some(editor) = &self.editor else {
            return Some(format!("无法{action} · 请先打开源码"));
        };
        if editor.dirty() {
            return Some(format!("无法{action} · 请先保存源码"));
        }
        if self.paper_box_active() {
            return Some(format!("无法{action} · 请先完成当前操作，或按 Esc 取消"));
        }
        if self.session.is_none() || self.reading_pair.is_none() {
            return Some(format!("无法{action} · 项目已关闭"));
        }
        None
    }

    pub(super) fn port_edit_error(&mut self, message: String, cx: &mut Context<Self>) {
        self.status = Status {
            tone: Tone::Warn,
            message,
        };
        cx.notify();
    }

    pub(super) fn port_bound_links(&self, selection: &ports::CustomPortSelection) -> Vec<String> {
        let Some(port_id) = selection.key.port.as_deref() else {
            return Vec::new();
        };
        let Some(file) = self
            .session
            .as_ref()
            .map(|session| &session.registry().file)
        else {
            return Vec::new();
        };
        let paper = selection.key.paper();
        file.port_bindings
            .iter()
            .filter(|binding| {
                let chosen = if paper {
                    binding.paper_port.as_deref()
                } else {
                    binding.code_port.as_deref()
                };
                chosen == Some(port_id) && file.links.iter().any(|link| link.id == binding.link_id)
            })
            .map(|binding| binding.link_id.clone())
            .collect()
    }

    fn sync_port_edit(&mut self, cx: &mut Context<Self>) {
        self.prepare_paper_anchors();
        cx.notify();
    }

    pub(super) fn add_custom_port_at(
        &mut self,
        endpoint_id: String,
        paper: bool,
        bounds: Bounds<Pixels>,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        if let Some(message) = self.port_edit_blocked("添加连线点") {
            self.port_edit_error(message, cx);
            return;
        }
        let Some((side, offset_milli)) = ports::snap_frame_port(bounds, position) else {
            self.port_edit_error("无法添加连线点 · 框内没有可用位置".into(), cx);
            return;
        };
        let endpoint = if paper {
            FrameEndpoint::Region(endpoint_id.clone())
        } else {
            FrameEndpoint::Code(endpoint_id.clone())
        };
        let outcome = {
            let session = self.session.as_mut().expect("checked session");
            match session.add_frame_port(endpoint.clone(), side, offset_milli) {
                Ok(receipt) => {
                    let frame = session
                        .registry()
                        .file
                        .frame_owner(&endpoint)
                        .map(|owner| FrameKey::from_owner(&owner));
                    Ok((receipt.port.id, frame))
                }
                Err(error) => Err(error.to_string()),
            }
        };
        match outcome {
            Ok((port_id, Some(frame))) => {
                self.select_custom_port(Some(ports::CustomPortSelection {
                    key: PortKey::custom(frame, port_id),
                    endpoint: ports::Endpoint {
                        id: endpoint_id,
                        paper,
                    },
                }));
                self.status = Status {
                    tone: Tone::Success,
                    message: "已添加连线点 · 可拖动调整· 可撤销".into(),
                };
                self.sync_port_edit(cx);
            }
            Ok((_, None)) => self.port_edit_error("无法添加连线点 · 所属框已不存在".into(), cx),
            Err(message) => self.port_edit_error(format!("无法添加连线点 · {message}"), cx),
        }
    }

    pub(super) fn move_custom_port(
        &mut self,
        endpoint: &ports::Endpoint,
        key: &ports::PortKey,
        side: FrameSide,
        offset_milli: u16,
        cx: &mut Context<Self>,
    ) {
        if let Some(message) = self.port_edit_blocked("移动连线点") {
            self.port_edit_error(message, cx);
            return;
        }
        let Some(port_id) = key.port.clone() else {
            self.promote_and_move_auto_port(endpoint, key, side, offset_milli, cx);
            return;
        };
        let endpoint = if endpoint.paper {
            FrameEndpoint::Region(endpoint.id.clone())
        } else {
            FrameEndpoint::Code(endpoint.id.clone())
        };
        let outcome = {
            let session = self.session.as_mut().expect("checked session");
            let unchanged = session
                .registry()
                .file
                .frame_port(&key.frame.owner(), &port_id)
                .is_some_and(|port| port.side == side && port.offset_milli == offset_milli);
            if unchanged {
                Ok(false)
            } else {
                session
                    .move_frame_port(endpoint, &port_id, side, offset_milli)
                    .map(|_| true)
                    .map_err(|error| error.to_string())
            }
        };
        match outcome {
            Ok(true) => {
                self.status = Status {
                    tone: Tone::Success,
                    message: "已移动连线点 · 可撤销".into(),
                };
                self.sync_port_edit(cx);
            }
            Ok(false) => {
                self.status = Status {
                    tone: Tone::Info,
                    message: "连线点位置未改变".into(),
                };
                cx.notify();
            }
            Err(message) => self.port_edit_error(format!("无法移动连线点 · {message}"), cx),
        }
    }

    fn auto_port_link_ids(&self, key: &ports::PortKey, endpoint: &ports::Endpoint) -> Vec<String> {
        let Some(session) = self.session.as_ref() else {
            return Vec::new();
        };
        let file = &session.registry().file;
        let owner = key.frame.owner();
        file.links
            .iter()
            .filter(|link| {
                let belongs = if endpoint.paper {
                    matches!(
                        (&owner, &link.region_id),
                        (FrameOwner::Region { id }, Some(region_id)) if id == region_id
                    )
                } else {
                    owner.matches_code(&link.code)
                };
                belongs
                    && ports::link_port_key(file, link, endpoint.paper).frame == key.frame
                    && ports::link_port_key(file, link, endpoint.paper)
                        .port
                        .is_none()
                    && self.wire_access(&link.id) != commands::RedirectAccess::Blocked
            })
            .map(|link| link.id.clone())
            .collect()
    }

    fn promote_and_move_auto_port(
        &mut self,
        endpoint: &ports::Endpoint,
        key: &ports::PortKey,
        side: FrameSide,
        offset_milli: u16,
        cx: &mut Context<Self>,
    ) {
        let link_ids = self.auto_port_link_ids(key, endpoint);
        let frame_endpoint = if endpoint.paper {
            FrameEndpoint::Region(endpoint.id.clone())
        } else {
            FrameEndpoint::Code(endpoint.id.clone())
        };
        let outcome = {
            let session = self.session.as_mut().expect("checked session");
            let before_revision = session.state().registry_revision;
            session
                .place_frame_port_and_bind(frame_endpoint, side, offset_milli, &link_ids)
                .map(|(state, port)| (state.registry_revision != before_revision, port))
                .map_err(|error| error.to_string())
        };
        match outcome {
            Ok((changed, port)) => {
                self.select_custom_port(Some(ports::CustomPortSelection {
                    key: ports::PortKey::custom(key.frame.clone(), port.id.clone()),
                    endpoint: endpoint.clone(),
                }));
                self.status = Status {
                    tone: if changed { Tone::Success } else { Tone::Info },
                    message: if changed {
                        "已移动连线点 · 可撤销"
                    } else {
                        "连线点位置未改变"
                    }
                    .into(),
                };
                self.sync_port_edit(cx);
            }
            Err(message) => self.port_edit_error(format!("无法移动连线点 · {message}"), cx),
        }
    }

    pub(super) fn remove_custom_port(
        &mut self,
        selection: &ports::CustomPortSelection,
        cx: &mut Context<Self>,
    ) {
        if let Some(message) = self.port_edit_blocked("删除连线点") {
            self.port_edit_error(message, cx);
            return;
        }
        let Some(port_id) = selection.key.port.clone() else {
            return;
        };
        let endpoint = endpoint_for(selection);
        let outcome = {
            let session = self.session.as_mut().expect("checked session");
            session
                .remove_frame_port(endpoint, &port_id)
                .map(|_| ())
                .map_err(|error| error.to_string())
        };
        match outcome {
            Ok(()) => {
                self.select_custom_port(None);
                self.status = Status {
                    tone: Tone::Success,
                    message: "已删除连线点 · 可撤销".into(),
                };
                self.sync_port_edit(cx);
            }
            Err(message) => self.port_edit_error(format!("无法删除连线点 · {message}"), cx),
        }
    }

    pub(super) fn set_link_port_binding(
        &mut self,
        link_id: &str,
        paper_port: Option<String>,
        code_port: Option<String>,
        success: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        if let Some(message) = self.port_edit_blocked("更改连线点绑定") {
            self.port_edit_error(message, cx);
            return false;
        }
        if self.wire_access(link_id) == commands::RedirectAccess::Blocked {
            self.port_edit_error(
                "无法更改连线点绑定 · 请检查草稿、参数配对或研究断点".into(),
                cx,
            );
            return false;
        }
        let current = self
            .session
            .as_ref()
            .map(|session| binding_for(&session.registry().file, link_id))
            .unwrap_or((None, None));
        if current == (paper_port.clone(), code_port.clone()) {
            self.status = Status {
                tone: Tone::Info,
                message: "连线已使用所选连线点".into(),
            };
            cx.notify();
            return false;
        }
        let outcome = {
            let session = self.session.as_mut().expect("checked session");
            session
                .set_port_binding(link_id, paper_port, code_port)
                .map(|_| ())
                .map_err(|error| error.to_string())
        };
        match outcome {
            Ok(()) => {
                self.status = Status {
                    tone: Tone::Success,
                    message: success.into(),
                };
                self.sync_port_edit(cx);
                true
            }
            Err(message) => {
                self.port_edit_error(format!("无法更改连线点绑定 · {message}"), cx);
                false
            }
        }
    }

    pub(super) fn rewire_to_port(
        &mut self,
        selection: &ports::CustomPortSelection,
        cx: &mut Context<Self>,
    ) {
        let link_id = if let Some(id) = self.selected_link.clone() {
            id
        } else {
            let bound = self.port_bound_links(selection);
            match bound.len() {
                1 => bound[0].clone(),
                0 => {
                    self.port_edit_error("无法改接 · 请先选择一条连线".into(), cx);
                    return;
                }
                _ => {
                    self.port_edit_error(
                        "无法改接 · 此点绑定多条关联，请先选择一条连线".into(),
                        cx,
                    );
                    return;
                }
            }
        };
        let Some(link) = self.session.as_ref().and_then(|session| {
            session
                .registry()
                .file
                .links
                .iter()
                .find(|link| link.id == link_id)
                .cloned()
        }) else {
            self.port_edit_error("无法改接 · 当前连线已不存在".into(), cx);
            return;
        };
        let same_frame = {
            let session = self.session.as_ref().expect("checked session");
            ports::link_port_key(&session.registry().file, &link, selection.key.paper()).frame
                == selection.key.frame
        };
        if same_frame {
            let current = self
                .session
                .as_ref()
                .map(|session| binding_for(&session.registry().file, &link_id))
                .unwrap_or((None, None));
            let (paper_port, code_port) = if selection.key.paper() {
                (selection.key.port.clone(), current.1)
            } else {
                (current.0, selection.key.port.clone())
            };
            self.set_link_port_binding(
                &link_id,
                paper_port,
                code_port,
                "已改接连线点 · 可撤销",
                cx,
            );
            return;
        }
        if self.wire_access(&link_id) != commands::RedirectAccess::Editable {
            self.port_edit_error("无法改接 · 请检查草稿、参数配对或研究断点".into(), cx);
            return;
        }
        self.rewire_endpoint(&link_id, &selection.endpoint, &selection.key, cx);
    }

    pub(super) fn restore_port_auto(
        &mut self,
        selection: &ports::CustomPortSelection,
        cx: &mut Context<Self>,
    ) {
        let Some(port_id) = selection.key.port.clone() else {
            return;
        };
        let paper = selection.key.paper();
        let (bound, selected) = self
            .session
            .as_ref()
            .map(|session| {
                let file = &session.registry().file;
                let bound: Vec<String> = file
                    .port_bindings
                    .iter()
                    .filter(|binding| {
                        if paper {
                            binding.paper_port.as_deref() == Some(port_id.as_str())
                        } else {
                            binding.code_port.as_deref() == Some(port_id.as_str())
                        }
                    })
                    .map(|binding| binding.link_id.clone())
                    .collect();
                let selected = self.selected_link.as_ref().and_then(|id| {
                    let link = file.links.iter().find(|link| &link.id == id)?;
                    let key = ports::link_port_key(file, link, paper);
                    (key.frame == selection.key.frame && key.port == selection.key.port)
                        .then(|| id.clone())
                });
                (bound, selected)
            })
            .unwrap_or_default();
        let link_id = if let Some(id) = selected {
            id
        } else if let Some(id) = self.selected_link.clone() {
            if bound.contains(&id) {
                id
            } else if bound.len() == 1 {
                bound[0].clone()
            } else {
                self.port_edit_error(
                    "无法恢复自动 · 当前连线不在该框，请先选择使用此点的连线".into(),
                    cx,
                );
                return;
            }
        } else if bound.len() == 1 {
            bound[0].clone()
        } else if bound.is_empty() {
            self.status = Status {
                tone: Tone::Info,
                message: "此连线点尚未绑定关联".into(),
            };
            cx.notify();
            return;
        } else {
            self.port_edit_error(
                "无法恢复自动 · 此点绑定多条关联，请先选择一条连线".into(),
                cx,
            );
            return;
        };
        let current = self
            .session
            .as_ref()
            .map(|session| binding_for(&session.registry().file, &link_id))
            .unwrap_or((None, None));
        let (paper_port, code_port) = if paper {
            (None, current.1)
        } else {
            (current.0, None)
        };
        self.set_link_port_binding(
            &link_id,
            paper_port,
            code_port,
            "已恢复自动连线点 · 可撤销",
            cx,
        );
    }

    pub(super) fn start_custom_port_connect(
        &mut self,
        selection: ports::CustomPortSelection,
        stamp: actions::Stamp,
        cx: &mut Context<Self>,
    ) {
        if let Some(message) = self.port_edit_blocked("从此连线") {
            self.port_edit_error(message, cx);
            return;
        }
        if !stamp.port_current(self, selection.endpoint.paper) {
            self.port_edit_error("无法从此连线 · 当前状态已变化".into(), cx);
            return;
        }
        let Some(pair) = &mut self.reading_pair else {
            return;
        };
        pair.anchors.blocks.operation =
            Some(commands::Operation::PortConnect(selection.clone(), stamp));
        self.status = Status {
            tone: Tone::Info,
            message: "点对侧框或圆点建立关联 · Esc 取消".into(),
        };
        cx.notify();
    }

    pub(super) fn pending_port_connect(&self) -> Option<&ports::CustomPortSelection> {
        match self
            .reading_pair
            .as_ref()?
            .anchors
            .blocks
            .operation
            .as_ref()?
        {
            commands::Operation::PortConnect(selection, _) => Some(selection),
            _ => None,
        }
    }

    pub(super) fn finish_custom_port_connect(
        &mut self,
        source: &ports::CustomPortSelection,
        target: &ports::CustomPortSelection,
        cx: &mut Context<Self>,
    ) {
        let Some((saved, stamp)) = self
            .reading_pair
            .as_ref()
            .and_then(|pair| pair.anchors.blocks.operation.as_ref())
            .and_then(|operation| match operation {
                commands::Operation::PortConnect(selection, stamp) if selection == source => {
                    Some((selection.clone(), stamp.clone()))
                }
                _ => None,
            })
        else {
            return;
        };
        let valid = stamp.port_current(self, saved.endpoint.paper);
        if let Some(pair) = &mut self.reading_pair {
            pair.anchors.blocks.operation = None;
        }
        if !valid {
            self.port_edit_error("无法完成连线 · 状态已变化，请重新选择连线点".into(), cx);
            return;
        }
        if saved.endpoint.paper == target.endpoint.paper {
            if saved.endpoint.paper
                && saved.endpoint.id != target.endpoint.id
                && saved.key.port.is_some()
                && target.key.port.is_some()
            {
                self.select_custom_port(Some(saved.clone()));
                self.connect_frame_link(
                    &saved.endpoint,
                    saved.key.port.clone(),
                    &target.endpoint,
                    target.key.port.clone(),
                    cx,
                );
                return;
            }
            self.port_edit_error("无法完成连线 · 请选择对侧的框或圆点".into(), cx);
            return;
        }
        if let Some(message) = self.port_edit_blocked("完成连线") {
            self.port_edit_error(message, cx);
            return;
        }
        let Some(file) = self
            .session
            .as_ref()
            .map(|session| &session.registry().file)
        else {
            return;
        };
        if saved
            .key
            .port
            .as_ref()
            .is_some_and(|id| file.frame_port(&saved.key.frame.owner(), id).is_none())
        {
            self.port_edit_error("无法完成连线 · 起点连线点已不存在".into(), cx);
            return;
        }
        if target
            .key
            .port
            .as_ref()
            .is_some_and(|id| file.frame_port(&target.key.frame.owner(), id).is_none())
        {
            self.port_edit_error("无法完成连线 · 目标连线点已不存在".into(), cx);
            return;
        }
        let (paper_id, code_id, paper_port, code_port) = if saved.endpoint.paper {
            (
                saved.endpoint.id.clone(),
                target.endpoint.id.clone(),
                saved.key.port.clone(),
                target.key.port.clone(),
            )
        } else {
            (
                target.endpoint.id.clone(),
                saved.endpoint.id.clone(),
                target.key.port.clone(),
                saved.key.port.clone(),
            )
        };
        self.select_custom_port(Some(saved.clone()));
        self.start_block_change(
            commit::Action::Connect(
                &paper_id,
                &code_id,
                source.endpoint.paper,
                None,
                paper_port,
                code_port,
            ),
            cx,
        );
    }
}
