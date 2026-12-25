use std::fs;
use std::path::{Path, PathBuf};

use heron_store::sha256_hex;

pub const PAPER: &str = "papers/ddpm.pdf";
pub const SOURCE: &str = "code/diffusion_tf/diffusion_utils.py";
pub const DIGEST: &str = "aee5e07a802e8dfd2a386374c94fd61d1d056cb7e1e0fec4f28e8120ff5d8505";
const FILES: [(&str, &str); 3] = [
    (PAPER, DIGEST),
    (
        SOURCE,
        "cd3b4c790d0803c2ae2bd6722e12500bd82e6cf699e5af2dd5d6fc7f5bc6ecee",
    ),
    (
        "code/diffusion_tf/diffusion_utils_2.py",
        "fd8c0cac29508ca9b5573a3793c471d1acab06e6ace827a7a26eab644f79a17e",
    ),
];

fn migration() -> PathBuf {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap();
    let path = repo.join("tmp/dev/migration");
    assert_eq!(
        path.canonicalize().unwrap(),
        repo.canonicalize().unwrap().join("tmp/dev/migration")
    );
    path
}

fn checked(root: &Path, path: &str, hash: &str) -> Vec<u8> {
    let file = root.join(path);
    assert_eq!(
        file.canonicalize().unwrap(),
        root.canonicalize().unwrap().join(path)
    );
    let bytes = fs::read(file).unwrap();
    assert_eq!(sha256_hex(&bytes), hash, "{path}");
    bytes
}

pub fn prepare() -> PathBuf {
    let parent = migration();
    let fixture = parent.join("ddpm-fixture/project");
    let inputs = FILES.map(|(path, hash)| (path, checked(&fixture, path, hash)));
    let root = tempfile::Builder::new()
        .prefix("research-resume-")
        .rand_bytes(12)
        .tempdir_in(parent)
        .unwrap()
        .keep();
    let project = root.join("project");
    for (path, bytes) in inputs {
        let target = project.join(path);
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::write(target, bytes).unwrap();
    }
    fs::write(
        project.join("project.yaml"),
        "schema_version: \"0.1\"\r\nname: DDPM\r\n",
    )
    .unwrap();
    fs::create_dir(root.join("data")).unwrap();
    root
}

pub fn check_originals(project: &Path) {
    let fixture = migration().join("ddpm-fixture/project");
    for (path, hash) in FILES {
        checked(&fixture, path, hash);
        checked(project, path, hash);
    }
}

pub fn capture_closed_database(root: &Path) {
    for suffix in ["-wal", "-journal"] {
        let path = root.join(format!("data/heron.db{suffix}"));
        if path.try_exists().unwrap() {
            assert_eq!(fs::metadata(path).unwrap().len(), 0);
        }
    }
    fs::copy(root.join("data/heron.db"), root.join("restart.db")).unwrap();
}
