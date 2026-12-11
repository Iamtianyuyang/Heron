use std::io;
use std::path::Path;
use std::pin::Pin;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::Duration;

use async_process::{Child, ChildStdin, ChildStdout};
use futures::{AsyncRead, AsyncReadExt};
use heron_process::{classify_cleanup, Containment};

use crate::session::SessionFailure;

const CLEANUP_TIMEOUT: Duration = Duration::from_secs(5);
const STDERR_WAIT_TIMEOUT: Duration = Duration::from_secs(1);
const STDERR_TAIL_BYTES: usize = 64 * 1024;

/// The start index of a byte tail of at most `limit` bytes that begins on a
/// UTF-8 character boundary.
///
/// A cut computed from the byte length can land inside a multibyte character;
/// moving forward to the next character keeps the retained stderr valid UTF-8
/// instead of starting it with a replacement character.
fn utf8_tail_start(bytes: &[u8], limit: usize) -> usize {
    if bytes.len() <= limit {
        return 0;
    }
    let mut start = bytes.len() - limit;
    while start < bytes.len() && (bytes[start] & 0xC0) == 0x80 {
        start += 1;
    }
    start
}

/// Async counterpart of [`crate::read_event_line`] for the ACP transport.
///
/// `ByteStreams` wraps its incoming reader in `BufReader::lines()`, which
/// accumulates a whole line before yielding it. This adapter fails the stream
/// as soon as one line exceeds `limit` content bytes, so an adapter that never
/// emits a newline cannot grow the process without bound. A `\r` directly
/// before `\n` is the line terminator, not content, so a CRLF line at exactly
/// the limit is accepted.
pub(crate) struct BoundedLineReader<R> {
    inner: R,
    line_bytes: usize,
    limit: usize,
    /// A `\r` seen at the end of the previous read is only the first half of a
    /// CRLF terminator once the next byte is known.
    pending_cr: bool,
}

impl<R> BoundedLineReader<R> {
    pub(crate) fn new(inner: R, limit: usize) -> Self {
        Self {
            inner,
            line_bytes: 0,
            limit,
            pending_cr: false,
        }
    }

    fn count_content(&mut self, byte: u8) -> io::Result<()> {
        if byte == b'\n' {
            self.line_bytes = 0;
            self.pending_cr = false;
        } else if self.pending_cr {
            // The previous `\r` was not followed by `\n`, so it is content.
            self.pending_cr = false;
            self.count_one()?;
            if byte == b'\r' {
                self.pending_cr = true;
            } else {
                self.count_one()?;
            }
        } else if byte == b'\r' {
            self.pending_cr = true;
        } else {
            self.count_one()?;
        }
        Ok(())
    }

    fn count_one(&mut self) -> io::Result<()> {
        self.line_bytes += 1;
        if self.line_bytes > self.limit {
            return Err(io::Error::other(format!(
                "ACP 适配器输出了超过 {} 字节的单行事件，会话已停止",
                self.limit
            )));
        }
        Ok(())
    }
}

impl<R: AsyncRead + Unpin> AsyncRead for BoundedLineReader<R> {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut [u8],
    ) -> Poll<io::Result<usize>> {
        let this = self.get_mut();
        let read = match Pin::new(&mut this.inner).poll_read(cx, buf) {
            Poll::Ready(Ok(read)) => read,
            other => return other,
        };
        for &byte in &buf[..read] {
            if let Err(error) = this.count_content(byte) {
                return Poll::Ready(Err(error));
            }
        }
        if read == 0 && !buf.is_empty() && this.pending_cr {
            // A stream that ends on a lone `\r` ends on a content byte.
            this.pending_cr = false;
            if let Err(error) = this.count_one() {
                return Poll::Ready(Err(error));
            }
        }
        Poll::Ready(Ok(read))
    }
}

/// An ACP adapter process whose descendants remain in one containment
/// boundary. The protocol transport is built from its piped stdio, so this
/// type owns only lifecycle and stderr.
pub(crate) struct AcpProcess {
    child: Child,
    /// `None` once [`Self::take_containment`] handed the boundary to a caller
    /// that will keep retrying cleanup.
    containment: Option<Containment>,
    stderr: Arc<Mutex<String>>,
    stderr_task: Option<tokio::task::JoinHandle<()>>,
    cleaned: bool,
}

impl AcpProcess {
    /// Spawn an adapter inside a containment boundary.
    ///
    /// `retained` receives the boundary when a post-spawn setup failure leaves
    /// cleanup unconfirmed, so the caller can keep it re-checkable instead of
    /// dropping the only handle that could confirm the tree later.
    pub(crate) async fn spawn(
        program: &Path,
        args: &[String],
        cwd: &Path,
        retained: &mut Option<Containment>,
    ) -> Result<Self, SessionFailure> {
        let mut command = Command::new(program);
        command
            .args(args)
            .current_dir(cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        Containment::prepare(&mut command);
        let mut command = async_process::Command::from(command);
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command.spawn().map_err(|error| {
            SessionFailure::confirmed(format!(
                "无法启动 ACP 适配器 {}: {error}",
                program.display()
            ))
        })?;
        let containment = match Containment::attach(child.id()) {
            Ok(containment) => containment,
            Err(error) => {
                // A partial Windows resume may already have run the launcher
                // and created descendants, so killing and reaping the direct
                // child is not enough to confirm the tree is gone.
                let _ = child.kill();
                let _ = tokio::time::timeout(CLEANUP_TIMEOUT, child.status()).await;
                return Err(SessionFailure::unconfirmed(format!(
                    "无法隔离 ACP 适配器进程: {error}"
                )));
            }
        };
        let mut process = Self {
            child,
            containment: Some(containment),
            stderr: Arc::new(Mutex::new(String::new())),
            stderr_task: None,
            cleaned: false,
        };
        if let Err(error) = process.capture_stderr() {
            let message = format!("无法读取 ACP 适配器标准错误: {error}");
            let failure = process.cleanup_failure(message).await;
            if !failure.cleanup_confirmed {
                *retained = process.take_containment();
            }
            return Err(failure);
        }
        Ok(process)
    }

    fn capture_stderr(&mut self) -> Result<(), String> {
        let stderr_pipe = self
            .child
            .stderr
            .take()
            .ok_or_else(|| "标准错误管道已被占用".to_string())?;
        let sink = self.stderr.clone();
        self.stderr_task = Some(tokio::spawn(async move {
            let mut pipe = stderr_pipe;
            let mut bytes = Vec::new();
            let mut chunk = [0u8; 8192];
            loop {
                match pipe.read(&mut chunk).await {
                    Ok(0) | Err(_) => break,
                    Ok(read) => {
                        bytes.extend_from_slice(&chunk[..read]);
                        if bytes.len() > STDERR_TAIL_BYTES {
                            let start = utf8_tail_start(&bytes, STDERR_TAIL_BYTES);
                            bytes.drain(..start);
                        }
                    }
                }
            }
            if let Ok(mut sink) = sink.lock() {
                *sink = String::from_utf8_lossy(&bytes).to_string();
            }
        }));
        Ok(())
    }

    /// Turn a failure after the process was started into a session failure.
    /// Confirmed when the empty-tree check succeeds; a terminate error against
    /// an already-empty tree is ignored. Otherwise the caller must keep the
    /// session registered.
    async fn cleanup_failure(&mut self, message: String) -> SessionFailure {
        match self.terminate().await {
            Ok(()) => SessionFailure::confirmed(message),
            Err(error) => SessionFailure::unconfirmed(format!(
                "{message}; ACP 适配器进程树清理未确认: {error}"
            )),
        }
    }

    pub(crate) fn take_stdin(&mut self) -> Result<ChildStdin, String> {
        self.child
            .stdin
            .take()
            .ok_or_else(|| "无法写入 ACP 适配器标准输入".to_string())
    }

    pub(crate) fn take_stdout(&mut self) -> Result<ChildStdout, String> {
        self.child
            .stdout
            .take()
            .ok_or_else(|| "无法读取 ACP 适配器标准输出".to_string())
    }

    pub(crate) fn stderr(&self) -> String {
        self.stderr
            .lock()
            .map(|value| value.clone())
            .unwrap_or_default()
    }

    /// Hand the containment boundary to a caller that will keep checking
    /// cleanup. On Windows the job handle keeps the tree contained (and
    /// kills it when the handle closes); on Unix the process group id remains
    /// addressable. Without this, an unconfirmed cleanup loses the only
    /// handle that could ever confirm the tree later. On Unix, a group whose
    /// signal succeeded is only observed afterwards, because an empty group
    /// id can be reused by an unrelated process; a failed signal is retried,
    /// since the group may still be alive.
    pub(crate) fn take_containment(&mut self) -> Option<Containment> {
        self.cleaned = true;
        self.containment.take()
    }

    pub(crate) async fn terminate(&mut self) -> Result<(), String> {
        if self.cleaned {
            return Ok(());
        }
        let Some(containment) = self.containment.as_ref() else {
            self.cleaned = true;
            return Ok(());
        };
        let terminated = containment.terminate().map_err(|error| error.to_string());
        if !matches!(
            tokio::time::timeout(CLEANUP_TIMEOUT, self.child.status()).await,
            Ok(Ok(_))
        ) {
            let _ = self.child.kill();
            let _ = tokio::time::timeout(CLEANUP_TIMEOUT, self.child.status()).await;
        }
        let empty = containment
            .wait_for_empty(CLEANUP_TIMEOUT)
            .map_err(|error| error.to_string());
        if let Some(mut task) = self.stderr_task.take() {
            if tokio::time::timeout(STDERR_WAIT_TIMEOUT, &mut task)
                .await
                .is_err()
            {
                task.abort();
            }
        }
        // The empty-boundary check is the confirmation that matters. A
        // terminate error against a tree that is already gone must not keep
        // the session or catalog probe registered forever.
        let (confirmed, cleanup) = classify_cleanup(terminated, empty);
        self.cleaned = confirmed;
        cleanup
    }
}

impl Drop for AcpProcess {
    fn drop(&mut self) {
        if !self.cleaned {
            if let Some(containment) = self.containment.as_ref() {
                let _ = containment.terminate();
            }
        }
        if let Some(task) = self.stderr_task.take() {
            task.abort();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn python() -> PathBuf {
        let output = std::process::Command::new("uv")
            .args(["python", "find"])
            .output()
            .expect("uv is required for ACP tests");
        assert!(output.status.success());
        PathBuf::from(String::from_utf8(output.stdout).unwrap().trim())
    }

    #[tokio::test]
    async fn spawn_failure_before_start_is_confirmed() {
        let temp = tempfile::tempdir().unwrap();
        let missing = temp.path().join("missing-agent");
        let failure = match AcpProcess::spawn(&missing, &[], temp.path(), &mut None).await {
            Ok(_) => panic!("spawn unexpectedly succeeded"),
            Err(failure) => failure,
        };
        assert!(failure.cleanup_confirmed, "{}", failure.message);
    }

    #[tokio::test]
    async fn post_spawn_setup_failure_terminates_the_adapter() {
        let temp = tempfile::tempdir().unwrap();
        let script = temp.path().join("sleep_agent.py");
        std::fs::write(&script, "import time\ntime.sleep(60)\n").unwrap();
        let mut process = AcpProcess::spawn(
            &python(),
            &[script.display().to_string()],
            temp.path(),
            &mut None,
        )
        .await
        .unwrap();
        // Simulate a post-spawn setup failure: the stderr pipe is gone.
        process.child.stderr.take();
        let error = process.capture_stderr().unwrap_err();
        let failure = process
            .cleanup_failure(format!("无法读取 ACP 适配器标准错误: {error}"))
            .await;
        assert!(failure.cleanup_confirmed, "{}", failure.message);
        assert!(process.cleaned, "the adapter tree must be reaped");
    }

    #[tokio::test]
    async fn retained_containment_stays_addressable_after_handoff() {
        let temp = tempfile::tempdir().unwrap();
        let script = temp.path().join("sleep_agent.py");
        std::fs::write(&script, "import time\ntime.sleep(60)\n").unwrap();
        let mut process = AcpProcess::spawn(
            &python(),
            &[script.display().to_string()],
            temp.path(),
            &mut None,
        )
        .await
        .unwrap();
        let containment = process.take_containment().expect("containment boundary");
        drop(process);
        assert!(
            !containment
                .is_empty()
                .expect("the retained boundary is checkable"),
            "the handoff must leave the tree running for a later close to clean up"
        );
        containment.terminate().expect("retained tree terminates");
        containment
            .wait_for_empty(Duration::from_secs(5))
            .expect("retained tree is confirmed empty");
    }

    #[tokio::test]
    async fn bounded_line_reader_accepts_a_line_exactly_at_the_limit() {
        let mut reader = BoundedLineReader::new(futures::io::Cursor::new(vec![b'A'; 8]), 8);
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await.unwrap();
        assert_eq!(bytes, vec![b'A'; 8]);
    }

    #[tokio::test]
    async fn bounded_line_reader_rejects_a_line_over_the_limit() {
        let mut reader = BoundedLineReader::new(futures::io::Cursor::new(vec![b'A'; 9]), 8);
        let mut bytes = Vec::new();
        let error = reader.read_to_end(&mut bytes).await.unwrap_err();
        assert!(
            error.to_string().contains("8 字节"),
            "the read error must name the limit: {error}"
        );
    }

    #[tokio::test]
    async fn bounded_line_reader_resets_the_count_at_each_newline() {
        let mut content = vec![b'A'; 8];
        content.push(b'\n');
        content.extend_from_slice(&[b'B'; 8]);
        let mut reader = BoundedLineReader::new(futures::io::Cursor::new(content.clone()), 8);
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await.unwrap();
        assert_eq!(bytes, content);
    }

    #[tokio::test]
    async fn bounded_line_reader_accepts_a_crlf_line_exactly_at_the_limit() {
        let mut content = vec![b'A'; 8];
        content.extend_from_slice(b"\r\n");
        let mut reader = BoundedLineReader::new(futures::io::Cursor::new(content.clone()), 8);
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await.unwrap();
        assert_eq!(bytes, content);

        // The real event bound: the CRLF terminator is not content either.
        let mut content = vec![b'A'; crate::EVENT_LINE_LIMIT];
        content.extend_from_slice(b"\r\n");
        let mut reader = BoundedLineReader::new(
            futures::io::Cursor::new(content.clone()),
            crate::EVENT_LINE_LIMIT,
        );
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await.unwrap();
        assert_eq!(bytes.len(), content.len());
    }

    #[tokio::test]
    async fn bounded_line_reader_rejects_a_crlf_line_over_the_limit() {
        let mut content = vec![b'A'; 9];
        content.extend_from_slice(b"\r\n");
        let mut reader = BoundedLineReader::new(futures::io::Cursor::new(content), 8);
        let mut bytes = Vec::new();
        let error = reader.read_to_end(&mut bytes).await.unwrap_err();
        assert!(error.to_string().contains("8 字节"), "{error}");
    }

    #[tokio::test]
    async fn bounded_line_reader_counts_a_lone_cr_as_content() {
        // `\r` followed by another content byte is not a line terminator, so a
        // line at the limit plus that `\r` is over the limit.
        let mut content = vec![b'A'; 8];
        content.extend_from_slice(b"\rB");
        let mut reader = BoundedLineReader::new(futures::io::Cursor::new(content), 8);
        let mut bytes = Vec::new();
        let error = reader.read_to_end(&mut bytes).await.unwrap_err();
        assert!(error.to_string().contains("8 字节"), "{error}");

        // A stream that ends on the lone `\r` still counts it as content.
        let mut content = vec![b'A'; 8];
        content.push(b'\r');
        let mut reader = BoundedLineReader::new(futures::io::Cursor::new(content), 8);
        let mut bytes = Vec::new();
        let error = reader.read_to_end(&mut bytes).await.unwrap_err();
        assert!(error.to_string().contains("8 字节"), "{error}");
    }

    #[test]
    fn utf8_tail_start_moves_forward_to_a_character_boundary() {
        // "a中中": the 5-byte tail starts inside the first 中, so it moves
        // forward to the next character instead of splitting it.
        let content = "a中中".as_bytes();
        assert_eq!(utf8_tail_start(content, 5), 4);
        assert_eq!(&content[utf8_tail_start(content, 5)..], "中".as_bytes());

        assert_eq!(utf8_tail_start(content, 6), 1);
        assert_eq!(&content[1..], "中中".as_bytes());

        assert_eq!(utf8_tail_start(content, 7), 0);
        assert_eq!(utf8_tail_start(content, 64), 0);
    }

    #[tokio::test]
    async fn spawn_runs_the_adapter_in_the_requested_directory() {
        // The fixture writes its working directory to a relative path, which
        // only resolves inside the requested project directory.
        const FIXTURE: &str = r#"
import pathlib
import time

pathlib.Path("cwd.txt").write_text(str(pathlib.Path.cwd()), encoding="utf-8")
time.sleep(60)
"#;
        let temp = tempfile::tempdir().unwrap();
        let project = temp.path().join("project");
        std::fs::create_dir(&project).unwrap();
        let script = temp.path().join("cwd_agent.py");
        std::fs::write(&script, FIXTURE).unwrap();
        let mut process = AcpProcess::spawn(
            &python(),
            &[script.display().to_string()],
            &project,
            &mut None,
        )
        .await
        .unwrap();
        let marker = project.join("cwd.txt");
        let deadline = std::time::Instant::now() + Duration::from_secs(15);
        while !marker.exists() {
            assert!(
                std::time::Instant::now() < deadline,
                "the adapter never wrote its working directory"
            );
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let reported = std::fs::read_to_string(&marker).unwrap();
        assert_eq!(
            std::fs::canonicalize(reported.trim()).unwrap(),
            std::fs::canonicalize(&project).unwrap(),
            "the adapter must start in the project directory"
        );
        process.terminate().await.unwrap();
    }
}
