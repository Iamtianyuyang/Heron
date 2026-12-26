//! Window-level actions shared by the reading desk and the project views.
use super::*;
use design::controls;

mod workspace;
pub(super) use workspace::{rail, toolbar, Workspace};

const MARK: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M8 3H4v18h4m8-18h4v18h-4M7 9c6 0 4 6 10 6"/><circle cx="7" cy="9" r="1.2"/><circle cx="17" cy="15" r="1.2"/></svg>"#;
const SEARCH: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 20 20" fill="none" stroke="black" stroke-width="1.7" stroke-linecap="round"><circle cx="8.3" cy="8.3" r="5.7"/><path d="m12.6 12.6 4.6 4.6"/></svg>"#;
const CHEVRON: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="black" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="m4 6 4 4 4-4"/></svg>"#;

pub(super) struct ShellMenu {
    previous: FocusHandle,
    focus: FocusHandle,
    selection: Option<usize>,
}

#[derive(Clone, Copy)]
enum FileAction {
    Project,
    QuickOpen,
    Import,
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
            Self::Import => ("导入 YAML…", "btn-import", ""),
            Self::Export => ("导出 YAML…", "btn-export", ""),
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
                    .gap(px(tokens::GRID))
                    .flex_none()
                    .child(
                        gpui::svg()
                            .data(MARK)
                            .size(px(22.))
                            .text_color(rgb(tokens::ACCENT)),
                    )
                    .child(
                        div()
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_size(px(tokens::TITLE))
                            .child("Heron"),
                    ),
            )
            .child(chrome::primary_nav(
                self.center_view,
                self.session.is_some(),
                cx,
            ))
            .when_some(
                project.filter(|p| !p.eq_ignore_ascii_case("heron")),
                |bar, name| {
                    bar.child(
                        div()
                            .id("project-name")
                            .min_w(px(0.))
                            .max_w(px(if compact { 112. } else { 240. }))
                            .truncate()
                            .text_size(px(tokens::CAPTION))
                            .text_color(rgb(tokens::MUTED))
                            .child(name.strip_prefix("Heron · ").unwrap_or(&name).to_owned())
                            .tooltip(move |_, cx| {
                                cx.new(|_| sidebar::NavigationTip(name.clone())).into()
                            }),
                    )
                },
            )
            .child(if self.custom_title_bar() {
                chrome::drag_region("window-drag")
            } else {
                div().flex_1().min_w(px(0.)).h_full().into_any_element()
            })
            .when(self.session.is_some(), |row| {
                row.child(self.project_actions(cx))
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

    pub(super) fn project_actions(&self, cx: &mut Context<Self>) -> AnyElement {
        let mcp = self.mcp_ui.open;
        let open = self.shell_menu_open();
        let search = action_frame("搜索项目内容", "btn-search")
            .child(
                gpui::svg()
                    .data(SEARCH)
                    .size(px(16.))
                    .text_color(rgb(tokens::MUTED)),
            )
            .child("搜索");
        let dock = action_frame(if mcp { "收起 MCP" } else { "打开 MCP" }, "btn-mcp")
            .aria_expanded(mcp)
            .when(mcp, |b| {
                b.bg(rgb(tokens::ACCENT_SOFT))
                    .text_color(rgb(tokens::ACCENT))
            })
            .child("MCP");
        let files = action_frame("文件/项目", "btn-shell-more")
            .aria_expanded(open)
            .bg(rgb(if open {
                tokens::ACCENT_SOFT
            } else {
                tokens::SIDEBAR
            }))
            .when(open, |b| b.text_color(rgb(tokens::ACCENT)))
            .child("文件/项目")
            .child(gpui::svg().data(CHEVRON).size(px(12.)));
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

    fn run_file_action(&mut self, action: FileAction, window: &mut Window, cx: &mut Context<Self>) {
        self.close_shell_menu(window, cx);
        match action {
            FileAction::Project => self.open_project_action(cx),
            FileAction::QuickOpen => self.search_from_bar(SearchMode::QuickOpen, window, cx),
            FileAction::Import => self.import_action(cx),
            FileAction::Export => self.export_action(cx),
            FileAction::Reload => self.reload_action(cx),
        }
    }

    fn file_actions(&self) -> &'static [FileAction] {
        use FileAction::*;
        if self.session.is_none() {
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
                    .rounded(px(tokens::CONTROL_RADIUS))
                    .text_size(px(tokens::BODY))
                    .text_color(rgb(tokens::TEXT))
                    .when(active, |r| {
                        r.bg(rgb(tokens::ACCENT_SOFT))
                            .text_color(rgb(tokens::ACCENT))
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
        div().debug_selector(|| "welcome".into()).flex_1().min_h(px(0.)).flex().items_center()
            .justify_center().bg(rgb(tokens::PANEL)).child(
                div().w(px(440.)).flex().flex_col().items_start().gap(px(tokens::SECTION_GAP))
                    .child(gpui::svg().data(MARK).size(px(tokens::BAR)).text_color(rgb(tokens::ACCENT)))
                    .child(div().font_weight(gpui::FontWeight::SEMIBOLD).text_size(px(tokens::TITLE)).child("对照论文和代码"))
                    .child(div().text_size(px(tokens::BODY)).text_color(rgb(tokens::MUTED)).line_height(px(22.))
                        .child("打开项目文件夹，选中论文段落和对应的代码，再把两处连起来。下次打开项目时，可以沿着连线回到原文。"))
                    .when_some(self.open_error.clone().filter(|error| *error != self.status.message), |column, error| column.child(
                        div().id("welcome-error").debug_selector(|| "welcome-error".into()).w_full().max_h(px(120.)).overflow_y_scroll()
                            .text_color(rgb(tokens::DANGER)).text_size(px(tokens::BODY)).child(error)))
                    .child(div().mt(px(tokens::GRID)).child(start)),
            ).into_any_element()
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
        let recovery = match &self.document {
            Some(doc)
                if doc.is_pdf
                    && (self.reading_pair.is_none()
                        || self.hidden_pair_pane() != Some(heron_app::CollapsedPane::Paper)) =>
            {
                doc.error.as_deref()
            }
            _ if self.external_change_path().is_some() => self.editor_error.as_deref(),
            _ => None,
        };
        status.filter(|message| Some(*message) != recovery)
    }

    pub(super) fn render_status_bar(&self, cx: &mut Context<Self>) -> AnyElement {
        let warning = status_warning_badge(self.warnings.len(), self.skipped_records);
        let message = self.status_bar_message().map(str::to_owned);
        let tone = self.status.tone.color();
        div()
            .debug_selector(|| "status-bar".into())
            .flex_none()
            .h(px(tokens::STATUS_BAR))
            .w_full()
            .px(px(tokens::SECTION_GAP))
            .flex()
            .items_center()
            .gap(px(tokens::SECTION_GAP))
            .bg(rgb(tokens::SIDEBAR))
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
                            row.child(
                                div()
                                    .id("project-counts")
                                    .child(format!(
                                        "{} 个区域   ·   {} 处关联",
                                        file.regions.len(),
                                        file.links.len()
                                    ))
                                    .tooltip(move |_, cx| {
                                        cx.new(|_| sidebar::NavigationTip(detail.clone())).into()
                                    }),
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
