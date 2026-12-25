use std::fs;
use std::path::Path;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use gpui::{
    Context, FrameDurationSnapshot, InputLatencySnapshot, KeyDownEvent, RefreshIntervalFrames,
    Window,
};
use hdrhistogram::Histogram;

use crate::app::HeronApp;

struct Baseline {
    frames: FrameDurationSnapshot,
    input: InputLatencySnapshot,
    captured_at_unix_ms: u128,
}

static BASELINE: Mutex<Option<Baseline>> = Mutex::new(None);

fn histogram_stats(histogram: &Histogram<u64>) -> serde_json::Value {
    serde_json::json!({
        "samples": histogram.len(),
        "min_ms": histogram.min() as f64 / 1_000_000.0,
        "mean_ms": histogram.mean() / 1_000_000.0,
        "p50_ms": histogram.value_at_quantile(0.50) as f64 / 1_000_000.0,
        "p95_ms": histogram.value_at_quantile(0.95) as f64 / 1_000_000.0,
        "p99_ms": histogram.value_at_quantile(0.99) as f64 / 1_000_000.0,
        "max_ms": histogram.max() as f64 / 1_000_000.0,
        "at_least_16_7_ms": histogram.count_between(16_700_000, u64::MAX),
        "at_least_50_ms": histogram.count_between(50_000_000, u64::MAX),
    })
}

fn histogram_delta(
    current: &Histogram<u64>,
    baseline: &Histogram<u64>,
) -> Result<Histogram<u64>, String> {
    let mut delta = current.clone();
    delta
        .subtract(baseline)
        .map_err(|error| format!("cannot subtract baseline histogram: {error}"))?;
    Ok(delta)
}

fn refresh_bucket_json(bucket: &RefreshIntervalFrames) -> serde_json::Value {
    serde_json::json!({
        "refresh_interval_ms": bucket.refresh_interval.map(|interval| interval.as_secs_f64() * 1_000.0),
        "frames_drawn": bucket.frames_drawn,
        "frames_on_time": bucket.frames_on_time,
        "frames_late": bucket.frames_late,
        "frames_unmeasured": bucket.frames_unmeasured,
        "missed_refreshes": bucket.missed_refreshes,
        "input_frames_on_time": bucket.input_frames_on_time,
        "input_frames_late": bucket.input_frames_late,
        "draw_duration": histogram_stats(&bucket.draw_duration),
        "work": histogram_stats(&bucket.work),
        "input_work": histogram_stats(&bucket.input_work),
    })
}

fn frames_json(frames: &FrameDurationSnapshot) -> serde_json::Value {
    let frames_drawn = frames
        .by_refresh_interval
        .iter()
        .map(|bucket| bucket.frames_drawn)
        .sum::<u64>();
    let frames_on_time = frames
        .by_refresh_interval
        .iter()
        .map(|bucket| bucket.frames_on_time)
        .sum::<u64>();
    let frames_late = frames
        .by_refresh_interval
        .iter()
        .map(|bucket| bucket.frames_late)
        .sum::<u64>();
    let frames_unmeasured = frames
        .by_refresh_interval
        .iter()
        .map(|bucket| bucket.frames_unmeasured)
        .sum::<u64>();
    let missed_refreshes = frames
        .by_refresh_interval
        .iter()
        .map(|bucket| bucket.missed_refreshes)
        .sum::<u64>();
    let input_frames_on_time = frames
        .by_refresh_interval
        .iter()
        .map(|bucket| bucket.input_frames_on_time)
        .sum::<u64>();
    let input_frames_late = frames
        .by_refresh_interval
        .iter()
        .map(|bucket| bucket.input_frames_late)
        .sum::<u64>();
    serde_json::json!({
        "frames_drawn": frames_drawn,
        "frames_on_time": frames_on_time,
        "frames_late": frames_late,
        "frames_unmeasured": frames_unmeasured,
        "missed_refreshes": missed_refreshes,
        "input_frames_on_time": input_frames_on_time,
        "input_frames_late": input_frames_late,
        "dirty_to_present": histogram_stats(&frames.dirty_to_present_histogram),
        "draw_duration": histogram_stats(&frames.draw_duration_histogram),
        "present_interval": histogram_stats(&frames.present_interval_histogram),
        "by_refresh_interval": frames
            .by_refresh_interval
            .iter()
            .map(refresh_bucket_json)
            .collect::<Vec<_>>(),
    })
}

fn input_json(input: &InputLatencySnapshot) -> serde_json::Value {
    let events = &input.events_per_frame_histogram;
    serde_json::json!({
        "latency": histogram_stats(&input.latency_histogram),
        "events_per_frame": histogram_stats(events),
        "event_counts": {
            "samples": events.len(),
            "total": events.iter_recorded().map(|entry| entry.value_iterated_to() * entry.count_at_value()).sum::<u64>(),
            "p50": events.value_at_quantile(0.50),
            "p95": events.value_at_quantile(0.95),
            "max": events.max(),
        },
        "mid_draw_events_dropped": input.mid_draw_events_dropped,
    })
}

fn report_json(
    phase: &str,
    frames: serde_json::Value,
    input: serde_json::Value,
    baseline: serde_json::Value,
) -> serde_json::Value {
    serde_json::json!({
        "schema": 1,
        "capture": "gpui-window-profiler",
        "phase": phase,
        "baseline": baseline,
        "frames": frames,
        "input": input,
    })
}

fn capture_delta(
    baseline: &Baseline,
    frames: &FrameDurationSnapshot,
    input: &InputLatencySnapshot,
) -> Result<(serde_json::Value, serde_json::Value), String> {
    let mut dirty_to_present = frames.dirty_to_present_histogram.clone();
    let mut draw_duration = frames.draw_duration_histogram.clone();
    let mut present_interval = frames.present_interval_histogram.clone();
    dirty_to_present
        .subtract(&baseline.frames.dirty_to_present_histogram)
        .map_err(|error| format!("cannot subtract dirty-to-present histogram: {error}"))?;
    draw_duration
        .subtract(&baseline.frames.draw_duration_histogram)
        .map_err(|error| format!("cannot subtract draw-duration histogram: {error}"))?;
    present_interval
        .subtract(&baseline.frames.present_interval_histogram)
        .map_err(|error| format!("cannot subtract present-interval histogram: {error}"))?;
    let by_refresh_interval = frames
        .by_refresh_interval
        .iter()
        .map(|bucket| match bucket.refresh_interval {
            Some(interval) => baseline
                .frames
                .by_refresh_interval
                .iter()
                .find(|earlier| earlier.refresh_interval == Some(interval))
                .map_or_else(|| bucket.clone(), |earlier| bucket.since(earlier)),
            None => baseline
                .frames
                .by_refresh_interval
                .iter()
                .find(|earlier| earlier.refresh_interval.is_none())
                .map_or_else(|| bucket.clone(), |earlier| bucket.since(earlier)),
        })
        .collect::<Vec<_>>();
    let delta_frames = FrameDurationSnapshot {
        dirty_to_present_histogram: dirty_to_present,
        draw_duration_histogram: draw_duration,
        present_interval_histogram: present_interval,
        by_refresh_interval,
    };
    let delta_input = InputLatencySnapshot {
        latency_histogram: histogram_delta(
            &input.latency_histogram,
            &baseline.input.latency_histogram,
        )?,
        events_per_frame_histogram: histogram_delta(
            &input.events_per_frame_histogram,
            &baseline.input.events_per_frame_histogram,
        )?,
        mid_draw_events_dropped: input
            .mid_draw_events_dropped
            .saturating_sub(baseline.input.mid_draw_events_dropped),
    };
    Ok((frames_json(&delta_frames), input_json(&delta_input)))
}

fn baseline_path(path: &Path) -> std::path::PathBuf {
    let stem = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("performance");
    let extension = path.extension().and_then(|extension| extension.to_str());
    let name = match extension {
        Some(extension) => format!("{stem}.baseline.{extension}"),
        None => format!("{stem}.baseline"),
    };
    path.with_file_name(name)
}

fn write_json_atomic(path: &Path, report: &serde_json::Value) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let bytes = serde_json::to_vec_pretty(report)
        .map_err(|error| std::io::Error::other(error.to_string()))?;
    let temporary = path.with_extension("json.tmp");
    fs::write(&temporary, bytes)?;
    fs::rename(temporary, path)
}

fn unix_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis())
        .unwrap_or_default()
}

fn write_snapshot(window: &Window, path: &Path) {
    let frames = window.frame_duration_snapshot();
    let input = window.input_latency_snapshot();
    let mut baseline = match BASELINE.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };
    if baseline.is_none() {
        let captured_at_unix_ms = unix_ms();
        let report = report_json(
            "baseline",
            frames_json(&frames),
            input_json(&input),
            serde_json::json!({
                "kind": "cumulative",
                "captured_at_unix_ms": captured_at_unix_ms,
            }),
        );
        if let Err(error) = write_json_atomic(&baseline_path(path), &report) {
            eprintln!("failed to write GPUI performance baseline: {error}");
        }
        *baseline = Some(Baseline {
            frames,
            input,
            captured_at_unix_ms,
        });
        return;
    }
    let baseline = baseline.as_ref().expect("baseline was checked above");
    match capture_delta(baseline, &frames, &input) {
        Ok((delta_frames, delta_input)) => {
            let report = report_json(
                "delta",
                delta_frames,
                delta_input,
                serde_json::json!({
                    "kind": "delta",
                    "captured_at_unix_ms": baseline.captured_at_unix_ms,
                    "elapsed_ms": unix_ms().saturating_sub(baseline.captured_at_unix_ms),
                }),
            );
            if let Err(error) = write_json_atomic(path, &report) {
                eprintln!("failed to write GPUI performance delta: {error}");
            }
        }
        Err(error) => {
            eprintln!("failed to compute GPUI performance delta: {error}");
        }
    }
}

pub fn handle_key(event: &KeyDownEvent, window: &mut Window, _cx: &mut Context<HeronApp>) -> bool {
    if !event.keystroke.key.eq_ignore_ascii_case("f12") {
        return false;
    }
    let modifiers = event.keystroke.modifiers;
    if let Some(path) = std::env::var_os("HERON_GPUI_PERF_REPORT") {
        let directed_probe = modifiers == gpui::Modifiers::default()
            && std::env::var("HERON_GPUI_DESK_PROBE").as_deref() == Ok("1");
        if directed_probe && BASELINE.lock().is_ok_and(|baseline| baseline.is_none()) {
            window.on_next_frame(move |window, _| {
                window.on_next_frame(move |window, _| write_snapshot(window, Path::new(&path)));
            });
            return true;
        }
        if directed_probe || (modifiers.control && modifiers.shift) {
            write_snapshot(window, Path::new(&path));
            return true;
        }
    }
    modifiers.control && modifiers.shift
}
