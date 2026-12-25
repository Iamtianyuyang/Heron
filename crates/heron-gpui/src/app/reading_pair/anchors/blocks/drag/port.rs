use super::super::overlay::Wire;
use super::*;

pub(super) struct Source {
    pub(super) endpoint: Endpoint,
    pub(super) key: ports::PortKey,
    pub(super) side: Option<Side>,
    stamp: actions::Stamp,
    preview: RefCell<Option<commands::PreviewAccess>>,
}

impl Source {
    pub(super) fn capture(
        app: &HeronApp,
        key: ports::PortKey,
        endpoint: &Endpoint,
        side: Option<Side>,
    ) -> Option<Self> {
        Some(Self {
            endpoint: endpoint.clone(),
            key,
            side,
            stamp: actions::Stamp::port(app, endpoint.paper)?,
            preview: RefCell::default(),
        })
    }

    fn current(&self, app: &HeronApp) -> bool {
        actions::Stamp::port(app, self.endpoint.paper).as_ref() == Some(&self.stamp)
    }
}

pub(super) enum DropAction<'a> {
    Connect,
    Disconnect(&'a str),
    /// 拒绝：给理由、不动那条线、不弹确认框。
    Blocked(&'static str),
}

impl DropAction<'_> {
    pub(super) fn hint(&self) -> &'static str {
        match self {
            Self::Connect => "松开连接 · Esc 取消",
            Self::Disconnect(_) => "松开即断开 · 保留两端的块 · Esc 取消",
            Self::Blocked(reason) => reason,
        }
    }

    pub(super) fn verb(&self) -> &'static str {
        match self {
            Self::Connect => "松开连接",
            Self::Disconnect(_) => "松开断开",
            Self::Blocked(_) => "无法断开",
        }
    }

    pub(super) fn refusal(&self) -> Option<&'static str> {
        match self {
            Self::Blocked(reason) => Some(reason),
            _ => None,
        }
    }
}

impl Overlay {
    pub(super) fn port_move_hint(
        &self,
        _app: &HeronApp,
        position: Point<Pixels>,
    ) -> Option<&'static str> {
        let drag = _app.wire_drag()?;
        let Origin::Port(source) = &drag.origin else {
            return None;
        };
        let index = self.find_port(&source.key)?;
        self.ports[index]
            .bounds
            .dilate(ports::port_move_band())
            .contains(&position)
            .then_some("松开移动连线点 · Esc 取消")
    }

    /// 落点与既有连线是不是同一条：按端点身份比，不按端口索引比。
    ///
    /// 同区（框↔框）用排序后的 region id 对；跨区用「框 + 归一化代码锚点」，
    /// 落点是同一个块的另一个端口也算同一条线。
    fn matches_target(&self, app: &HeronApp, wire: &Wire, paper: usize, code: usize) -> bool {
        let wire_paper = &self.ports[wire.paper].endpoint;
        let wire_code = &self.ports[wire.code].endpoint;
        let target_paper = &self.ports[paper].endpoint;
        let target_code = &self.ports[code].endpoint;
        if self.is_frame_link(wire) && target_paper.paper && target_code.paper {
            let mut existing = [wire_paper.id.as_str(), wire_code.id.as_str()];
            existing.sort_unstable();
            let mut wanted = [target_paper.id.as_str(), target_code.id.as_str()];
            wanted.sort_unstable();
            return existing == wanted;
        }
        if wire_paper.id != target_paper.id || wire_paper.paper != target_paper.paper {
            return false;
        }
        if wire_code.id == target_code.id {
            return true;
        }
        let (Some(existing), Some(wanted)) = (
            app.endpoint_code_anchor(&wire_code.id),
            app.endpoint_code_anchor(&target_code.id),
        ) else {
            return false;
        };
        commands::same_code_anchor(existing, wanted)
    }

    pub(super) fn port_action(
        &self,
        app: &HeronApp,
        (paper, code): (usize, usize),
    ) -> DropAction<'_> {
        let mut matches: Vec<&Wire> = self
            .wires
            .iter()
            .filter(|wire| self.matches_target(app, wire, paper, code))
            .collect();
        // 同一对端点存了多条时不给选择框：断最旧的那条（S3 规格 C）。
        // 有创建时间就比时间；没有打戳的按文件里的写入顺序（稳定排序保留原序）。
        matches.sort_by(|left, right| {
            match (
                app.wire_created_at(&left.id),
                app.wire_created_at(&right.id),
            ) {
                (Some(left), Some(right)) if !left.is_empty() && !right.is_empty() => {
                    left.cmp(right)
                }
                _ => std::cmp::Ordering::Equal,
            }
        });
        let Some(&wire) = matches.first() else {
            return DropAction::Connect;
        };
        if self.is_frame_link(wire) {
            return DropAction::Disconnect(&wire.id);
        }
        let access = match app.wire_drag().map(|drag| &drag.origin) {
            Some(Origin::Port(source)) => app.preview_port_access(&wire.id, &source.preview),
            _ => app.wire_access(&wire.id),
        };
        match access {
            commands::RedirectAccess::Editable => DropAction::Disconnect(&wire.id),
            commands::RedirectAccess::SelectOnly => DropAction::Blocked(WIRE_CONTENT_REFUSAL),
            commands::RedirectAccess::Blocked => DropAction::Blocked("此关联受保护，无法断开"),
        }
    }

    pub(super) fn finish_port_drag(
        &self,
        app: &mut HeronApp,
        drag: &WireDrag,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<HeronApp>,
    ) {
        let Origin::Port(source) = &drag.origin else {
            return;
        };
        if !source.current(app) {
            return;
        }
        let endpoint = &source.endpoint;
        if !drag.moved(position) && !drag.crossed_threshold {
            if source.key.port.is_some() {
                let Some(index) = self.find_port(&source.key) else {
                    return;
                };
                if let Some(selection) = self.port_selection(index) {
                    app.show_custom_port_actions(&selection, position, true, cx);
                }
                return;
            }
            if let Some(side) = source.side {
                if self
                    .alternative_at(position, window)
                    .is_some_and(|(index, hit)| {
                        side == hit && self.ports[index].endpoint == *endpoint
                    })
                {
                    app.desk.paper_exits.insert(endpoint.id.clone(), side);
                    cx.notify();
                }
            } else {
                app.activate_block_port(&endpoint.id, endpoint.paper, position, false, cx);
            }
            return;
        }
        let Some((paper, code)) = self.target(drag, position) else {
            if drag.moved(position) {
                if let Some(index) = self.find_port(&source.key) {
                    let bounds = self.ports[index].bounds;
                    if bounds.dilate(ports::port_move_band()).contains(&position) {
                        if let Some((side, offset)) = ports::snap_frame_port(bounds, position) {
                            app.move_custom_port(&source.endpoint, &source.key, side, offset, cx);
                            return;
                        }
                    }
                }
            }
            self.refuse_port_move(app, source, position);
            return;
        };
        match self.port_action(app, (paper, code)) {
            DropAction::Connect => {
                let paper_key = self.key(paper);
                let code_key = self.key(code);
                if self.ports[paper].endpoint.paper && self.ports[code].endpoint.paper {
                    app.connect_frame_link(
                        &self.ports[paper].endpoint,
                        paper_key.port,
                        &self.ports[code].endpoint,
                        code_key.port,
                        cx,
                    );
                    return;
                }
                app.start_block_change(
                    commit::Action::Connect(
                        &self.ports[paper].endpoint.id,
                        &self.ports[code].endpoint.id,
                        endpoint.paper,
                        source.side,
                        paper_key.port,
                        code_key.port,
                    ),
                    cx,
                );
            }
            DropAction::Disconnect(id) => {
                let frame_link = self
                    .wires
                    .iter()
                    .any(|wire| wire.id == id && self.is_frame_link(wire));
                if frame_link {
                    app.remove_frame_link_action(id, cx);
                    return;
                }
                if !app.locate_drag_wire(id, cx) {
                    app.status = Status {
                        tone: Tone::Warn,
                        message: "无法断开 · 请检查草稿、参数配对或研究断点".into(),
                    };
                    return;
                }
                app.choose_wire_command(false, window, cx);
            }
            action @ DropAction::Blocked(_) => {
                app.status = Status {
                    tone: Tone::Warn,
                    message: action.hint().into(),
                };
            }
        }
    }

    fn refuse_port_move(&self, app: &mut HeronApp, _source: &Source, _position: Point<Pixels>) {
        app.status = Status {
            tone: Tone::PaperCancelled,
            message: "已取消移动 · 连线点保持原位".into(),
        };
    }
}
