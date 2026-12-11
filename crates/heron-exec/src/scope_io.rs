//! Bounded capture of `systemctl` output.
//!
//! `systemctl` is started with piped stdout and stderr. A descendant that
//! inherited those pipes keeps them open after the direct child exits, so a
//! plain `read_to_end` after `try_wait` can block forever. Every captured
//! stream is read on its own thread under a byte bound and delivered through
//! a channel; the caller collects with a timeout and never joins the reader.

use std::io::Read;
use std::process::Child;
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use super::POLL_INTERVAL;

/// Bound for collecting one captured stream after the direct child exited.
pub(super) const READER_TIMEOUT: Duration = Duration::from_millis(200);

/// Read a captured stream on its own thread and deliver it through a channel.
///
/// The read stops one byte past `limit`, so a stream that never ends cannot
/// grow the buffer without bound; that probe byte only detects a longer
/// stream and is discarded before delivery, so a delivered stream is at most
/// `limit` bytes. A reader that has not delivered within [`READER_TIMEOUT`] is
/// abandoned by the collector instead of joined.
pub(super) fn spawn_reader<R: Read + Send + 'static>(
    mut pipe: R,
    limit: usize,
) -> Receiver<Vec<u8>> {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let mut bytes = super::read_at_most(&mut pipe, limit).unwrap_or_default();
        bytes.truncate(limit);
        let _ = sender.send(bytes);
    });
    receiver
}

/// Collect one captured stream within `timeout`, defaulting to empty when a
/// descendant holds the pipe or the reader is slow.
pub(super) fn collect(receiver: Option<Receiver<Vec<u8>>>, timeout: Duration) -> Vec<u8> {
    receiver
        .and_then(|receiver| receiver.recv_timeout(timeout).ok())
        .unwrap_or_default()
}

/// Wait up to `timeout` for a child to exit and be reaped.
///
/// Returns false when the child is still running or the wait failed. The
/// process must already have been killed when this is used on a timeout path;
/// a killed child can still refuse to exit, and the caller must not block on
/// it forever.
pub(super) fn wait_bounded(child: &mut Child, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => return true,
            Ok(None) => {}
            Err(_) => return false,
        }
        if Instant::now() >= deadline {
            return false;
        }
        thread::sleep(POLL_INTERVAL);
    }
}
