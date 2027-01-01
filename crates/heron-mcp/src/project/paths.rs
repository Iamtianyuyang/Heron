use super::candidate::*;

pub fn project_path_parts(file: &str) -> Option<Vec<&str>> {
    if utf16_len(file) > 1024 {
        return None;
    }
    let parts = file.split('/').collect::<Vec<_>>();
    if parts.is_empty() || parts.len() > 32 {
        return None;
    }
    for part in &parts {
        if part.is_empty()
            || part.starts_with('.')
            || part.ends_with([' ', '.'])
            || part.chars().any(|character| {
                matches!(character, '\\' | ':' | '<' | '>' | '|' | '"' | '?' | '*')
                    || character <= '\u{1f}'
            })
            || is_reserved_windows_name(part)
        {
            return None;
        }
    }
    Some(parts)
}

pub(super) fn is_reserved_windows_name(part: &str) -> bool {
    let stem = part.split('.').next().unwrap_or(part).to_ascii_lowercase();
    matches!(stem.as_str(), "con" | "aux" | "nul" | "prn")
        || (stem.len() == 4
            && (stem.starts_with("com") || stem.starts_with("lpt"))
            && stem.as_bytes()[3].is_ascii_digit())
}

pub fn is_doc_path(file: &str) -> bool {
    let lower = file.to_ascii_lowercase();
    (lower.starts_with("papers/") && lower.ends_with(".pdf"))
        || (lower.starts_with("theory/") && (lower.ends_with(".md") || lower.ends_with(".pdf")))
}

pub fn is_code_path(file: &str) -> bool {
    let lower = file.to_ascii_lowercase();
    let Some(extension) = lower.rsplit_once('.').map(|(_, extension)| extension) else {
        return false;
    };
    lower.starts_with("code/")
        && matches!(
            extension,
            "py" | "pyi"
                | "rs"
                | "c"
                | "h"
                | "cc"
                | "cpp"
                | "cxx"
                | "hpp"
                | "cu"
                | "cuh"
                | "go"
                | "java"
                | "js"
                | "mjs"
                | "ts"
                | "tsx"
                | "jsx"
                | "vue"
                | "jl"
                | "r"
                | "m"
                | "swift"
                | "kt"
                | "scala"
                | "cs"
                | "rb"
                | "sh"
                | "lua"
        )
}

pub fn is_review_source(file: &str) -> bool {
    let Some(parts) = project_path_parts(file) else {
        return false;
    };
    file.starts_with("code/")
        && parts
            .iter()
            .all(|part| !part.eq_ignore_ascii_case("project.yaml"))
        && is_text_source(file)
}

pub(super) fn is_text_source(file: &str) -> bool {
    let extension = file
        .rsplit_once('.')
        .map(|(_, extension)| extension.to_ascii_lowercase())
        .unwrap_or_default();
    !matches!(
        extension.as_str(),
        "png"
            | "jpg"
            | "jpeg"
            | "gif"
            | "webp"
            | "bmp"
            | "ico"
            | "pdf"
            | "zip"
            | "gz"
            | "tgz"
            | "xz"
            | "7z"
            | "rar"
            | "tar"
            | "exe"
            | "dll"
            | "so"
            | "dylib"
            | "bin"
            | "wasm"
            | "class"
            | "jar"
            | "pyc"
            | "pyo"
            | "pt"
            | "pth"
            | "ckpt"
            | "onnx"
            | "pkl"
            | "pickle"
            | "npy"
            | "npz"
            | "h5"
            | "hdf5"
            | "parquet"
            | "sqlite"
            | "sqlite3"
            | "doc"
            | "docx"
            | "xls"
            | "xlsx"
            | "ppt"
            | "pptx"
    )
}
