//! Local connection instructions. Never modify any client configuration.
use super::*;
use heron_mcp::display_path;
use std::path::Path;

const PAIR: &str = "请在当前会话调用 Heron 的 heron_pair_desktop 一次，把返回的原始 JSON 单独放入代码块，保留全部字段。保持这个 MCP 会话，等我在 Heron 确认连接。";

fn client_config(binary: &Path, project: &Path, profile: &Path, codex: bool) -> String {
    let command = display_path(binary);
    let args = serde_json::json!([
        "--project",
        display_path(project),
        "--data-dir",
        display_path(profile)
    ]);
    if codex {
        format!(
            "[mcp_servers.heron]\ncommand = {}\nargs = {args}\n",
            serde_json::json!(command)
        )
    } else {
        serde_json::to_string_pretty(
            &serde_json::json!({"mcpServers":{"heron":{"command":command,"args":args}}}),
        )
        .expect("JSON values")
    }
}

impl HeronApp {
    pub(super) fn mcp_copy_text(&mut self, text: String, status: &str, cx: &mut Context<Self>) {
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
        self.mcp_ui.status = Some(status.to_string());
        self.mcp_ui.error = None;
        cx.notify();
    }

    fn copy_mcp_setup(&mut self, codex: bool, cx: &mut Context<Self>) {
        let Some(session) = self.session.as_ref() else {
            return;
        };
        let binary = std::env::current_exe().ok().map(|exe| {
            exe.with_file_name(if cfg!(windows) {
                "heron-mcp.exe"
            } else {
                "heron-mcp"
            })
        });
        let Some(binary) = binary.filter(|path| path.is_file()) else {
            self.mcp_ui.error =
                Some("未在 Heron 同一目录找到 heron-mcp，请使用包含两个程序的完整包。".into());
            cx.notify();
            return;
        };
        self.mcp_copy_text(
            client_config(&binary, session.root(), session.data_dir(), codex),
            if codex {
                "已复制当前项目配置。合入 Codex 的 config.toml 后重新连接。"
            } else {
                "已复制当前项目配置。将 heron 合入客户端的 mcpServers 后重新连接。"
            },
            cx,
        );
    }

    pub(super) fn render_mcp_setup(&self, cx: &mut Context<Self>) -> AnyElement {
        let enabled = self.mcp_connection_allowed() && !self.mcp_ui.busy;
        mcp_section("mcp-setup")
            .border_t_0()
            .pt_0()
            .child(ask::section_title("客户端配置").debug_selector(|| "mcp-summary".to_string()))
            .child(ask::caption(
                "1. 把下面的配置贴进你自己的 AI 客户端（Codex、Claude 等支持 MCP 的客户端）。2. 在该客户端里调用 heron_pair_desktop，把返回的 JSON 粘到「会话配对」。",
            ))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(action_button(
                        "复制 Codex 配置",
                        "mcp-copy-toml",
                        ButtonKind::Secondary,
                        enabled,
                        |app, cx| app.copy_mcp_setup(true, cx),
                        cx,
                    ))
                    .child(action_button(
                        "复制 JSON 配置",
                        "mcp-copy-json",
                        ButtonKind::Secondary,
                        enabled,
                        |app, cx| app.copy_mcp_setup(false, cx),
                        cx,
                    )),
            )
            .child(ask::caption(
                "客户端可只读访问未静音的标注、论文和关联源码。分享选区和检索其他源码需另行确认。",
            ))
            .into_any_element()
    }

    pub(super) fn copy_mcp_pairing(&mut self, cx: &mut Context<Self>) {
        self.mcp_copy_text(PAIR.into(), "已复制配对指令，请粘贴到外部 AI 会话。", cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn configuration_names_the_actual_workspace_and_data_paths_and_never_allows_writes() {
        let paths = [
            Path::new(r"C:\My tools\heron-mcp.exe"),
            Path::new(r"C:\论文\my project"),
            Path::new(r"C:\data\profile"),
        ];
        let json = client_config(paths[0], paths[1], paths[2], false);
        let config: serde_json::Value = serde_json::from_str(&json).unwrap();
        let args = &config["mcpServers"]["heron"]["args"];
        assert_eq!(args[1], display_path(paths[1]));
        assert_eq!(args[3], display_path(paths[2]));
        assert_eq!(args.as_array().unwrap().len(), 4);
        let toml = client_config(paths[0], paths[1], paths[2], true);
        assert!(toml.starts_with("[mcp_servers.heron]\ncommand = "));
        assert!(toml.contains(&format!("args = {args}")));
        assert!(!toml.contains("--allow-write"));
    }
}
