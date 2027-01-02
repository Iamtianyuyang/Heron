//! Window-level actions shared by the reading desk and the project views.
use super::*;
use design::{controls, icons::Icon};

mod workspace;
pub(super) use workspace::{
    rail, rail_heading, rail_item, rail_stop, start_view, toolbar, RailCursor, Workspace,
};

fn brand_mark() -> Arc<gpui::Image> {
    static MARK: std::sync::OnceLock<Arc<gpui::Image>> = std::sync::OnceLock::new();
    MARK.get_or_init(|| {
        Arc::new(gpui::Image::from_bytes(
            gpui::ImageFormat::Png,
            include_bytes!("../../../../assets/brand/icons/logo-64.png").to_vec(),
        ))
    })
    .clone()
}

pub(super) struct ShellMenu {
    previous: FocusHandle,
    focus: FocusHandle,
    selection: Option<usize>,
    import_target: Option<(u64, u64)>,
}

#[derive(Clone, Copy)]
enum FileAction {
    Project,
    QuickOpen,
    Import,
    CancelImport,
    ConfirmImport,
    Export,
    Reload,
}

impl FileAction {
    const ITEMS: [Self; 5] = [
        Self::Project,
        Self::QuickOpen,
        Self::Import,
        Self::Export,
        Self::Reload,
    ];
    fn label(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Project => ("打开项目…", "btn-open-project", ""),
            Self::QuickOpen => ("快速打开文件…", "btn-quick-open", "Ctrl+P"),
            Self::Import => ("从 YAML 导入关联…", "btn-import", ""),
            Self::Export => ("导出关联到 YAML", "btn-export", ""),
            Self::CancelImport => ("取消", "btn-cancel-import", "Esc"),
            Self::ConfirmImport => ("确认替换", "btn-confirm-import", ""),
            Self::Reload => ("刷新", "btn-reload", ""),
        }
    }
}

fn action_frame(label: &'static str, id: &'static str) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .debug_selector(move || id.to_owned())
        .role(gpui::Role::Button)
        .aria_label(label)
        .flex_none()
        .h(px(7. * tokens::GRID))
        .flex()
        .items_center()
        .justify_center()
        .px(px(2. * tokens::GRID))
        .gap(px(tokens::GRID))
        .text_size(px(tokens::BODY))
        .text_color(rgb(tokens::TEXT))
        .whitespace_nowrap()
        .rounded(px(tokens::CONTROL_RADIUS))
        .on_mouse_down(gpui::MouseButton::Left, |_, window, _| {
            window.prevent_default()
        })
}

fn action(
    frame: gpui::Stateful<gpui::Div>,
    callback: impl Fn(&mut HeronApp, &mut Window, &mut Context<HeronApp>) + 'static,
    cx: &mut Context<HeronApp>,
) -> AnyElement {
    controls::press_button(
        frame
            .cursor_pointer()
            .hover(|s| s.bg(rgba(tokens::HOVER_RGBA))),
        cx.listener(move |app, _, window, cx| callback(app, window, cx)),
    )
    .into_any_element()
}

impl HeronApp {
    pub(super) fn render_top_bar(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let width = window.viewport_size().width;
        let project = self
            .research_project_title()
            .strip_prefix("Heron · ")
            .map(str::to_owned)
            .or_else(|| {
                self.session
                    .as_ref()?
                    .root()
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
            });
        let compact = width < px(1120.);
        let tools = self.center_view == CenterView::Document
            && self.session.is_some()
            && self.document.is_some()
            && !self.canvas.active;
        div()
            .debug_selector(|| "shell-top-bar".into())
            .flex()
            .items_center()
            .w_full()
            .flex_none()
            .h(px(tokens::TOPBAR_HEIGHT))
            .pl(px(tokens::PAGE_PAD))
            .pr(px(2. * tokens::GRID))
            .bg(rgb(tokens::PANEL))
            .border_b_1()
            .border_color(rgba(tokens::BORDER_RGBA))
            .whitespace_nowrap()
            .gap(px(2. * tokens::GRID))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .pr(px(if compact { 4. } else { 12. }))
                    .flex_none()
                    .child(gpui::img(brand_mark()).size(px(24.)).flex_none())
                    .child(
                        div()
                            .font_weight(if tools {
                                gpui::FontWeight::MEDIUM
                            } else {
                                gpui::FontWeight::SEMIBOLD
                            })
                            .text_size(px(if tools {
                                self.nav_font
                            } else {
                                self.nav_font + 2.
                            }))
                            .when(tools, |el| el.text_color(rgb(tokens::MUTED)))
                            .child("Heron"),
                    ),
            )
            .when(self.session.is_none(), |bar| {
                bar.child(chrome::primary_nav(self.center_view, false, compact, cx))
            })
            .when_some(
                project.filter(|p| !p.eq_ignore_ascii_case("heron")),
                |bar, name| {
                    bar.child(
                        div()
                            .id("project-name")
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .min_w(px(0.))
                            .max_w(px(if compact { 112. } else { 240. }))
                            .text_size(px(self.nav_font))
                            .text_color(rgb(if tools { tokens::MUTED } else { TEXT }))
                            .when(!compact, |el| {
                                el.child(
                                    div()
                                        .flex_none()
                                        .w(px(1.))
                                        .h(px(16.))
                                        .mr(px(8.))
                                        .bg(rgb(tokens::LINE)),
                                )
                                .child(Icon::Project.draw(17., tokens::MUTED))
                            })
                            .child(
                                div().min_w(px(0.)).truncate().child(
                                    name.strip_prefix("Heron · ").unwrap_or(&name).to_owned(),
                                ),
                            )
                            .tooltip(move |_, cx| {
                                cx.new(|_| sidebar::NavigationTip(name.clone())).into()
                            }),
                    )
                },
            )
            .when(tools, |bar| {
                bar.when(!compact, |bar| {
                    bar.child(
                        div()
                            .flex_none()
                            .w(px(1.))
                            .h(px(14.))
                            .mx(px(tokens::GRID))
                            .bg(rgb(tokens::LINE)),
                    )
                })
                .child(self.tex_tools(cx))
            })
            .child(if self.custom_title_bar() {
                chrome::drag_region("window-drag")
            } else {
                div().flex_1().min_w(px(0.)).h_full().into_any_element()
            })
            .when(self.session.is_some(), |row| {
                row.child(chrome::primary_nav(self.center_view, true, compact, cx))
                    .child(self.project_actions(compact, cx))
            })
            .when(
                self.session.is_none() && self.center_view == CenterView::Settings,
                |row| {
                    row.child(action(
                        action_frame("打开项目", "btn-open-project").child("打开项目…"),
                        |app, _, cx| app.open_project_action(cx),
                        cx,
                    ))
                },
            )
            .when(self.custom_title_bar(), |row| {
                row.child(chrome::window_controls())
            })
            .into_any_element()
    }

    pub(super) fn history_actions(&self, cx: &mut Context<Self>) -> AnyElement {
        div()
            .flex()
            .items_center()
            .flex_none()
            .child(action(
                action_frame("撤销", "btn-undo").child("撤销"),
                Self::undo_toolbar,
                cx,
            ))
            .child(action(
                action_frame("重做", "btn-redo").child("重做"),
                Self::redo_toolbar,
                cx,
            ))
            .into_any_element()
    }

    fn project_actions(&self, compact: bool, cx: &mut Context<Self>) -> AnyElement {
        let mcp = self.mcp_ui.open;
        let open = self.shell_menu_open();
        let search = action_frame("搜索项目内容", "btn-search")
            .text_color(rgb(tokens::MUTED))
            .text_size(px(self.nav_font))
            .gap(px(2. * tokens::GRID))
            .child(Icon::Search.draw((self.nav_font + 4.).clamp(16., 18.), tokens::MUTED))
            .child("搜索")
            .when(!compact, |el| {
                el.min_w(px(140.))
                    .bg(rgb(tokens::BG))
                    .border_1()
                    .border_color(rgba(tokens::BORDER_RGBA))
                    .child(
                        div()
                            .ml_auto()
                            .flex()
                            .items_center()
                            .gap(px(tokens::GRID))
                            .child(div().flex_none().w(px(1.)).h(px(12.)).bg(rgb(tokens::LINE)))
                            .child(
                                div()
                                    .text_size(px((self.nav_font - 1.).max(11.)))
                                    .text_color(rgb(tokens::MUTED))
                                    .child("Ctrl K"),
                            ),
                    )
            });
        let waiting = self.mcp_ui.waiting_for_review();
        let dock = action_frame(if mcp { "收起问 AI" } else { "问 AI · MCP" }, "btn-mcp")
            .text_color(rgb(tokens::TEXT))
            .font_weight(gpui::FontWeight::MEDIUM)
            .aria_expanded(mcp)
            .when(mcp, |b| {
                b.bg(rgb(tokens::ACCENT_SOFT))
                    .text_color(rgb(tokens::ACCENT))
            })
            .when(!compact, |el| {
                el.child(Icon::Network.draw(
                    (self.nav_font + 4.).clamp(16., 18.),
                    if mcp { tokens::ACCENT } else { tokens::MUTED },
                ))
            })
            .text_size(px(self.nav_font))
            .child("问 AI")
            .when(!mcp && waiting, |el| {
                el.child(div().size(px(6.)).rounded_full().bg(rgb(tokens::ACCENT)))
            });
        let files = action_frame("文件/项目", "btn-shell-more")
            .text_color(rgb(tokens::MUTED))
            .aria_expanded(open)
            .when(open, |b| {
                b.bg(rgb(tokens::ACCENT_SOFT))
                    .text_color(rgb(tokens::ACCENT))
            })
            .text_size(px(self.nav_font))
            .child("更多")
            .child(Icon::Chevron.draw(14., tokens::MUTED));
        div()
            .debug_selector(|| "shell-actions".into())
            .flex()
            .items_center()
            .flex_none()
            .gap(px(tokens::GRID))
            .child(action(
                search,
                |app, window, cx| app.search_from_bar(SearchMode::Content, window, cx),
                cx,
            ))
            .child(action(
                dock,
                |app, window, cx| {
                    if app.guard_navigation_composition(window, cx) {
                        return;
                    }
                    let return_focus = app.mcp_focus.is_focused(window);
                    app.toggle_mcp_dock(cx);
                    if return_focus && !app.mcp_ui.open {
                        window.focus(&app.root_focus, cx);
                    }
                },
                cx,
            ))
            .child(action(files, Self::toggle_shell_menu, cx))
            .into_any_element()
    }

    pub(super) fn shell_menu_open(&self) -> bool {
        self.shell_menu.is_some()
    }

    fn toggle_shell_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.shell_menu_open() {
            self.close_shell_menu(window, cx);
            return;
        }
        if self.guard_navigation_composition(window, cx)
            || self.panel_gesture_active()
            || self.guard_paper_note("打开文件菜单", cx)
        {
            return;
        }
        let menu = ShellMenu {
            previous: window
                .focused(cx)
                .unwrap_or_else(|| self.root_focus.clone()),
            focus: cx.focus_handle(),
            selection: None,
            import_target: None,
        };
        window.focus(&menu.focus, cx);
        self.shell_menu = Some(menu);
        cx.notify();
    }

    fn close_shell_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(menu) = self.shell_menu.take() {
            window.focus(&menu.previous, cx);
            cx.notify();
        }
    }

    fn yaml_import_target(&self) -> Option<(u64, u64)> {
        let session = self.session.as_ref()?;
        Some((session.generation(), session.state().registry_revision))
    }

    fn run_file_action(&mut self, action: FileAction, window: &mut Window, cx: &mut Context<Self>) {
        let pending = self.shell_menu.as_ref().and_then(|menu| menu.import_target);
        if matches!(action, FileAction::Import) && !self.guard_yaml_import(cx) {
            let target = self.yaml_import_target();
            if let (Some(menu), Some(target)) = (self.shell_menu.as_mut(), target) {
                menu.import_target = Some(target);
                menu.selection = Some(0);
                cx.notify();
                return;
            }
        }
        self.close_shell_menu(window, cx);
        match action {
            FileAction::Project => self.open_project_action(cx),
            FileAction::QuickOpen => self.search_from_bar(SearchMode::QuickOpen, window, cx),
            FileAction::Import | FileAction::CancelImport => {}
            FileAction::ConfirmImport => {
                if pending.is_some() && self.yaml_import_target() == pending {
                    self.import_action(cx);
                } else {
                    self.status = Status {
                        tone: Tone::Warn,
                        message: "项目或关联已变化，已取消导入。请重新核对。".into(),
                    };
                    cx.notify();
                }
            }
            FileAction::Export => self.export_action(cx),
            FileAction::Reload => self.reload_action(cx),
        }
    }

    fn file_actions(&self) -> &'static [FileAction] {
        use FileAction::*;
        if self
            .shell_menu
            .as_ref()
            .is_some_and(|menu| menu.import_target.is_some())
        {
            &[CancelImport, ConfirmImport]
        } else if self.session.is_none() {
            &[Project]
        } else if self.center_view == CenterView::Document
            && (self.uses_desk_bar() || self.document.is_none())
        {
            // The filename or the empty document surface already opens Quick Open.
            &[Project, Import, Export, Reload]
        } else {
            &FileAction::ITEMS
        }
    }

    pub(super) fn on_shell_menu_key(
        &mut self,
        event: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let actions = self.file_actions();
        let count = actions.len();
        let Some(menu) = &mut self.shell_menu else {
            return;
        };
        cx.stop_propagation();
        let key = event.keystroke.key.as_str();
        let current = menu.selection.filter(|i| *i < count);
        match key {
            "escape" => self.close_shell_menu(window, cx),
            "enter" | "space" if !event.is_held => {
                if let Some(i) = current {
                    self.run_file_action(actions[i], window, cx);
                }
            }
            "up" | "down" | "home" | "end" | "tab" => {
                let backwards = key == "up" || (key == "tab" && event.keystroke.modifiers.shift);
                menu.selection = Some(match key {
                    "home" => 0,
                    "end" => count - 1,
                    _ if backwards => current.map_or(count - 1, |i| (i + count - 1) % count),
                    _ => current.map_or(0, |i| (i + 1) % count),
                });
                cx.notify();
            }
            _ => {}
        }
    }

    pub(super) fn render_shell_menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let menu = self.shell_menu.as_ref()?;
        let right = 2. * tokens::GRID
            + if self.custom_title_bar() {
                chrome::CONTROLS_WIDTH
            } else {
                0.
            };
        let mut panel = tokens::overlay()
            .id("shell-file-menu")
            .debug_selector(|| "shell-file-menu".into())
            .absolute()
            .top(px(tokens::TOPBAR_HEIGHT))
            .right(px(right))
            .w(px(tokens::SIDEBAR_WIDTH))
            .p(px(tokens::GRID))
            .occlude()
            .flex()
            .flex_col()
            .on_click(|_, _, cx| cx.stop_propagation());
        if menu.import_target.is_some() {
            panel = panel.w(px(tokens::INSPECTOR_WIDTH)).child(
                div()
                    .p(px(2. * tokens::GRID))
                    .flex()
                    .flex_col()
                    .gap(px(tokens::GRID))
                    .text_color(rgb(tokens::TEXT))
                    .text_size(px(tokens::BODY))
                    .child(
                        div()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child("替换本机保存的关联？"),
                    )
                    .child(div().text_color(rgb(tokens::MUTED)).child(
                        "导入 theory/links.yaml 将覆盖当前项目的区域、代码块和关联，并清空撤销与重做记录。",
                    )),
            );
        }
        for (index, &item) in self.file_actions().iter().enumerate() {
            let (label, id, key) = item.label();
            let active = menu.selection == Some(index);
            if matches!(item, FileAction::Import | FileAction::Reload) {
                panel = panel.child(
                    div()
                        .h(px(1.))
                        .mx(px(2. * tokens::GRID))
                        .my(px(tokens::GRID))
                        .bg(rgba(tokens::BORDER_RGBA)),
                );
            }
            panel = panel.child(
                div()
                    .id(id)
                    .debug_selector(move || id.to_owned())
                    .role(gpui::Role::Button)
                    .aria_label(label)
                    .aria_selected(active)
                    .w_full()
                    .h(px(tokens::ROW))
                    .px(px(2. * tokens::GRID))
                    .flex()
                    .items_center()
                    .justify_between()
                    .rounded(px(tokens::GRID))
                    .text_size(px(tokens::BODY))
                    .text_color(rgb(tokens::TEXT))
                    .when(active, |r| {
                        r.bg(rgb(tokens::NAV_SELECTED))
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(rgb(tokens::ACCENT))
                    })
                    .when(matches!(item, FileAction::ConfirmImport), |r| {
                        r.text_color(rgb(tokens::DANGER))
                            .when(active, |r| r.bg(rgb(tokens::DANGER_SOFT)))
                    })
                    .cursor_pointer()
                    .hover(|s| s.bg(rgba(tokens::HOVER_RGBA)))
                    .on_click(cx.listener(move |app, _, window, cx| {
                        cx.stop_propagation();
                        app.run_file_action(item, window, cx);
                    }))
                    .child(label)
                    .when(!key.is_empty(), |r| {
                        r.child(
                            div()
                                .text_size(px(tokens::CAPTION))
                                .text_color(rgb(tokens::MUTED))
                                .child(key),
                        )
                    }),
            );
        }
        Some(
            div()
                .id("shell-file-mask")
                .track_focus(&menu.focus)
                .absolute()
                .top(px(0.))
                .left(px(0.))
                .size_full()
                .occlude()
                .on_click(cx.listener(|app, _, window, cx| {
                    cx.stop_propagation();
                    app.close_shell_menu(window, cx);
                }))
                .child(panel)
                .into_any_element(),
        )
    }

    pub(super) fn render_welcome(&self, cx: &mut Context<Self>) -> AnyElement {
        let start = controls::press_button(
            div()
                .id("welcome-open")
                .debug_selector(|| "welcome-open".into())
                .role(gpui::Role::Button)
                .aria_label("打开项目")
                .flex()
                .items_center()
                .justify_center()
                .h(px(tokens::ROW))
                .px(px(tokens::PAGE_PAD))
                .bg(rgb(tokens::ACCENT))
                .text_color(rgb(tokens::PANEL))
                .text_size(px(tokens::BODY))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .rounded(px(tokens::CONTROL_RADIUS))
                .cursor_pointer()
                .hover(|s| s.bg(rgb(tokens::ACCENT_HOVER)))
                .on_mouse_down(gpui::MouseButton::Left, |_, window, _| {
                    window.prevent_default()
                })
                .child("打开项目…"),
            cx.listener(|app, _, _, cx| app.open_project_action(cx)),
        )
        .on_accent();
        start_view(
            "welcome",
            gpui::img(brand_mark()).size(px(48.)),
            "对照论文和代码",
            "打开项目文件夹，框选论文段落和对应的代码，拖动圆点连接两处。下次打开时，可以直接回到对应位置。",
        )
        .when_some(self.open_error.clone().filter(|error| *error != self.status.message), |column, error| {
            column.child(div().id("welcome-error").debug_selector(|| "welcome-error".into())
                .max_w(px(440.)).max_h(px(120.)).overflow_y_scroll()
                .text_color(rgb(tokens::DANGER)).text_size(px(tokens::BODY)).child(error))
        })
        .child(div().mt(px(tokens::GRID)).child(start))
        .into_any_element()
    }

    pub(super) fn status_bar_message(&self) -> Option<&str> {
        let status = Some(self.status.message.as_str());
        if self.status.tone != Tone::Error
            || self.session.is_none()
            || self.center_view != CenterView::Document
            || self.canvas.active
        {
            return status;
        }
        // A visible editor already explains its own conflict and offers
        // recovery. If the source is collapsed the status must remain visible.
        if self.hidden_pair_pane() != Some(heron_app::CollapsedPane::Source)
            && self.external_change_path().is_some()
            && status == self.editor_error.as_deref()
        {
            return None;
        }
        let recovery = match &self.document {
            Some(doc)
                if doc.is_pdf
                    && (self.reading_pair.is_none()
                        || self.hidden_pair_pane() != Some(heron_app::CollapsedPane::Paper)) =>
            {
                doc.error.as_deref()
            }
            _ => None,
        };
        status.filter(|message| Some(*message) != recovery)
    }

    pub(super) fn render_status_bar(&self, cx: &mut Context<Self>) -> AnyElement {
        let warning = status_warning_badge(self.warnings.len(), self.skipped_records);
        let message = self.status_bar_message().map(str::to_owned);
        let tone = if self.status.tone == Tone::Success {
            MUTED
        } else {
            self.status.tone.color()
        };
        div()
            .debug_selector(|| "status-bar".into())
            .flex_none()
            .h(px(tokens::STATUS_BAR))
            .w_full()
            .px(px(tokens::SECTION_GAP))
            .flex()
            .items_center()
            .gap(px(tokens::SECTION_GAP))
            .bg(rgb(tokens::PANEL))
            .border_t_1()
            .border_color(rgba(tokens::BORDER_RGBA))
            .text_size(px(tokens::CAPTION))
            .font_features(self.numerals.features())
            .text_color(rgb(tokens::MUTED))
            .child(
                div()
                    .id("status-message")
                    .debug_selector(|| "status-message".into())
                    .flex_1()
                    .min_w(px(0.))
                    .truncate()
                    .text_color(rgb(tone))
                    .when_some(message, |host, message| {
                        host.child(message.clone()).tooltip(move |_, cx| {
                            cx.new(|_| sidebar::NavigationTip(message.clone())).into()
                        })
                    }),
            )
            .children(self.source_recovery_status(cx))
            .child(
                div()
                    .debug_selector(|| "status-summary".into())
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(2. * tokens::GRID))
                    .when_some(
                        self.session
                            .as_ref()
                            .filter(|_| self.center_view == CenterView::Document),
                        |row, session| {
                            let file = &session.registry().file;
                            let detail = format!(
                                "本地数据库 · SQLite · rev {}",
                                session.state().registry_revision
                            );
                            let counts = format!(
                                "项目 {} 个原文块 · {} 处关联",
                                file.regions.len(),
                                file.links.len()
                            );
                            row.child(
                                div()
                                    .id("project-counts")
                                    .flex()
                                    .items_center()
                                    .gap(px(2. * tokens::GRID))
                                    .aria_label(counts)
                                    .tooltip(move |_, cx| {
                                        cx.new(|_| sidebar::NavigationTip(detail.clone())).into()
                                    })
                                    .child(
                                        div()
                                            .debug_selector(|| "status-regions".into())
                                            .text_color(rgb(tokens::MUTED))
                                            .child(format!("项目 {} 个原文块", file.regions.len())),
                                    )
                                    .child(
                                        div()
                                            .flex_none()
                                            .w(px(1.))
                                            .h(px(10.))
                                            .bg(rgb(tokens::LINE)),
                                    )
                                    .child(
                                        div()
                                            .debug_selector(|| "status-links".into())
                                            .font_weight(gpui::FontWeight::MEDIUM)
                                            .text_color(rgb(tokens::MUTED))
                                            .child(format!("{} 处关联", file.links.len())),
                                    ),
                            )
                        },
                    )
                    .when(!warning.is_empty(), |row| {
                        row.child(
                            div()
                                .debug_selector(|| "status-warning".into())
                                .text_color(rgb(tokens::WARN))
                                .child(warning),
                        )
                    }),
            )
            .into_any_element()
    }
}
