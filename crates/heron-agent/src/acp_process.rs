use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_process::{Child, ChildStdin, ChildStdout};
use futures::AsyncReadExt;
use heron_process::Containment;

const CLEANUP_TIMEOUT: Duration = Duration::from_secs(5);
const STDERR_WAIT_TIMEOUT: Duration = Duration::from_secs(1);
const STDERR_TAIL_BYTES: usize = 64 * 1024;

/// An ACP adapter process whose descendants remain in one containment
/// boundary. The protocol transport is built from its piped stdio, so this
/// type owns only lifecycle and stderr.
pub(crate) struct AcpProcess {
    child: Child,
    containment: Containment,
    stderr: Arc<Mutex<String>>,
    stderr_task: Option<tokio::task::JoinHandle<()>>,
    cleaned: bool,
}

impl AcpProcess {
    pub(crate) fn spawn(program: &Path, args: &[String]) -> Result<Self, String> {
        let mut command = Command::new(program);
        command
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        Containment::prepare(&mut command);
        let mut command = async_process::Command::from(command);
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command
            .spawn()
            .map_err(|error| format!("无法启动 ACP 适配器 {}: {error}", program.display()))?;
        let containment = match Containment::attach(child.id()) {
            Ok(containment) => containment,
            Err(error) => {
                let _ = child.kill();
                return Err(format!("无法隔离 ACP 适配器进程: {error}"));
            }
        };
        let stderr_pipe = child
            .stderr
            .take()
            .ok_or_else(|| "无法读取 ACP 适配器标准错误".to_string())?;
        let stderr = Arc::new(Mutex::new(String::new()));
        let sink = stderr.clone();
        let stderr_task = tokio::spawn(async move {
            let mut pipe = stderr_pipe;
            let mut bytes = Vec::new();
            let mut chunk = [0u8; 8192];
            loop {
                match pipe.read(&mut chunk).await {
                    Ok(0) | Err(_) => break,
                    Ok(read) => {
                        bytes.extend_from_slice(&chunk[..read]);
                        if bytes.len() > STDERR_TAIL_BYTES {
                            bytes.drain(..bytes.len() - STDERR_TAIL_BYTES);
                        }
                    }
                }
            }
            if let Ok(mut sink) = sink.lock() {
                *sink = String::from_utf8_lossy(&bytes).to_string();
            }
        });
        Ok(Self {
            child,
            containment,
            stderr,
            stderr_task: Some(stderr_task),
            cleaned: false,
        })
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

    pub(crate) async fn terminate(&mut self) -> Result<(), String> {
        if self.cleaned {
            return Ok(());
        }
        let terminated = self
            .containment
            .terminate()
            .map_err(|error| error.to_string());
        if !matches!(
            tokio::time::timeout(CLEANUP_TIMEOUT, self.child.status()).await,
            Ok(Ok(_))
        ) {
            let _ = self.child.kill();
            let _ = tokio::time::timeout(CLEANUP_TIMEOUT, self.child.status()).await;
        }
        let empty = self
            .containment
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
        self.cleaned = terminated.is_ok() && empty.is_ok();
        match (terminated, empty) {
            (Err(error), Err(empty)) => Err(format!("{error}; {empty}")),
            (Err(error), Ok(())) => Err(error),
            (Ok(()), Err(empty)) => Err(empty),
            (Ok(()), Ok(())) => Ok(()),
        }
    }
}

impl Drop for AcpProcess {
    fn drop(&mut self) {
        if !self.cleaned {
            let _ = self.containment.terminate();
        }
        if let Some(task) = self.stderr_task.take() {
            task.abort();
        }
    }
}
