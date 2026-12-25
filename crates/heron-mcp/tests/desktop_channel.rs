use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use heron_mcp::channel::ChannelManager;
use heron_mcp::crypto::{b64_decode, b64_encode, channel_id, now_ms, random_uuid_v4};
use heron_mcp::desktop::{
    inspect_pairing, verify_receipt, DesktopChannel, DesktopJob, DesktopMaterial, DesktopSnapshot,
};
use heron_mcp::identity::SigningIdentity;
use serde_json::{json, Value};
use tempfile::tempdir;

struct Fixture {
    _temp: tempfile::TempDir,
    root: PathBuf,
    identity: SigningIdentity,
    channel: Arc<ChannelManager>,
}

impl Fixture {
    fn new() -> Self {
        let temp = tempdir().unwrap();
        let root = temp.path().join("project");
        fs::create_dir_all(&root).unwrap();
        let identity = SigningIdentity::load(&root).unwrap();
        let channel = Arc::new(ChannelManager::new(
            root.clone(),
            identity.project().to_string(),
            identity.session().to_string(),
        ));
        channel.start_background();
        Self {
            _temp: temp,
            root,
            identity,
            channel,
        }
    }

    fn pair(&self) -> Value {
        self.channel.pair(&self.identity).unwrap()
    }
}

fn channel_folder(receipt: &Value) -> PathBuf {
    let peer = &receipt["peer"];
    let address = channel_id(
        "heron-channel-v1",
        peer["project"].as_str().unwrap(),
        peer["session"].as_str().unwrap(),
        peer["fingerprint"].as_str().unwrap(),
        receipt["exchange"].as_str().unwrap(),
    );
    std::env::temp_dir()
        .canonicalize()
        .unwrap()
        .join(format!("heron-mcp-v1-{address}"))
}

fn wait_snapshot<F>(
    desktop: &mut DesktopChannel,
    description: &str,
    predicate: F,
) -> DesktopSnapshot
where
    F: Fn(&DesktopSnapshot) -> bool,
{
    for _ in 0..300 {
        match desktop.poll() {
            Ok(Some(snapshot)) if predicate(&snapshot) => return snapshot,
            Ok(_) => {}
            Err(error) => panic!("{description}: poll failed: {error}"),
        }
        thread::sleep(Duration::from_millis(50));
    }
    panic!("timed out waiting for {description}");
}

fn wait_result(channel: &ChannelManager, request_id: &str) -> Value {
    for _ in 0..300 {
        if let Ok(result) = channel.result(request_id) {
            return result;
        }
        thread::sleep(Duration::from_millis(50));
    }
    panic!("timed out waiting for library result");
}

fn wait_task(channel: &ChannelManager) -> Value {
    for _ in 0..300 {
        if let Ok(task) = channel.take_task() {
            return task;
        }
        thread::sleep(Duration::from_millis(50));
    }
    panic!("timed out waiting for desktop task");
}

fn wait_folder_removed(folder: &Path) {
    for _ in 0..300 {
        if !folder.exists() {
            return;
        }
        thread::sleep(Duration::from_millis(50));
    }
    panic!("channel folder was not cleaned up: {}", folder.display());
}

#[test]
fn desktop_channel_connects_reviews_shares_runs_a_task_and_disconnects() {
    let fixture = Fixture::new();
    let receipt = fixture.pair();
    let receipt_json = receipt.to_string();
    assert_eq!(
        verify_receipt(&fixture.root, &receipt_json).unwrap().format,
        "heron-channel-v1"
    );

    let pairing = inspect_pairing(&fixture.root, &receipt_json).unwrap();
    assert_eq!(pairing.peer().session, receipt["peer"]["session"]);
    assert_eq!(pairing.fingerprint(), receipt["peer"]["fingerprint"]);
    let folder = channel_folder(&receipt);
    let mut desktop = pairing.connect().unwrap();

    let connected = wait_snapshot(&mut desktop, "connected snapshot", |snapshot| {
        snapshot.sequence > 0 && snapshot.accepts_jobs
    });
    assert!(desktop.connected());
    assert!(connected.audit.is_empty());

    fixture
        .channel
        .record("heron_context", &["theory/note.md".to_string()]);
    let audited = wait_snapshot(&mut desktop, "audited snapshot", |snapshot| {
        snapshot.audit.iter().any(|entry| {
            entry.tool == "heron_context" && entry.paths == vec!["theory/note.md".to_string()]
        })
    });
    assert!(audited.audit[0].seq >= 1);

    let queued = fixture
        .channel
        .request("noise question", "keyword", None)
        .unwrap();
    let request_id = queued["requestId"].as_str().unwrap().to_string();
    let request = wait_snapshot(&mut desktop, "library request", |snapshot| {
        snapshot
            .request
            .as_ref()
            .is_some_and(|request| request.id == request_id)
    });
    assert_eq!(request.request.as_ref().unwrap().text, "noise question");
    assert_eq!(request.request.as_ref().unwrap().method, "keyword");
    assert!(fixture.channel.result(&request_id).is_err());

    let too_many = vec![
        DesktopMaterial {
            title: "t".into(),
            text: "x".into()
        };
        9
    ];
    assert!(desktop.share(&request_id, &too_many).is_err());
    let materials = vec![DesktopMaterial {
        title: "Allowed".into(),
        text: "A public card body".into(),
    }];
    desktop.share(&request_id, &materials).unwrap();
    assert!(desktop.share(&request_id, &materials).is_err());
    let released = wait_result(&fixture.channel, &request_id);
    assert_eq!(
        released,
        json!({
            "materials": [{
                "title": "Allowed",
                "text": "A public card body"
            }]
        })
    );
    wait_snapshot(&mut desktop, "request cleared", |snapshot| {
        snapshot.request.is_none()
    });

    let declined = fixture
        .channel
        .request("steps", "keyword", Some("reg_noise"))
        .unwrap();
    let declined_id = declined["requestId"].as_str().unwrap().to_string();
    let region_request = wait_snapshot(&mut desktop, "region request", |snapshot| {
        snapshot
            .request
            .as_ref()
            .is_some_and(|request| request.id == declined_id)
    });
    assert_eq!(
        region_request
            .request
            .as_ref()
            .unwrap()
            .region_id
            .as_deref(),
        Some("reg_noise")
    );
    desktop.decline(&declined_id).unwrap();
    wait_snapshot(&mut desktop, "declined request cleared", |snapshot| {
        snapshot.request.is_none()
    });
    assert!(fixture.channel.result(&declined_id).is_err());

    let task_id = random_uuid_v4().unwrap();
    let job = DesktopJob {
        id: task_id.clone(),
        prompt: "inspect the linked implementation".into(),
        expires: now_ms() + 300_000,
        paper: Some("theory/note.md".into()),
        region_id: Some("reg_noise".into()),
    };
    desktop.dispatch_job(job.clone()).unwrap();
    let task = wait_task(&fixture.channel);
    assert_eq!(task["id"], task_id);
    assert_eq!(task["prompt"], job.prompt);
    assert_eq!(task["regionId"], "reg_noise");
    assert_eq!(task["paper"], "theory/note.md");

    let proposal = json!({
        "format": "heron-candidates-v1",
        "regionId": "reg_noise",
        "paper": "theory/note.md",
        "candidates": [{
            "file": "code/sub/main.py",
            "start": 1,
            "excerpt": "x",
            "evidence": "test",
            "suggestion": "review"
        }]
    });
    let submitted = fixture
        .channel
        .submit_result(&task_id, &proposal.to_string())
        .unwrap();
    assert_eq!(submitted["status"], "queued-for-review");
    let returned = wait_snapshot(&mut desktop, "returned task", |snapshot| {
        snapshot.job.as_ref().is_some_and(|job| {
            job.id == task_id && job.stage == "returned" && job.result == proposal
        })
    });
    assert_eq!(returned.job.as_ref().unwrap().complete, 0);
    assert!(desktop.pending_job().is_none());
    wait_snapshot(&mut desktop, "task cleared", |snapshot| {
        snapshot.job.is_none()
    });

    desktop.disconnect().unwrap();
    desktop.disconnect().unwrap();
    wait_folder_removed(&folder);
    assert!(desktop.poll().is_err());
    assert!(fixture.channel.request("after", "keyword", None).is_err());
}

#[test]
fn desktop_channel_rejects_bad_receipts_stale_offers_and_tampered_frames() {
    let fixture = Fixture::new();
    let receipt = fixture.pair();
    let receipt_json = receipt.to_string();
    assert!(verify_receipt(&fixture.root, &receipt_json).is_ok());

    let mut wrong_project = receipt.clone();
    wrong_project["peer"]["project"] = json!("0".repeat(64));
    assert!(verify_receipt(&fixture.root, &wrong_project.to_string()).is_err());

    let mut wrong_key = receipt.clone();
    wrong_key["peer"]["fingerprint"] = json!("0".repeat(64));
    assert!(verify_receipt(&fixture.root, &wrong_key.to_string()).is_err());

    let mut wrong_exchange = receipt.clone();
    wrong_exchange["exchange"] = json!("AAAA");
    assert!(verify_receipt(&fixture.root, &wrong_exchange.to_string()).is_err());

    let pairing = inspect_pairing(&fixture.root, &receipt_json).unwrap();
    let stale_folder = channel_folder(&receipt);
    assert!(pairing.connect_at(now_ms() + 120_001).is_err());
    let (stale_prefix, _) = fs::read_to_string(stale_folder.join("request"))
        .unwrap()
        .split_once('\n')
        .map(|(prefix, body)| (prefix.to_string(), body.to_string()))
        .unwrap();
    assert_eq!(
        fs::read_to_string(stale_folder.join("response")).unwrap(),
        format!("{stale_prefix}\n.")
    );

    let receipt = fixture.pair();
    assert!(!stale_folder.exists());
    let tampered_folder = channel_folder(&receipt);
    let request_path = tampered_folder.join("request");
    let original = fs::read_to_string(&request_path).unwrap();
    let (prefix, body) = original.split_once('\n').unwrap();
    let bytes = b64_decode(body.strip_prefix('.').unwrap(), 8192).unwrap();
    let mut envelope: Value = serde_json::from_slice(&bytes).unwrap();
    let mut signature = b64_decode(envelope["signature"].as_str().unwrap(), 256).unwrap();
    signature[0] ^= 1;
    envelope["signature"] = json!(b64_encode(&signature));
    fs::write(
        &request_path,
        format!(
            "{prefix}\n.{}",
            b64_encode(&serde_json::to_vec(&envelope).unwrap())
        ),
    )
    .unwrap();
    assert!(inspect_pairing(&fixture.root, &receipt.to_string()).is_err());
    fs::write(&request_path, &original).unwrap();

    let receipt = fixture.pair();
    assert!(!tampered_folder.exists());
    let folder = channel_folder(&receipt);
    let pairing = inspect_pairing(&fixture.root, &receipt.to_string()).unwrap();
    let mut desktop = pairing.connect().unwrap();
    wait_snapshot(&mut desktop, "connected before tampering", |snapshot| {
        snapshot.sequence > 0
    });

    let response = folder.join("response");
    let extra_response = folder.join("response-link");
    fs::hard_link(&response, &extra_response).unwrap();
    assert!(desktop.heartbeat().is_err());
    fs::remove_file(&extra_response).unwrap();
    desktop.heartbeat().unwrap();

    let request_path = folder.join("request");
    let original = fs::read_to_string(&request_path).unwrap();
    let (prefix, body) = original.split_once('\n').unwrap();
    let mut wrong_prefix = prefix.to_string();
    let last = wrong_prefix.pop().unwrap();
    wrong_prefix.push(if last == '0' { '1' } else { '0' });
    fs::write(&request_path, format!("{wrong_prefix}\n{body}")).unwrap();
    assert!(desktop.poll().is_err());
    fs::write(&request_path, &original).unwrap();

    let extra_request = folder.join("request-link");
    fs::hard_link(&request_path, &extra_request).unwrap();
    assert!(desktop.poll().is_err());
    fs::remove_file(&extra_request).unwrap();
    desktop.heartbeat().unwrap();

    desktop.disconnect().unwrap();
    wait_folder_removed(&folder);
}
