//! `mcp.rs` 拆出的通道连接与事件部分。

use super::super::HeronApp;
use super::*;
impl HeronApp {
    pub(crate) fn mcp_send_command(&mut self, command: McpCommand, cx: &mut Context<Self>) -> bool {
        if let Some(worker) = self.mcp_ui.worker.as_ref() {
            if worker.commands.send(command).is_ok() {
                return true;
            }
        }
        if let Some(worker) = self.mcp_ui.worker.take() {
            worker.stop();
        }
        self.mcp_clear_connection();
        self.mcp_ui.error = Some("MCP 连接已关闭，请重新配对。".to_string());
        cx.notify();
        false
    }

    pub(crate) fn mcp_identify(&mut self, cx: &mut Context<Self>) {
        if self.mcp_ui.busy {
            return;
        }
        let Some(root) = self
            .session
            .as_ref()
            .map(|session| session.root().to_path_buf())
        else {
            self.mcp_ui.error = Some("请先打开项目，再连接 MCP 客户端。".to_string());
            cx.notify();
            return;
        };
        let receipt = self.mcp_ui.receipt.trim().to_string();
        if receipt.is_empty() {
            return;
        }
        if receipt.len() > 4096 {
            self.mcp_ui.error =
                Some("配对凭据过长，请粘贴 heron_pair_desktop 的完整 JSON。".to_string());
            cx.notify();
            return;
        }
        self.mcp_ui.operation = self.mcp_ui.operation.wrapping_add(1);
        let operation = self.mcp_ui.operation;
        let generation = self.mcp_generation;
        self.mcp_ui.busy = true;
        self.mcp_ui.checked = None;
        self.mcp_ui.checked_receipt.clear();
        self.mcp_ui.error = None;
        self.mcp_ui.status = None;
        cx.notify();
        let receipt_for_check = receipt.clone();
        let task = cx
            .background_executor()
            .spawn(async move { inspect_pairing(&root, &receipt_for_check) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |app, cx| {
                if app.mcp_generation != generation || app.mcp_ui.operation != operation {
                    return;
                }
                app.mcp_ui.busy = false;
                match result {
                    Ok(pairing) => {
                        let peer = pairing.peer();
                        let offer_expires = pairing.offer_expires();
                        app.mcp_ui.checked = Some(McpPeerView {
                            fingerprint: peer.fingerprint.clone(),
                            project: peer.project.clone(),
                            session: peer.session.clone(),
                            persistent: peer.persistent,
                            label: String::new(),
                            offer_expires,
                        });
                        app.mcp_ui.checked_receipt = receipt.clone();
                        // 卡片上的“剩余时间”需要自己走：没有别的状态变化时，
                        // 不刷新就会一直停在核对那一刻的秒数。
                        if offer_expires > now_ms() {
                            let generation = app.mcp_generation;
                            let operation = app.mcp_ui.operation;
                            cx.spawn(async move |this, cx| loop {
                                cx.background_executor().timer(Duration::from_secs(1)).await;
                                let keep_going = this
                                    .update(cx, |app, cx| {
                                        if app.mcp_generation != generation
                                            || app.mcp_ui.operation != operation
                                        {
                                            return false;
                                        }
                                        let Some(peer) = app.mcp_ui.checked.as_ref() else {
                                            return false;
                                        };
                                        cx.notify();
                                        peer.offer_expires > now_ms()
                                    })
                                    .unwrap_or(false);
                                if !keep_going {
                                    break;
                                }
                            })
                            .detach();
                        }
                    }
                    Err(error) => {
                        app.mcp_ui.error = Some(mcp_error_message(&error));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn mcp_connect(&mut self, cx: &mut Context<Self>) {
        if self.mcp_ui.busy || self.mcp_ui.worker.is_some() {
            return;
        }
        if !self.mcp_connection_allowed() {
            self.mcp_ui.busy = false;
            self.mcp_ui.status = None;
            self.mcp_ui.error = Some("已在设置中停用 MCP 外部连接。".to_string());
            cx.notify();
            return;
        }
        let Some(root) = self
            .session
            .as_ref()
            .map(|session| session.root().to_path_buf())
        else {
            self.mcp_ui.error = Some("请先打开项目，再连接 MCP 客户端。".to_string());
            cx.notify();
            return;
        };
        let receipt = self.mcp_ui.receipt.trim().to_string();
        if self.mcp_ui.checked.is_none()
            || receipt.is_empty()
            || self.mcp_ui.checked_receipt != receipt
        {
            self.mcp_ui.checked = None;
            self.mcp_ui.error = Some("请先重新核对当前配对凭据。".to_string());
            cx.notify();
            return;
        }
        let name = if self.mcp_ui.name.trim().is_empty() {
            "外部 AI".to_owned()
        } else {
            self.mcp_ui.name.trim().to_string()
        };
        if name.chars().count() > 60 {
            self.mcp_ui.error = Some("连接名称不能超过 60 个字符。".to_string());
            cx.notify();
            return;
        }
        self.mcp_ui.operation = self.mcp_ui.operation.wrapping_add(1);
        let operation = self.mcp_ui.operation;
        let generation = self.mcp_generation;
        self.mcp_ui.busy = true;
        self.mcp_ui.error = None;
        self.mcp_ui.status = Some("正在确认客户端签名…".to_string());
        cx.notify();
        let task = cx
            .background_executor()
            .spawn(async move { DesktopChannel::connect(&root, &receipt) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |app, cx| {
                let stale = app.mcp_generation != generation || app.mcp_ui.operation != operation;
                if stale {
                    if let Ok(mut channel) = result {
                        if channel.connected() && !channel.ended() {
                            let _ = channel.disconnect();
                        }
                    }
                    return;
                }
                match result {
                    Ok(channel) => {
                        app.mcp_install_channel(channel, name, operation, cx);
                    }
                    Err(error) => {
                        app.mcp_ui.busy = false;
                        app.mcp_ui.status = None;
                        app.mcp_ui.error = Some(mcp_error_message(&error));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn mcp_cancel_check(&mut self, cx: &mut Context<Self>) {
        self.mcp_ui.operation = self.mcp_ui.operation.wrapping_add(1);
        self.mcp_ui.busy = false;
        self.mcp_ui.checked = None;
        self.mcp_ui.checked_receipt.clear();
        self.mcp_ui.error = None;
        self.mcp_ui.status = None;
        cx.notify();
    }

    pub(crate) fn mcp_disconnect(&mut self, cx: &mut Context<Self>) {
        if self.mcp_ui.busy {
            return;
        }
        self.mcp_ui.confirm_disconnect = false;
        if self.mcp_ui.worker.is_none() {
            self.mcp_clear_connection();
            self.mcp_ui.status = Some("已断开资料连接。".to_string());
            cx.notify();
            return;
        }
        self.mcp_ui.busy = true;
        self.mcp_ui.error = None;
        self.mcp_ui.status = Some("正在断开资料连接…".to_string());
        self.mcp_send_command(McpCommand::Disconnect, cx);
        cx.notify();
    }

    pub(crate) fn mcp_request_disconnect(&mut self, cx: &mut Context<Self>) {
        if self.mcp_ui.busy {
            return;
        }
        self.mcp_ui.confirm_disconnect = true;
        self.mcp_ui.status = Some(
            "断开后外部 AI 会失去本项目的只读访问；需要重新配对才能继续。确认断开？".to_string(),
        );
        cx.notify();
    }

    pub(crate) fn mcp_cancel_disconnect(&mut self, cx: &mut Context<Self>) {
        self.mcp_ui.confirm_disconnect = false;
        self.mcp_ui.status = Some("已保留当前连接。".to_string());
        cx.notify();
    }

    pub(crate) fn mcp_toggle_material(&mut self, id: String, cx: &mut Context<Self>) {
        let Some(choices) = self.mcp_ui.choices.as_ref() else {
            return;
        };
        if !choices.rows.iter().any(|row| row.id == id) {
            return;
        }
        if self.mcp_ui.selected.contains(&id) {
            self.mcp_ui.selected.remove(&id);
        } else if self.mcp_ui.selected.len() < 8 {
            self.mcp_ui.selected.insert(id);
        }
        cx.notify();
    }

    pub(crate) fn mcp_review(&mut self, cx: &mut Context<Self>) {
        if self.mcp_ui.busy {
            return;
        }
        if self
            .mcp_ui
            .request
            .as_ref()
            .is_some_and(|request| request.method == "current_selection")
        {
            self.mcp_resample_selection(cx);
            return;
        }
        let Some(request) = self
            .mcp_ui
            .request
            .as_ref()
            .filter(|request| request.expires > now_ms())
            .cloned()
        else {
            self.mcp_ui.request = None;
            self.mcp_ui.choices = None;
            self.mcp_ui.selected.clear();
            self.mcp_ui.error = Some("资料请求已过期，请等待客户端重新发起。".to_string());
            cx.notify();
            return;
        };
        if let Some(region_id) = &request.region_id {
            let valid = self.session.as_ref().is_some_and(|session| {
                session.registry().file.regions.iter().any(|region| {
                    region.id == *region_id && !region.muted && region.review == Review::Confirmed
                })
            });
            if !valid {
                self.mcp_ui.error = Some("请求未对应当前项目的已确认区域。".to_string());
                cx.notify();
                return;
            }
            self.mcp_ui.choices = Some(McpChoicesView {
                dictionary: true,
                rows: Vec::new(),
            });
            self.mcp_ui.selected.clear();
            self.mcp_ui.status =
                Some("当前项目尚未导入词典释义；不会发送未确认的符号内容。".to_string());
            self.mcp_ui.error = None;
            cx.notify();
            return;
        }
        let rows = self.mcp_lookup_materials(&request);
        self.mcp_ui.choices = Some(McpChoicesView {
            dictionary: false,
            rows,
        });
        self.mcp_ui.selected.clear();
        self.mcp_ui.error = None;
        cx.notify();
    }

    pub(crate) fn mcp_lookup_materials(&self, request: &McpRequestView) -> Vec<McpMaterialView> {
        let Some(session) = self.session.as_ref() else {
            return Vec::new();
        };
        let visible = session
            .registry()
            .file
            .regions
            .iter()
            .filter(|region| mcp_region_material(region).is_some())
            .collect::<Vec<_>>();
        let words = request
            .text
            .split_whitespace()
            .map(|word| word.to_lowercase())
            .collect::<Vec<_>>();
        if words.is_empty() {
            return Vec::new();
        }
        let direct = visible
            .iter()
            .copied()
            .filter(|region| {
                let value = format!("{}\n{}", region.label, region.summary).to_lowercase();
                words.iter().all(|word| value.contains(word))
            })
            .collect::<Vec<_>>();
        let ordered = if request.method == "related" {
            let direct_ids = direct
                .iter()
                .map(|region| region.id.clone())
                .collect::<HashSet<_>>();
            let mut neighbor_ids = HashSet::new();
            for region in &visible {
                let Some(parent_id) = region.parent_id.as_ref() else {
                    continue;
                };
                if direct_ids.contains(&region.id) {
                    neighbor_ids.insert(parent_id.clone());
                }
                if direct_ids.contains(parent_id) {
                    neighbor_ids.insert(region.id.clone());
                }
            }
            let neighbors = visible
                .iter()
                .copied()
                .filter(|region| {
                    neighbor_ids.contains(&region.id) && !direct_ids.contains(&region.id)
                })
                .collect::<Vec<_>>();
            neighbors.into_iter().chain(direct).collect::<Vec<_>>()
        } else {
            direct
        };
        ordered
            .into_iter()
            .filter_map(mcp_region_material)
            .collect()
    }

    pub(crate) fn mcp_requested_snapshot(&self) -> Result<CurrentSelectionSnapshot, String> {
        let request = self.mcp_ui.request.as_ref().ok_or("请求已结束。")?;
        if request.intent.is_some() {
            self.analysis_selection_snapshot(request.include_selected)
        } else {
            self.current_selection_snapshot(request.include_selected)
        }
    }

    /// Re-read the selection for the review card without sending anything.
    pub(crate) fn mcp_sample_selection(&mut self) {
        let intent = self.mcp_ui.request.as_ref().and_then(|r| r.intent);
        self.mcp_ui.selection = Some(match self.mcp_requested_snapshot() {
            Ok(snapshot) => SelectionPreview {
                encoded: (match intent {
                    Some(intent) if !snapshot.empty => {
                        SelectionTask::check_input(intent, &snapshot)
                    }
                    _ => Ok(()),
                })
                .and_then(|_| encode_selection_material(&snapshot)),
                dragging: self.selection_is_dragging(),
                snapshot: Some(snapshot),
            },
            Err(reason) => SelectionPreview {
                snapshot: None,
                dragging: self.selection_is_dragging(),
                encoded: Err(reason),
            },
        });
    }

    /// A drag still in progress is not a selection the user has finished.
    pub(crate) fn selection_is_dragging(&self) -> bool {
        self.editor_selecting
            || self
                .reading_pair
                .as_ref()
                .and_then(|pair| pair.draft_snapshot())
                .is_some_and(|draft| draft.dragging)
    }

    pub(crate) fn mcp_resample_selection(&mut self, cx: &mut Context<Self>) {
        if self.mcp_ui.busy {
            return;
        }
        self.mcp_sample_selection();
        self.mcp_ui.error = None;
        cx.notify();
    }

    pub(crate) fn mcp_share_selection(&mut self, cx: &mut Context<Self>) {
        if self.mcp_ui.busy {
            return;
        }
        let Some(request) = self
            .mcp_ui
            .request
            .as_ref()
            .filter(|request| {
                request.method == "current_selection"
                    && request.expires > now_ms()
                    && !self.selection_is_dragging()
            })
            .cloned()
        else {
            self.mcp_ui.error = Some(
                if self.selection_is_dragging() {
                    "松开鼠标、结束框选后再分享。"
                } else {
                    "框选请求已过期，请等待客户端重新发起。"
                }
                .to_string(),
            );
            cx.notify();
            return;
        };
        let same = self.mcp_ui.selection.as_ref().is_some_and(|preview| {
            !preview.dragging
                && preview.snapshot.as_ref().is_some_and(|frozen| {
                    !frozen.empty
                        && self.mcp_requested_snapshot().is_ok_and(|mut current| {
                            current.captured_at = frozen.captured_at;
                            current == *frozen
                        })
                })
        });
        if !same {
            self.mcp_sample_selection();
            self.mcp_ui.error = Some("选区或文件已变化，尚未发送。请核对新内容后再分享。".into());
            cx.notify();
            return;
        }
        let encoded = match self.mcp_ui.selection.as_ref() {
            Some(preview) => preview.encoded.clone(),
            None => Err("请先重新读取当前框选。".to_string()),
        };
        let (title, text) = match encoded {
            Ok(encoded) => encoded,
            Err(reason) => {
                self.mcp_ui.error = Some(reason);
                cx.notify();
                return;
            }
        };
        if text.len() > 65_536 {
            self.mcp_ui.error = Some("本次框选超过 64 KiB，请缩小框选范围。".to_string());
            cx.notify();
            return;
        }
        if let Some(intent) = request.intent {
            if self.mcp_ui.task.is_some() || !self.mcp_connection_allowed() {
                return;
            }
            let Some(frozen) = self
                .mcp_ui
                .selection
                .as_ref()
                .and_then(|p| p.snapshot.clone())
            else {
                return;
            };
            match SelectionTask::new(intent, frozen) {
                Ok(mut job) => {
                    job.id = request.id;
                    self.mcp_ui.busy = true;
                    self.mcp_ui.error = None;
                    self.mcp_send_command(
                        McpCommand::Dispatch(Box::new(job), Some(DesktopMaterial { title, text })),
                        cx,
                    );
                }
                Err(error) => self.mcp_ui.error = Some(error),
            }
            cx.notify();
            return;
        }
        let message = format!("已分享当前框选：{title}");
        self.mcp_ui.busy = true;
        self.mcp_ui.error = None;
        self.mcp_ui.status = Some("正在发送当前框选…".to_string());
        self.mcp_send_command(
            McpCommand::Share {
                request_id: request.id,
                rows: vec![DesktopMaterial { title, text }],
                message,
            },
            cx,
        );
        cx.notify();
    }

    pub(crate) fn mcp_share_selected(&mut self, cx: &mut Context<Self>) {
        if self.mcp_ui.busy {
            return;
        }
        let Some(request) = self
            .mcp_ui
            .request
            .as_ref()
            .filter(|request| request.expires > now_ms())
            .cloned()
        else {
            self.mcp_ui.error = Some("资料请求已过期，请等待客户端重新发起。".to_string());
            cx.notify();
            return;
        };
        let Some(choices) = self.mcp_ui.choices.as_ref() else {
            self.mcp_ui.error = Some("请先在本机查看候选资料。".to_string());
            cx.notify();
            return;
        };
        if request.region_id.is_some() || choices.dictionary {
            self.mcp_ui.error = Some("符号释义必须逐项确认，当前没有可发送的释义。".to_string());
            cx.notify();
            return;
        }
        let rows = choices
            .rows
            .iter()
            .filter(|row| self.mcp_ui.selected.contains(&row.id))
            .cloned()
            .collect::<Vec<_>>();
        if rows.is_empty() || rows.len() > 8 {
            self.mcp_ui.error = Some("请选择 1 到 8 张卡片。".to_string());
            cx.notify();
            return;
        }
        let materials = rows
            .iter()
            .map(|row| DesktopMaterial {
                title: row.title.clone(),
                text: row.text.clone(),
            })
            .collect::<Vec<_>>();
        if serde_json::to_vec(&materials)
            .map(|bytes| bytes.len())
            .unwrap_or(usize::MAX)
            > 65_536
        {
            self.mcp_ui.error = Some("本次分享超过 64 KiB，请减少所选卡片。".to_string());
            cx.notify();
            return;
        }
        let message = format!("已向当前连接提供 {} 张卡片。", materials.len());
        self.mcp_ui.busy = true;
        self.mcp_ui.error = None;
        self.mcp_ui.status = Some("正在发送已确认的卡片…".to_string());
        self.mcp_send_command(
            McpCommand::Share {
                request_id: request.id,
                rows: materials,
                message,
            },
            cx,
        );
        cx.notify();
    }

    pub(crate) fn mcp_decline(&mut self, cx: &mut Context<Self>) {
        if self.mcp_ui.busy {
            return;
        }
        let Some(request) = self
            .mcp_ui
            .request
            .as_ref()
            .filter(|request| request.expires > now_ms())
            .cloned()
        else {
            self.mcp_ui.request = None;
            self.mcp_ui.choices = None;
            self.mcp_ui.selected.clear();
            self.mcp_ui.status = Some("本次未分享资料。".to_string());
            cx.notify();
            return;
        };
        self.mcp_ui.busy = true;
        self.mcp_ui.error = None;
        self.mcp_ui.status = Some("正在拒绝资料请求…".to_string());
        self.mcp_send_command(
            McpCommand::Decline {
                request_id: request.id,
            },
            cx,
        );
        cx.notify();
    }

    pub(crate) fn mcp_revoke_grant(&mut self, cx: &mut Context<Self>) {
        self.mcp_ui.grant = None;
        self.mcp_ui.status = Some("目录授权已撤销，恢复逐次确认。".to_string());
        cx.notify();
    }
}
