//! Detect coding-agent CLIs installed on this machine.
//!
//! Detection follows Magpie's `Agent.Detected`/`proc.FindTool` approach: a
//! built-in registry, a search on PATH, then the folders user tools install
//! into, which a desktop process started before the install may not have on
//! its PATH. A config folder alone is not evidence: Heron must launch the
//! command.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

struct KnownAgent {
    id: &'static str,
    name: &'static str,
    command: &'static str,
}

const KNOWN_AGENTS: &[KnownAgent] = &[
    KnownAgent {
        id: "claude",
        name: "Claude Code",
        command: "claude",
    },
    KnownAgent {
        id: "codex",
        name: "Codex",
        command: "codex",
    },
    KnownAgent {
        id: "gemini",
        name: "Gemini CLI",
        command: "gemini",
    },
    KnownAgent {
        id: "qwen",
        name: "Qwen Code",
        command: "qwen",
    },
    KnownAgent {
        id: "kimi",
        name: "Kimi Code",
        command: "kimi",
    },
    KnownAgent {
        id: "opencode",
        name: "OpenCode",
        command: "opencode",
    },
    KnownAgent {
        id: "pi",
        name: "Pi",
        command: "pi",
    },
    KnownAgent {
        id: "crush",
        name: "Crush",
        command: "crush",
    },
    KnownAgent {
        id: "cursor",
        name: "Cursor CLI",
        command: "cursor-agent",
    },
    KnownAgent {
        id: "copilot",
        name: "Copilot CLI",
        command: "copilot",
    },
    KnownAgent {
        id: "goose",
        name: "Goose",
        command: "goose",
    },
    KnownAgent {
        id: "cline",
        name: "Cline",
        command: "cline",
    },
    KnownAgent {
        id: "droid",
        name: "Droid",
        command: "droid",
    },
    KnownAgent {
        id: "codebuddy",
        name: "CodeBuddy",
        command: "codebuddy",
    },
    KnownAgent {
        id: "agy",
        name: "Antigravity CLI",
        command: "agy",
    },
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalAgent {
    pub id: String,
    pub name: String,
    pub command: String,
    pub path: String,
}

pub fn detect_local_agents(force: bool) -> Vec<LocalAgent> {
    if !scan_enabled(force) {
        return Vec::new();
    }
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|path| std::env::split_paths(&path).collect())
        .unwrap_or_default();
    dirs.extend(user_bin_dirs());
    detect_with(&dirs, &ide_extension_roots())
}

fn scan_enabled(force: bool) -> bool {
    // Release builds must not assume a developer's installed tools; scanning is
    // a development convenience, an explicit operator action, or an opt-in env.
    force || cfg!(debug_assertions) || std::env::var_os("HERON_AGENT_SCAN").is_some()
}

fn detect_with(dirs: &[PathBuf], ide_roots: &[PathBuf]) -> Vec<LocalAgent> {
    KNOWN_AGENTS
        .iter()
        .filter_map(|agent| {
            let path = dirs
                .iter()
                .find_map(|dir| find_command(dir, agent.command))
                .or_else(|| {
                    (agent.id == "claude")
                        .then(|| find_claude_extension_in(ide_roots))
                        .flatten()
                })?;
            Some(LocalAgent {
                id: agent.id.to_string(),
                name: agent.name.to_string(),
                command: agent.command.to_string(),
                path: path.display().to_string(),
            })
        })
        .collect()
}

fn ide_extension_roots() -> Vec<PathBuf> {
    let Some(home) =
        std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from)
    else {
        return Vec::new();
    };
    [".vscode", ".vscode-insiders", ".cursor", ".windsurf"]
        .iter()
        .map(|name| home.join(name).join("extensions"))
        .collect()
}

fn find_claude_extension_in(roots: &[PathBuf]) -> Option<PathBuf> {
    let binary = if cfg!(windows) {
        "claude.exe"
    } else {
        "claude"
    };
    let mut found = Vec::new();
    for root in roots {
        let Ok(entries) = fs::read_dir(root) else {
            continue;
        };
        for entry in entries.flatten() {
            if !entry
                .file_name()
                .to_string_lossy()
                .starts_with("anthropic.claude-code-")
            {
                continue;
            }
            let path = entry
                .path()
                .join("resources")
                .join("native-binary")
                .join(binary);
            if path.is_file() {
                let modified = entry
                    .metadata()
                    .and_then(|metadata| metadata.modified())
                    .unwrap_or(SystemTime::UNIX_EPOCH);
                found.push((modified, path));
            }
        }
    }
    found
        .into_iter()
        .max_by_key(|(modified, _)| *modified)
        .map(|(_, path)| path)
}

fn find_command(dir: &Path, command: &str) -> Option<PathBuf> {
    let names: Vec<String> = if cfg!(windows) {
        vec![format!("{command}.exe"), format!("{command}.cmd")]
    } else {
        vec![command.to_string()]
    };
    names
        .into_iter()
        .map(|name| dir.join(name))
        .find(|path| path.is_file())
}

fn user_bin_dirs() -> Vec<PathBuf> {
    let home =
        std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from);
    let mut dirs = Vec::new();
    if let Some(home) = &home {
        dirs.push(home.join(".local").join("bin"));
        dirs.push(home.join(".bun").join("bin"));
    }
    if cfg!(windows) {
        if let Some(appdata) = std::env::var_os("APPDATA") {
            dirs.push(PathBuf::from(appdata).join("npm"));
        }
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            dirs.push(PathBuf::from(&local).join("pnpm"));
            dirs.push(PathBuf::from(local).join("Volta").join("bin"));
        }
        if let Some(home) = &home {
            dirs.push(home.join("scoop").join("shims"));
        }
    } else if let Some(home) = &home {
        dirs.push(home.join(".volta").join("bin"));
    }
    if let Some(bun) = std::env::var_os("BUN_INSTALL") {
        let bun = PathBuf::from(bun);
        if bun.is_absolute() {
            dirs.push(bun.join("bin"));
        }
    }
    dirs
}

#[cfg(test)]
mod tests {
    use super::*;

    fn touch(dir: &Path, name: &str) -> PathBuf {
        fs::create_dir_all(dir).unwrap();
        let path = dir.join(name);
        fs::write(&path, b"").unwrap();
        path
    }

    fn binary(name: &str) -> String {
        if cfg!(windows) {
            format!("{name}.exe")
        } else {
            name.to_string()
        }
    }

    #[test]
    fn finds_known_agents_and_ignores_unknown_commands() {
        let temp = tempfile::tempdir().unwrap();
        let bin = temp.path().join("bin");
        let claude = touch(&bin, &binary("claude"));
        let codex = touch(&bin, &binary("codex"));
        touch(&bin, &binary("not-an-agent"));

        let found = detect_with(&[bin], &[]);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].id, "claude");
        assert_eq!(Path::new(&found[0].path), claude);
        assert_eq!(found[1].id, "codex");
        assert_eq!(Path::new(&found[1].path), codex);
    }

    #[test]
    fn uses_the_first_directory_that_has_the_command() {
        let temp = tempfile::tempdir().unwrap();
        let first = temp.path().join("first");
        let second = temp.path().join("second");
        let expected = touch(&first, &binary("claude"));
        touch(&second, &binary("claude"));

        let found = detect_with(&[first, second], &[]);
        assert_eq!(found.len(), 1);
        assert_eq!(Path::new(&found[0].path), expected);
    }

    #[cfg(windows)]
    #[test]
    fn prefers_exe_over_cmd() {
        let temp = tempfile::tempdir().unwrap();
        let bin = temp.path().join("bin");
        let exe = touch(&bin, "claude.exe");
        touch(&bin, "claude.cmd");

        let found = detect_with(&[bin], &[]);
        assert_eq!(found.len(), 1);
        assert_eq!(Path::new(&found[0].path), exe);
    }

    #[cfg(windows)]
    #[test]
    fn finds_cmd_launchers() {
        let temp = tempfile::tempdir().unwrap();
        let bin = temp.path().join("bin");
        let cmd = touch(&bin, "codex.cmd");

        let found = detect_with(&[bin], &[]);
        assert_eq!(found.len(), 1);
        assert_eq!(Path::new(&found[0].path), cmd);
    }

    #[test]
    fn empty_search_path_finds_nothing() {
        assert!(detect_with(&[], &[]).is_empty());
    }

    #[test]
    fn finds_claude_inside_a_vscode_extension() {
        let temp = tempfile::tempdir().unwrap();
        let extension = temp
            .path()
            .join(".vscode")
            .join("extensions")
            .join("anthropic.claude-code-fixture")
            .join("resources")
            .join("native-binary")
            .join(binary("claude"));
        fs::create_dir_all(extension.parent().unwrap()).unwrap();
        fs::write(&extension, b"").unwrap();
        let roots = vec![temp.path().join(".vscode").join("extensions")];

        let found = detect_with(&[], &roots);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].id, "claude");
        assert_eq!(Path::new(&found[0].path), extension);
    }
}
