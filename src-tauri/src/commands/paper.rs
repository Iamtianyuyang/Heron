use std::fs;
use std::path::PathBuf;

use serde::Deserialize;

const PAPER_LIMIT: u64 = 64 * 1024 * 1024;
const SOURCE_LIMIT: u64 = 2 * 1024 * 1024;

#[derive(Debug, Deserialize)]
struct PaperFile {
    title: String,
    doi: String,
    path: String,
    sha256: String,
}

#[derive(Debug, Deserialize)]
struct RepositoryFile {
    path: String,
    commit: String,
    dirty: bool,
}

#[derive(Debug, Deserialize)]
struct LinkFile {
    status: String,
    paper: PaperRefFile,
    code: Vec<CodeRefFile>,
    reason: String,
    limitations: String,
}

#[derive(Debug, Deserialize)]
struct PaperRefFile {
    pdf_page: u32,
    printed_page: u32,
    section: String,
    quote: String,
}

#[derive(Debug, Deserialize)]
struct CodeRefFile {
    path: String,
    symbol: String,
    start_line: u32,
    end_line: u32,
}

#[derive(Debug, Deserialize)]
struct LinksFile {
    paper: PaperFile,
    repository: RepositoryFile,
    links: Vec<LinkFile>,
}

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
pub struct PaperView {
    pub title: String,
    pub doi: String,
    pub sha256: String,
    pub commit: String,
    pub dirty: bool,
    pub links: Vec<PaperLinkView>,
}

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
pub struct PaperLinkView {
    pub status: String,
    pub pdf_page: u32,
    pub printed_page: u32,
    pub section: String,
    pub quote: String,
    pub reason: String,
    pub limitations: String,
    pub code: Vec<CodeRefView>,
}

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
pub struct CodeRefView {
    pub path: String,
    pub symbol: String,
    pub start_line: u32,
    pub end_line: u32,
    pub exists: bool,
}

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
pub struct PaperSymbol {
    pub path: String,
    pub name: String,
    pub start_line: u32,
    pub end_line: u32,
}

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
pub struct PaperPage {
    pub page: u32,
    pub text: String,
}

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
pub struct CodeSnippet {
    pub path: String,
    pub start_line: u32,
    pub end_line: u32,
    pub content: String,
}

fn references_root() -> Result<PathBuf, String> {
    if let Some(path) = std::env::var_os("HERON_REFERENCES_DIR") {
        return Ok(PathBuf::from(path));
    }
    if cfg!(debug_assertions) {
        return Ok(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../references"));
    }
    Err("未配置参考论文目录".to_string())
}

pub fn paper() -> Result<PaperView, String> {
    let root = references_root()?;
    let text = fs::read_to_string(root.join("convstencil/links.json"))
        .map_err(|error| format!("cannot read paper links: {error}"))?;
    let file: LinksFile = serde_json::from_str(&text).map_err(|error| error.to_string())?;
    let paper_path = root.join("convstencil").join(&file.paper.path);
    let metadata = fs::metadata(&paper_path).map_err(|_| "论文文件缺失".to_string())?;
    if metadata.len() > PAPER_LIMIT {
        return Err("论文文件超过读取上限".to_string());
    }
    let bytes = fs::read(&paper_path).map_err(|error| error.to_string())?;
    if heron_store::sha256_hex(&bytes) != file.paper.sha256 {
        return Err("论文哈希与证据清单不一致".to_string());
    }
    let repository_root = root.join(&file.repository.path);
    let links = file
        .links
        .into_iter()
        .map(|link| PaperLinkView {
            status: link.status,
            pdf_page: link.paper.pdf_page,
            printed_page: link.paper.printed_page,
            section: link.paper.section,
            quote: link.paper.quote,
            reason: link.reason,
            limitations: link.limitations,
            code: link
                .code
                .into_iter()
                .map(|code| {
                    let exists = repository_root.join(&code.path).is_file()
                        && code.start_line >= 1
                        && code.end_line >= code.start_line;
                    CodeRefView {
                        path: code.path,
                        symbol: code.symbol,
                        start_line: code.start_line,
                        end_line: code.end_line,
                        exists,
                    }
                })
                .collect(),
        })
        .collect();
    Ok(PaperView {
        title: file.paper.title,
        doi: file.paper.doi,
        sha256: file.paper.sha256,
        commit: file.repository.commit,
        dirty: file.repository.dirty,
        links,
    })
}

pub fn symbols() -> Result<Vec<PaperSymbol>, String> {
    let root = references_root()?.join("convstencil");
    heron_index::index_c_family(&root).map(|symbols| {
        symbols
            .into_iter()
            .map(|symbol| PaperSymbol {
                path: symbol.relative_path,
                name: symbol.name,
                start_line: symbol.start_line,
                end_line: symbol.end_line,
            })
            .collect()
    })
}

pub fn page_text(page: u32) -> Result<PaperPage, String> {
    if page == 0 || page > 50 {
        return Err("页码超出允许范围".to_string());
    }
    let pdf = references_root()?.join("convstencil/paper.pdf");
    if !pdf.is_file() {
        return Err("论文文件缺失".to_string());
    }
    let output = std::process::Command::new("pdftotext")
        .args([
            "-f",
            &page.to_string(),
            "-l",
            &page.to_string(),
            "-layout",
            &pdf.display().to_string(),
            "-",
        ])
        .output()
        .map_err(|_| "需要安装 pdftotext 才能提取论文正文".to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).to_string());
    }
    let mut text = String::from_utf8_lossy(&output.stdout).to_string();
    const LIMIT: usize = 200_000;
    if text.chars().count() > LIMIT {
        text = text.chars().take(LIMIT).collect();
    }
    Ok(PaperPage { page, text })
}

pub fn source(relative_path: &str, start_line: u32, end_line: u32) -> Result<CodeSnippet, String> {
    let root = references_root()?.join("convstencil");
    let root = root
        .canonicalize()
        .map_err(|_| "参考源码目录缺失".to_string())?;
    if !heron_domain::is_safe_relative(relative_path) {
        return Err("路径必须安全且相对".to_string());
    }
    let path = root
        .join(relative_path)
        .canonicalize()
        .map_err(|_| format!("`{relative_path}` does not exist"))?;
    if !path.starts_with(&root) {
        return Err("路径越过参考源码目录".to_string());
    }
    let extension = path
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or_default();
    if !matches!(
        extension,
        "c" | "h" | "cpp" | "cu" | "cuh" | "py" | "md" | "txt"
    ) {
        return Err(format!("不支持读取 `{extension}` 文件"));
    }
    if fs::metadata(&path)
        .map_err(|error| error.to_string())?
        .len()
        > SOURCE_LIMIT
    {
        return Err("文件超过读取上限".to_string());
    }
    let text = fs::read_to_string(&path).map_err(|error| format!("cannot read source: {error}"))?;
    if start_line < 1 || end_line < start_line {
        return Err("行号范围无效".to_string());
    }
    let lines: Vec<&str> = text.lines().collect();
    let end = (end_line as usize).min(lines.len());
    if start_line as usize > end {
        return Err("行号超出文件范围".to_string());
    }
    Ok(CodeSnippet {
        path: relative_path.to_string(),
        start_line,
        end_line: end as u32,
        content: lines[start_line as usize - 1..end].join("\n"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verifies_paper_and_code_links() {
        let view = paper().unwrap();
        assert_eq!(view.sha256.len(), 64);
        assert!(!view.links.is_empty());
        let link = &view.links[0];
        assert!(link.code.iter().all(|code| code.exists));
        let snippet = source(
            &link.code[0].path,
            link.code[0].start_line,
            link.code[0].end_line,
        )
        .unwrap();
        assert!(!snippet.content.is_empty());
        assert!(source(&link.code[0].path, 0, 3).is_err());
        assert!(source("../Cargo.toml", 1, 2).is_err());
    }

    #[test]
    fn extracts_cited_page_text_when_pdftotext_is_available() {
        if std::process::Command::new("pdftotext")
            .arg("-v")
            .output()
            .is_err()
        {
            eprintln!("pdftotext unavailable; skipping page extraction test");
            return;
        }
        let page = page_text(8).unwrap();
        assert_eq!(page.page, 8);
        assert!(page.text.contains("Lookup Table"));
        assert!(page_text(0).is_err());
    }

    #[test]
    fn indexes_reference_c_family_symbols() {
        let symbols = symbols().unwrap();
        assert!(symbols.iter().any(|symbol| symbol.name == "gpu_1d1r"));
        assert!(symbols.iter().all(|symbol| symbol.start_line >= 1));
    }
}
