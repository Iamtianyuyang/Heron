//! Explicit, single-source TeX builds. Never run an engine when opening a project.
use heron_process::ContainedChild;
use std::{
    fs::{self, File},
    io::Read,
    path::Path,
    process::{Command, Stdio},
    time::Duration,
};

pub struct Build {
    dir: tempfile::TempDir,
    pub pdf: Vec<u8>,
}
#[derive(Clone, Copy, Debug)]
pub struct Location {
    pub page: usize,
    pub x: f32,
    pub y: f32,
}

fn run(dir: &Path, mut command: Command) -> Result<(bool, String), String> {
    let name = command.get_program().to_string_lossy().into_owned();
    let log = dir.join("heron-output.txt");
    let output = File::create(&log).map_err(|e| e.to_string())?;
    command
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(output)
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    let mut job = ContainedChild::spawn_bounded(&mut command, Duration::from_secs(4))
        .map_err(|e| format!("无法启动 {name}，请检查本机 TeX 发行版与 PATH · {e}"))?;
    let status = job
        .wait_for_exit(Duration::from_secs(25))
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("{name} 超时"))?;
    job.cleanup_after_exit_bounded(Duration::from_secs(2))?;
    let bytes = read_limit(&log, 1024 * 1024)?;
    Ok((
        status.success(),
        String::from_utf8_lossy(&bytes).into_owned(),
    ))
}
fn read_limit(path: &Path, max: u64) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|f| f.take(max + 1).read_to_end(&mut bytes))
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > max {
        return Err("编译输出过大".into());
    }
    Ok(bytes)
}
fn error(log: &str) -> String {
    for line in log.lines() {
        if let Some((number, reason)) = line
            .split_once("main.tex:")
            .and_then(|(_, s)| s.split_once(':'))
        {
            if let Ok(n) = number.parse::<usize>() {
                return format!(
                    "第 {n} 行 · {}",
                    reason.trim().chars().take(160).collect::<String>()
                );
            }
        }
    }
    log.lines()
        .find_map(|s| s.strip_prefix("! "))
        .unwrap_or("编译失败，请检查本机 TeX、字体和依赖")
        .chars()
        .take(160)
        .collect()
}

pub fn compile(text: &str, xetex: bool) -> Result<Build, String> {
    if text.len() > 2 * 1024 * 1024 || text.trim().is_empty() {
        return Err("请使用非空且不超过 2 MiB 的手稿".into());
    }
    let dir = tempfile::Builder::new()
        .prefix("heron-tex-")
        .tempdir()
        .map_err(|e| e.to_string())?;
    fs::write(dir.path().join("main.tex"), text).map_err(|e| e.to_string())?;
    let engine = if xetex { "xelatex" } else { "pdflatex" };
    let mut cmd = Command::new(engine);
    cmd.env("openin_any", "p").env("openout_any", "p");
    if cfg!(windows) {
        let mut version = Command::new(engine);
        version.arg("--version");
        if run(dir.path(), version)?.1.contains("MiKTeX") {
            cmd.arg("-disable-installer");
        }
    }
    cmd.args([
        "-no-shell-escape",
        "-synctex=1",
        "-interaction=nonstopmode",
        "-halt-on-error",
        "-file-line-error",
        "main.tex",
    ]);
    let (ok, log) = run(dir.path(), cmd)?;
    if !ok {
        return Err(error(&log));
    }
    let pdf = read_limit(&dir.path().join("main.pdf"), 64 * 1024 * 1024)?;
    Ok(Build { dir, pdf })
}

fn value<T: std::str::FromStr>(output: &str, key: &str) -> Result<T, String> {
    output
        .lines()
        .find_map(|line| line.strip_prefix(key)?.trim().parse().ok())
        .ok_or_else(|| "SyncTeX 未对齐".into())
}
impl Build {
    fn query(&self, mode: &str, flag: &str, input: String) -> Result<String, String> {
        let mut cmd = Command::new("synctex");
        cmd.args([
            mode,
            flag,
            &input,
            if mode == "view" { "-o" } else { "-d" },
            if mode == "view" { "main.pdf" } else { "." },
        ]);
        let (ok, output) = run(self.dir.path(), cmd)?;
        if !ok {
            return Err("SyncTeX 未对齐".into());
        }
        Ok(output)
    }
    fn forward(&self, line: usize) -> Result<Location, String> {
        let path = self.dir.path().join("main.tex");
        let out = self.query("view", "-i", format!("{line}:0:{}", path.display()))?;
        let pos = Location {
            page: value(&out, "Page:")?,
            x: value(&out, "x:")?,
            y: value(&out, "y:")?,
        };
        if pos.page == 0 || !pos.x.is_finite() || !pos.y.is_finite() {
            return Err("SyncTeX 未对齐".into());
        }
        Ok(pos)
    }
    fn backward(&self, p: Location) -> Result<usize, String> {
        let out = self.query("edit", "-o", format!("{}:{}:{}:main.pdf", p.page, p.x, p.y))?;
        value(&out, "Line:")
    }
    pub fn locate(&self, line: usize) -> Result<Location, String> {
        let p = self.forward(line)?;
        if self.backward(p)? != line {
            return Err("SyncTeX 往返行号不一致，未对齐".into());
        }
        Ok(p)
    }
    pub fn source_line(&self, p: Location) -> Result<usize, String> {
        let line = self.backward(p)?;
        let back = self.locate(line)?;
        if back.page != p.page || (p.y - back.y).abs() > 18. {
            return Err("SyncTeX 未对齐".into());
        }
        Ok(line)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn first_error_only() {
        assert_eq!(
            error("./main.tex:12: Too many }'s.\nmain.tex:18: later"),
            "第 12 行 · Too many }'s."
        );
    }
    #[test]
    fn rejects_empty() {
        assert!(compile(" ", false).is_err())
    }
    #[test]
    #[ignore = "requires a local pdfLaTeX and SyncTeX installation"]
    fn local_typesetting() {
        let text="\\documentclass{article}\n\\begin{document}\nA short sentence for verification.\n\\end{document}\n";
        let b = compile(text, false).expect("compilation");
        assert!(b.pdf.starts_with(b"%PDF"));
        let p = b.locate(3).unwrap();
        assert_eq!(b.source_line(p).unwrap(), 3);
        assert!(compile(&text.replace("short", "short }"), false)
            .err()
            .unwrap()
            .contains("第 3 行"));
    }
}
