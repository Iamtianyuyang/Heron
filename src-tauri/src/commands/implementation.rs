//! Inspect supplied editor text only. A review cannot execute code or open arbitrary files.
use super::{
    cmd,
    error::{CommandError, CommandResult},
};
use sha2::{Digest, Sha256};

#[derive(serde::Serialize, specta::Type)]
pub struct ImportedCall {
    module: String,
    member: String,
    local: String,
}

#[derive(serde::Serialize, specta::Type)]
pub struct ReviewPart {
    references: Vec<ImportedCall>,
    pub name: String,
    pub start: u32,
    pub end: u32,
    pub level: u32,
    pub fingerprint: String,
}

#[cfg(test)]
fn analyze(
    extension: &str,
    source: &str,
    start: u32,
    end: u32,
    depth: u32,
) -> Result<Vec<ReviewPart>, String> {
    analyze_named(extension, source, start, end, depth, None)
}

fn analyze_named(
    extension: &str,
    source: &str,
    start: u32,
    end: u32,
    depth: u32,
    member: Option<&str>,
) -> Result<Vec<ReviewPart>, String> {
    let parts =
        heron_index::implementation::inspect_named(extension, source, start, end, depth, member)?;
    Ok(parts
        .into_iter()
        .map(|part| ReviewPart {
            references: part
                .references
                .into_iter()
                .map(|r| ImportedCall {
                    module: r.module,
                    member: r.member,
                    local: r.local,
                })
                .collect(),
            name: part.name,
            start: part.start,
            end: part.end,
            level: part.level,
            fingerprint: format!("{:x}", Sha256::digest(part.syntax)),
        })
        .collect())
}

#[tauri::command]
#[specta::specta]
pub async fn inspect_implementation(
    extension: String,
    source: String,
    start: u32,
    end: u32,
    depth: u32,
    member: Option<String>,
) -> CommandResult<Vec<ReviewPart>> {
    let result = tauri::async_runtime::spawn_blocking(move || {
        analyze_named(&extension, &source, start, end, depth, member.as_deref())
    })
    .await
    .map_err(|_| CommandError::from("未能检查实现".to_owned()))?;
    cmd(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn returns_no_source_and_only_hashes_the_selection() {
        let source = "a=1\nb='unrelated'\n";
        let first = analyze("py", source, 1, 1, 1).unwrap();
        let shifted = analyze("py", "other = 0\na = 1\nb=0", 2, 2, 1).unwrap();
        assert_eq!(first[0].fingerprint, shifted[0].fingerprint);
        assert_eq!(first[0].fingerprint.len(), 64);
        let payload = serde_json::to_string(&first).unwrap();
        assert!(!payload.contains("a=1") && !payload.contains("unrelated"));
    }
}
