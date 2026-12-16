//! The bundled example becomes an ordinary, editable local project on first use.
use std::fs;
use std::path::Path;

use heron_domain::{
    CodeAnchor, Link, LinksFile, QuoteAnchor, Region, RegionKind, Review, Role, Source,
    TheoryAnchor, TheoryRange,
};

use super::project::{self, ProjectView};
use crate::state::AppState;

macro_rules! example_files {
    ($($path:literal),+ $(,)?) => {
        &[$(($path, include_str!(concat!("../../../examples/ddpm-2d/", $path)))),+]
    };
}

const FILES: &[(&str, &str)] = example_files![
    "project.yaml",
    "theory/ddpm.md",
    "code/ddpm.py",
    "code/tests/test_ddpm.py",
    "experiments/experiment.yaml",
    "experiments/runner.py",
    "experiments/run_demo.py",
    "experiments/README.md",
    "papers/README.md",
    "research/README.md",
];
const MARKER: &str = ".heron-ddpm-example";

pub(super) fn open(state: &AppState) -> Result<ProjectView, String> {
    let data = state.data_dir.canonicalize().map_err(io_error)?;
    let root = data.join("ddpm-2d");
    if !root.try_exists().map_err(io_error)? {
        // Publish only a complete project. Failed writes leave no partial project to reopen.
        let stage = tempfile::tempdir_in(&data).map_err(io_error)?;
        for (relative, contents) in FILES {
            let path = stage.path().join(relative);
            fs::create_dir_all(path.parent().unwrap()).map_err(io_error)?;
            fs::write(path, contents).map_err(io_error)?;
        }
        crate::links::save(stage.path(), initial_links()?, None)?;
        fs::write(stage.path().join(MARKER), "1").map_err(io_error)?;
        fs::rename(stage.path(), &root).map_err(io_error)?;
    }
    let marker = root.join(MARKER);
    if root.canonicalize().map_err(io_error)? != root
        || !fs::symlink_metadata(&marker).is_ok_and(|info| info.is_file() && info.len() == 1)
        || !fs::read(&marker).is_ok_and(|bytes| bytes == b"1")
        || !regular_file(&root.join("project.yaml"))
    {
        return Err(format!(
            "示例目录已被占用或不完整。请先将该目录移到别处再试。{}",
            root.display()
        ));
    }
    project::open_at(state, &root)
}

fn regular_file(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|info| info.is_file())
}

fn io_error(error: std::io::Error) -> String {
    format!("无法准备本地示例，请检查应用数据目录的空间和权限。{error}")
}

fn hash(text: &str) -> String {
    format!("sha256:{}", heron_store::sha256_hex(text.trim().as_bytes()))
}

fn quote(text: &str) -> QuoteAnchor {
    QuoteAnchor {
        text: text.into(),
        prefix: String::new(),
        suffix: String::new(),
        ordinal: 1,
        hash: hash(text),
    }
}

fn initial_links() -> Result<LinksFile, String> {
    let source = include_str!("../../../examples/ddpm-2d/code/ddpm.py");
    let lines: Vec<_> = source.lines().collect();
    let mut file = LinksFile::default();
    // Anchor the rendered headings and prose around each equation, never KaTeX's generated text.
    let sections = [
        (
            "forward",
            "前向加噪",
            RegionKind::Derivation,
            "Forward process",
            "start from a standard normal sample.",
            "train_ddpm",
            170,
            174,
            "按时间步混合干净样本和高斯噪声，得到 xt。",
        ),
        (
            "training",
            "噪声预测与训练",
            RegionKind::Objective,
            "Training objective",
            "Gradients are derived and applied by hand in NumPy.",
            "train_ddpm",
            175,
            180,
            "比较预测噪声与真实噪声，计算均方误差并更新参数。",
        ),
        (
            "sampling",
            "反向采样",
            RegionKind::Algorithm,
            "Sampling",
            "The final step omits the noise term.",
            "sample_ddpm",
            202,
            225,
            "从随机噪声逐步还原样本，最后一步只取均值。",
        ),
        (
            "schedule",
            "余弦噪声调度",
            RegionKind::Definition,
            "Noise schedule",
            "a short chain still ends close to Gaussian noise.",
            "cosine_schedule",
            52,
            57,
            "用余弦曲线求相邻时间步的噪声强度。",
        ),
    ];
    for (color, (id, label, kind, heading, end, symbol, first, last, note)) in
        sections.into_iter().enumerate()
    {
        let snippet = lines
            .get(first - 1..last)
            .ok_or("示例代码区间已变化")?
            .join("\n");
        let theory = TheoryAnchor {
            path: "theory/ddpm.md".into(),
            heading: vec![heading.into()],
            quote: quote(heading),
        };
        let region_id = format!("reg_{id}");
        file.regions.push(Region {
            id: region_id.clone(),
            parent_id: None,
            theory: TheoryRange {
                area: None,
                path: theory.path.clone(),
                heading: theory.heading.clone(),
                start: theory.quote.clone(),
                end: quote(end),
            },
            kind,
            label: label.into(),
            summary: note.into(),
            color: Some(color as u8),
            source: Source::Import,
            review: Review::Confirmed,
            muted: false,
            created_at: String::new(),
            updated_at: String::new(),
        });
        file.links.push(Link {
            id: format!("lnk_{id}"),
            region_id: Some(region_id),
            role: Role::Implements,
            theory,
            code: CodeAnchor {
                path: "code/ddpm.py".into(),
                symbol: Some(symbol.into()),
                language: Some("python".into()),
                start: first as u32,
                end: last as u32,
                start_column: None,
                end_column: None,
                hash: hash(&snippet),
                snippet,
            },
            note: note.into(),
            source: Source::Import,
            review: Review::Confirmed,
            muted: false,
            created_at: String::new(),
            updated_at: String::new(),
        });
    }
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::AppState;
    use std::fs;

    #[test]
    fn local_example_refuses_occupied_incomplete_or_unknown_copies() {
        let temp = tempfile::tempdir().unwrap();
        let state =
            AppState::new(temp.path().join("data"), temp.path().join("plugins"), None).unwrap();
        let root = state.data_dir.join("ddpm-2d");
        fs::create_dir(&root).unwrap();
        fs::write(root.join("notes"), "untouched").unwrap();
        assert!(open(&state).is_err());
        assert!(!root.join("project.yaml").exists());
        fs::write(root.join(MARKER), "1").unwrap();
        assert!(open(&state).is_err());
        fs::write(root.join("project.yaml"), FILES[0].1).unwrap();
        fs::write(root.join(MARKER), "unknown").unwrap();
        assert!(open(&state)
            .err()
            .is_some_and(|message| message.contains("示例目录")));
        assert_eq!(fs::read_to_string(root.join("notes")).unwrap(), "untouched");
        assert!(!root.join("theory").exists());
    }

    #[cfg(unix)]
    #[test]
    fn local_example_rejects_a_redirected_directory() {
        let temp = tempfile::tempdir().unwrap();
        let state =
            AppState::new(temp.path().join("data"), temp.path().join("plugins"), None).unwrap();
        let target = temp.path().join("outside");
        fs::create_dir(&target).unwrap();
        std::os::unix::fs::symlink(&target, state.data_dir.join("ddpm-2d")).unwrap();
        assert!(open(&state).is_err());
        assert_eq!(fs::read_dir(target).unwrap().count(), 0);
    }

    #[test]
    fn local_example_reopens_edited_copy_with_real_links() {
        let temp = tempfile::tempdir().unwrap();
        let state =
            AppState::new(temp.path().join("data"), temp.path().join("plugins"), None).unwrap();
        let opened = open(&state).unwrap();
        let root = std::path::Path::new(&opened.root);
        assert!(root.starts_with(&state.data_dir));
        assert!(root.join("experiments/runner.py").is_file());
        let file = crate::links::load(root).unwrap().file;
        assert_eq!(file.regions.len(), 4);
        assert_eq!(file.links.len(), 4);
        let theory = fs::read_to_string(root.join("theory/ddpm.md")).unwrap();
        for region in &file.regions {
            let link = file
                .links
                .iter()
                .find(|item| item.region_id.as_ref() == Some(&region.id))
                .unwrap();
            assert!(theory.contains(&region.theory.start.text));
            assert!(theory.contains(&region.theory.end.text));
            let source = fs::read_to_string(root.join(&link.code.path)).unwrap();
            let lines: Vec<_> = source.lines().collect();
            let snippet = lines[link.code.start as usize - 1..link.code.end as usize].join("\n");
            assert_eq!(snippet, link.code.snippet);
        }
        for (id, expression) in [
            ("lnk_forward", "xt = sqrt_abar"),
            ("lnk_training", "np.mean(difference"),
            ("lnk_sampling", "beta_tilde"),
            ("lnk_schedule", "np.cos"),
        ] {
            let link = file.links.iter().find(|item| item.id == id).unwrap();
            assert!(link.code.snippet.contains(expression));
        }
        state.close_project().unwrap();
        fs::write(root.join("theory/ddpm.md"), "my notes").unwrap();
        fs::write(root.join("theory/links.yaml"), "# my edits").unwrap();
        assert_eq!(open(&state).unwrap().root, opened.root);
        assert_eq!(state.recent_projects().len(), 1);
        assert_eq!(
            fs::read_to_string(root.join("theory/ddpm.md")).unwrap(),
            "my notes"
        );
        assert_eq!(
            fs::read_to_string(root.join("theory/links.yaml")).unwrap(),
            "# my edits"
        );
    }
}
