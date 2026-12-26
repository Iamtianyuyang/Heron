use heron_app::CodeMemory;
use std::{fs, path::Path};

#[test]
#[ignore = "requires a locally installed codebase-memory-mcp"]
fn flash_cuda_outline() {
    let parent = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target");
    fs::create_dir_all(&parent).unwrap();
    let dir = tempfile::Builder::new()
        .prefix("flash-outline-")
        .tempdir_in(parent)
        .unwrap();
    let project = dir.path().join("flash-attention");
    let file = "code/csrc/flash_attn/src/softmax.h";
    let dest = project.join(file);
    fs::create_dir_all(dest.parent().unwrap()).unwrap();
    fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/flash-attention")
            .join(file),
        dest,
    )
    .unwrap();
    let memory = CodeMemory::with_launch(
        heron_app::discover_binary().unwrap(),
        vec![],
        vec![(
            "HERON_CODE_MEMORY_CACHE_DIR".into(),
            dir.path().join("cache").display().to_string(),
        )],
    );
    let status = memory.prepare(Some(&project));
    assert!(status.error.is_none(), "{status:?}");
    let outline = memory.outline(&project, file).unwrap();
    assert!(
        outline
            .symbols
            .iter()
            .any(|s| s.name == "Softmax" && s.line <= 136 && s.end_line >= 167),
        "{outline:?}"
    );
    memory.stop();
}
