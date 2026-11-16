use std::path::Path;
use std::process::Command;

#[cfg(windows)]
use std::os::windows::process::CommandExt;
#[cfg(windows)]
use std::path::PathBuf;

pub fn is_batch_program(program: &Path) -> bool {
    program
        .extension()
        .and_then(|value| value.to_str())
        .is_some_and(|extension| {
            extension.eq_ignore_ascii_case("cmd") || extension.eq_ignore_ascii_case("bat")
        })
}

pub fn agent_command(program: &Path, args: &[String]) -> Result<Command, String> {
    #[cfg(windows)]
    if is_batch_program(program) {
        let mut command = Command::new(comspec());
        command
            .arg("/d")
            .arg("/e:ON")
            .arg("/v:OFF")
            .arg("/s")
            .arg("/c")
            .raw_arg(batch_line(program, args)?);
        return Ok(command);
    }
    let mut command = Command::new(program);
    command.args(args);
    Ok(command)
}

pub fn resolve_acp_program(program: &Path) -> Result<PathBuf, String> {
    if !is_batch_program(program) {
        return Ok(program.to_path_buf());
    }
    #[cfg(windows)]
    {
        let shim = program.with_extension("");
        let text = std::fs::read_to_string(&shim).map_err(|_| {
            "ACP 适配器不支持 .cmd/.bat；请选择可执行文件，或 node.exe 加适配器入口脚本".to_string()
        })?;
        let Some(target) = npm_shim_target(&text) else {
            return Err(
                "ACP 适配器不支持 .cmd/.bat；请选择可执行文件，或 node.exe 加适配器入口脚本"
                    .to_string(),
            );
        };
        let target = program.parent().unwrap_or(Path::new("")).join(target);
        if target.is_file() {
            return Ok(target);
        }
    }
    Err("ACP 适配器不支持 .cmd/.bat；请选择可执行文件，或 node.exe 加适配器入口脚本".to_string())
}

#[cfg(windows)]
pub fn resolve_node_shim(program: &Path) -> Option<(PathBuf, PathBuf)> {
    if !is_batch_program(program) {
        return None;
    }
    let text = std::fs::read_to_string(program).ok()?;
    let directory = program.parent()?;
    let script = text.split('"').find_map(|part| {
        if !part.contains("node_modules") || !part.to_ascii_lowercase().ends_with(".js") {
            return None;
        }
        let path = PathBuf::from(part.replace("%dp0%", &directory.display().to_string()));
        path.is_file().then_some(path)
    })?;
    let node = directory.join("node.exe");
    let node = if node.is_file() {
        node
    } else {
        find_on_path("node.exe")?
    };
    Some((node, script))
}

#[cfg(not(windows))]
pub fn resolve_node_shim(_program: &Path) -> Option<(PathBuf, PathBuf)> {
    None
}

#[cfg(windows)]
fn find_on_path(name: &str) -> Option<PathBuf> {
    let paths = std::env::var_os("PATH")?;
    std::env::split_paths(&paths)
        .map(|directory| directory.join(name))
        .find(|path| path.is_file())
}

#[cfg(windows)]
fn npm_shim_target(text: &str) -> Option<PathBuf> {
    for line in text.lines() {
        let Some(rest) = line.trim().strip_prefix("exec \"$basedir/") else {
            continue;
        };
        let Some(end) = rest.find('"') else {
            continue;
        };
        let relative = &rest[..end];
        if !relative.to_ascii_lowercase().ends_with(".exe") {
            continue;
        }
        let path = PathBuf::from(relative.replace('/', "\\"));
        if path
            .components()
            .all(|component| matches!(component, std::path::Component::Normal(_)))
        {
            return Some(path);
        }
    }
    None
}

#[cfg(windows)]
fn batch_line(program: &Path, args: &[String]) -> Result<String, String> {
    let path = program.display().to_string();
    if path.contains('"') || path.contains('\r') || path.contains('\n') {
        return Err("批处理程序路径包含 cmd.exe 无法安全处理的字符".to_string());
    }
    // /s strips the outer quote pair; the second pair quotes the batch path.
    let mut line = String::from("\"\"");
    line.push_str(&path);
    line.push('"');
    for arg in args {
        line.push(' ');
        quote_batch_arg(&mut line, arg)?;
    }
    line.push('"');
    Ok(line)
}

#[cfg(windows)]
fn quote_batch_arg(out: &mut String, arg: &str) -> Result<(), String> {
    if arg.contains('\r') || arg.contains('\n') || arg.contains('\0') {
        return Err("Agent 参数包含 cmd.exe 无法安全处理的字符".to_string());
    }
    let quote = arg.is_empty()
        || arg.ends_with('\\')
        || arg.chars().any(|character| {
            if character.is_ascii() {
                !(character.is_ascii_alphanumeric() || "#$*+-./:?@\\_".contains(character))
            } else {
                character.is_control()
            }
        });
    if quote {
        out.push('"');
    }
    let mut backslashes = 0;
    for character in arg.chars() {
        match character {
            '\\' => {
                backslashes += 1;
                out.push('\\');
                continue;
            }
            '"' => {
                out.push_str(&"\\".repeat(backslashes));
                out.push_str("\"\"");
            }
            '%' => {
                out.push_str("%%cd:~,");
                out.push('%');
            }
            _ => out.push(character),
        }
        backslashes = 0;
    }
    if quote {
        out.push_str(&"\\".repeat(backslashes));
        out.push('"');
    }
    Ok(())
}

#[cfg(windows)]
fn comspec() -> PathBuf {
    if let Some(value) = std::env::var_os("ComSpec") {
        let path = PathBuf::from(value);
        if path.is_absolute()
            && path
                .file_name()
                .is_some_and(|name| name.to_string_lossy().eq_ignore_ascii_case("cmd.exe"))
        {
            return path;
        }
    }
    PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into()))
        .join("System32")
        .join("cmd.exe")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn quotes_batch_arguments_like_magpie() {
        let mut out = String::new();
        quote_batch_arg(&mut out, r#"a&b "c" 100% d\"#).unwrap();
        assert_eq!(out, r#""a&b ""c"" 100%%cd:~,% d\\""#);

        let mut out = String::new();
        quote_batch_arg(&mut out, "abc").unwrap();
        assert_eq!(out, "abc");

        let mut out = String::new();
        quote_batch_arg(&mut out, "").unwrap();
        assert_eq!(out, "\"\"");
        assert!(quote_batch_arg(&mut out, "a\nb").is_err());
    }

    #[cfg(windows)]
    #[test]
    fn resolves_an_npm_cmd_to_its_exe_target() {
        let temp = tempfile::tempdir().unwrap();
        let cmd = temp.path().join("opencode.cmd");
        std::fs::write(&cmd, "@echo off\r\n").unwrap();
        let target = temp
            .path()
            .join("node_modules")
            .join("opencode-ai")
            .join("bin")
            .join("opencode.exe");
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        std::fs::write(&target, b"").unwrap();
        std::fs::write(
            temp.path().join("opencode"),
            "#!/bin/sh\nexec \"$basedir/node_modules/opencode-ai/bin/opencode.exe\" \"$@\"\n",
        )
        .unwrap();

        assert_eq!(resolve_acp_program(&cmd).unwrap(), target);
    }

    #[cfg(windows)]
    #[test]
    fn resolves_a_cmd_to_node_and_script() {
        let temp = tempfile::tempdir().unwrap();
        let node = temp.path().join("node.exe");
        std::fs::write(&node, b"").unwrap();
        let script = temp
            .path()
            .join("node_modules")
            .join("@openai")
            .join("codex")
            .join("bin")
            .join("codex.js");
        std::fs::create_dir_all(script.parent().unwrap()).unwrap();
        std::fs::write(&script, b"").unwrap();
        let cmd = temp.path().join("codex.cmd");
        std::fs::write(
            &cmd,
            "@echo off\r\n\"%_prog%\"  \"%dp0%\\node_modules\\@openai\\codex\\bin\\codex.js\" %*\r\n",
        )
        .unwrap();

        assert_eq!(resolve_node_shim(&cmd), Some((node, script)));
    }

    #[cfg(windows)]
    #[test]
    fn rejects_a_batch_program_without_an_exe_target() {
        let temp = tempfile::tempdir().unwrap();
        let cmd = temp.path().join("adapter.cmd");
        std::fs::write(&cmd, "@echo off\r\n").unwrap();
        let error = resolve_acp_program(&cmd).unwrap_err();
        assert!(error.contains(".cmd"));
    }
}
