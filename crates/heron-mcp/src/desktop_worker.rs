//! 桌面侧的 MCP 连接线程：把界面上的指令交给 DesktopChannel，再把回执排进事件队列。
//!
//! 这里不碰任何绘制，只做线程编排与事件搬运；界面文案通过 `ErrorMessage` 注入，
//! 免得把中文提示语固化在协议层。

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use crate::desktop::{DesktopChannel, DesktopMaterial, DesktopSnapshot};
use crate::selection_task::SelectionTask;

/// 把通道错误翻译成界面文案的函数。
pub type ErrorMessage = fn(&str) -> String;

pub enum McpCommand {
    Dispatch(Box<SelectionTask>, Option<DesktopMaterial>),
    CancelTask(String),
    Share {
        request_id: String,
        rows: Vec<DesktopMaterial>,
        message: String,
    },
    Decline {
        request_id: String,
    },
    Disconnect,
    Shutdown,
}

#[allow(clippy::large_enum_variant)] // debt: 变体装箱评估
pub enum McpEvent {
    Task {
        runtime: u64,
        job: Option<Box<SelectionTask>>,
    },
    Snapshot {
        runtime: u64,
        snapshot: DesktopSnapshot,
    },
    Sent {
        runtime: u64,
        request_id: Option<String>,
        message: String,
    },
    OperationError {
        runtime: u64,
        message: String,
    },
    Disconnected {
        runtime: u64,
        message: String,
    },
    Failed {
        runtime: u64,
        message: String,
    },
}

pub struct McpWorker {
    pub commands: Sender<McpCommand>,
    pub events: Arc<Mutex<VecDeque<McpEvent>>>,
    pub stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

struct _UnusedWorker {
    commands: Sender<McpCommand>,
    events: Arc<Mutex<VecDeque<McpEvent>>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl McpWorker {
    pub fn stop(mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = self.commands.send(McpCommand::Shutdown);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn push_event(events: &Arc<Mutex<VecDeque<McpEvent>>>, event: McpEvent) {
    let mut queue = events
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    queue.push_back(event);
}

fn worker_loop(
    mut channel: DesktopChannel,
    commands: Receiver<McpCommand>,
    events: Arc<Mutex<VecDeque<McpEvent>>>,
    stop: Arc<AtomicBool>,
    runtime: u64,
    describe: ErrorMessage,
) {
    loop {
        if stop.load(Ordering::SeqCst) {
            if channel.connected() && !channel.ended() {
                let _ = channel.disconnect();
            }
            break;
        }
        match commands.recv_timeout(Duration::from_millis(100)) {
            Ok(McpCommand::Dispatch(job, share)) => {
                let dispatch = match share {
                    None => channel.dispatch_selection(&job),
                    Some(row) => channel.share_analysis(&job, row),
                };
                let event = match dispatch {
                    Ok(()) => McpEvent::Task {
                        runtime,
                        job: Some(job),
                    },
                    Err(error) => McpEvent::OperationError {
                        runtime,
                        message: describe(&error),
                    },
                };
                push_event(&events, event);
            }
            Ok(McpCommand::CancelTask(id)) => {
                let event = match channel.cancel_job(&id) {
                    Ok(()) => McpEvent::Task { runtime, job: None },
                    Err(error) => McpEvent::OperationError {
                        runtime,
                        message: describe(&error),
                    },
                };
                push_event(&events, event);
            }
            Ok(McpCommand::Share {
                request_id,
                rows,
                message,
            }) => match channel.share(&request_id, &rows) {
                Ok(()) => push_event(
                    &events,
                    McpEvent::Sent {
                        runtime,
                        request_id: Some(request_id),
                        message,
                    },
                ),
                Err(error) => push_event(
                    &events,
                    McpEvent::OperationError {
                        runtime,
                        message: describe(&error),
                    },
                ),
            },
            Ok(McpCommand::Decline { request_id }) => match channel.decline(&request_id) {
                Ok(()) => push_event(
                    &events,
                    McpEvent::Sent {
                        runtime,
                        request_id: Some(request_id),
                        message: "本次未分享资料。".to_string(),
                    },
                ),
                Err(error) => push_event(
                    &events,
                    McpEvent::OperationError {
                        runtime,
                        message: describe(&error),
                    },
                ),
            },
            Ok(McpCommand::Disconnect) => {
                if channel.connected() && !channel.ended() {
                    if let Err(error) = channel.disconnect() {
                        push_event(
                            &events,
                            McpEvent::OperationError {
                                runtime,
                                message: describe(&error),
                            },
                        );
                        continue;
                    }
                }
                push_event(
                    &events,
                    McpEvent::Disconnected {
                        runtime,
                        message: "已断开资料连接。".to_string(),
                    },
                );
                break;
            }
            Ok(McpCommand::Shutdown) => {
                if channel.connected() && !channel.ended() {
                    let _ = channel.disconnect();
                }
                break;
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        let polled = channel.poll();
        match polled {
            Ok(Some(snapshot)) => push_event(&events, McpEvent::Snapshot { runtime, snapshot }),
            Ok(None) => {}
            Err(error) => {
                push_event(
                    &events,
                    McpEvent::Failed {
                        runtime,
                        message: describe(&error),
                    },
                );
                break;
            }
        }
    }
}

pub fn spawn(
    channel: DesktopChannel,
    runtime: u64,
    describe: ErrorMessage,
) -> Result<McpWorker, String> {
    let (command_tx, command_rx) = mpsc::channel();
    let events = Arc::new(Mutex::new(VecDeque::new()));
    let stop = Arc::new(AtomicBool::new(false));
    let thread_events = events.clone();
    let thread_stop = stop.clone();
    let thread = thread::Builder::new()
        .name("heron-mcp-desktop".to_string())
        .spawn(move || {
            worker_loop(
                channel,
                command_rx,
                thread_events,
                thread_stop,
                runtime,
                describe,
            );
        })
        .map_err(|error| format!("无法启动 MCP 连接线程：{error}"))?;
    Ok(McpWorker {
        commands: command_tx,
        events,
        stop,
        thread: Some(thread),
    })
}
