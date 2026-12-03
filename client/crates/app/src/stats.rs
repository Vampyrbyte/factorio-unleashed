//! Frame-time statistics, logged once a second: the first, rough check of smooth presentation.
//! (Exact display times from `wp_presentation` come later.)

use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};

pub struct FrameStats {
    window_start: Instant,
    intervals: Vec<f64>,
    last_frame: Option<Instant>,
    /// When the first frame was presented.
    first_frame: Option<Instant>,
    skipped: u32,
    /// Frames skipped since the last `FrameLog` row.
    skipped_row: u32,
    /// Datagram arrival to frame submission, ms, for frames that applied new messages.
    net_latency: Vec<f64>,
    /// The camera's on-screen step per frame while it moves at a steady zoom, physical pixels:
    /// before and after pixel snapping.
    pan_raw: Vec<f64>,
    pan_snapped: Vec<f64>,
}

impl FrameStats {
    pub fn new() -> Self {
        Self {
            window_start: Instant::now(),
            intervals: Vec::with_capacity(512),
            last_frame: None,
            first_frame: None,
            skipped: 0,
            skipped_row: 0,
            net_latency: Vec::new(),
            pan_raw: Vec::new(),
            pan_snapped: Vec::new(),
        }
    }

    /// Records a presented frame. Returns the time since the previous one, in seconds.
    pub fn presented(&mut self, now: Instant) -> f64 {
        let dt = self.last_frame.map_or(0.0, |t| (now - t).as_secs_f64());
        if self.last_frame.is_some() {
            self.intervals.push(dt * 1000.0);
        }
        self.first_frame.get_or_insert(now);
        self.last_frame = Some(now);
        dt
    }

    /// When the first frame was presented, if one has been.
    pub fn first_presented(&self) -> Option<Instant> {
        self.first_frame
    }

    /// Records that the frame just submitted applied messages that arrived at `received`.
    pub fn net_applied(&mut self, received: Instant, submitted: Instant) {
        self.net_latency.push((submitted - received).as_secs_f64() * 1000.0);
    }

    /// Records the camera's step this frame (physical pixels, unsnapped and snapped). Still
    /// frames are left out, so a pan's figures aren't diluted by the pauses around it.
    pub fn camera_step(&mut self, raw: f64, snapped: f64) {
        if raw > 1e-3 {
            self.pan_raw.push(raw);
            self.pan_snapped.push(snapped);
        }
    }

    pub fn skipped(&mut self) {
        self.skipped += 1;
        self.skipped_row += 1;
    }

    /// The frames skipped since the last call, for the frame log's row.
    pub fn take_skipped_row(&mut self) -> u32 {
        std::mem::take(&mut self.skipped_row)
    }

    /// Once a second, returns a summary line and starts a new window.
    pub fn report(&mut self, now: Instant) -> Option<String> {
        if now - self.window_start < Duration::from_secs(1) || self.intervals.is_empty() {
            return None;
        }
        let secs = (now - self.window_start).as_secs_f64();
        let mut v = std::mem::take(&mut self.intervals);
        v.sort_by(f64::total_cmp);
        let pct = |p: f64| v[((v.len() - 1) as f64 * p).round() as usize];
        let mut line = format!(
            "{:6.1} fps | frame ms p50 {:5.2}  p99 {:5.2}  max {:5.2} | skipped {}",
            v.len() as f64 / secs,
            pct(0.5),
            pct(0.99),
            v[v.len() - 1],
            self.skipped,
        );
        let mut n = std::mem::take(&mut self.net_latency);
        if !n.is_empty() {
            n.sort_by(f64::total_cmp);
            let q = |p: f64| n[((n.len() - 1) as f64 * p).round() as usize];
            line += &format!(" | net->frame ms p50 {:5.2}  p99 {:5.2}", q(0.5), q(0.99));
        }
        let (raw, snapped) = (std::mem::take(&mut self.pan_raw), std::mem::take(&mut self.pan_snapped));
        if raw.len() >= 2 {
            let (m, sd) = mean_sd(&raw);
            let (_, ssd) = mean_sd(&snapped);
            line += &format!(" | pan px/frame {m:5.2} sd {sd:5.3} (snapped sd {ssd:5.3}, {} frames)", raw.len());
        }
        self.window_start = now;
        self.skipped = 0;
        Some(line)
    }
}

/// The per-frame log for `--stats-csv`: a header, then one CSV row per presented frame. The
/// file is flushed when the log is dropped.
pub struct FrameLog {
    file: BufWriter<File>,
}

impl FrameLog {
    /// Creates the file at `path` and writes the header.
    pub fn create(path: &Path) -> Result<Self> {
        let file = File::create(path).with_context(|| format!("creating {}", path.display()))?;
        let mut file = BufWriter::new(file);
        writeln!(file, "t_ms,interval_ms,raw_step_px,snapped_step_px,skipped")
            .with_context(|| format!("writing {}", path.display()))?;
        Ok(Self { file })
    }

    /// Writes one frame: the time since the first frame, the interval since the previous one,
    /// the camera's raw and snapped steps (physical pixels) and the frames skipped since the
    /// last row. Write errors are ignored: a log that fails mustn't stop the client.
    pub fn row(&mut self, t_ms: f64, interval_ms: f64, raw: f64, snapped: f64, skipped: u32) {
        let _ = writeln!(self.file, "{t_ms:.3},{interval_ms:.3},{raw:.3},{snapped:.3},{skipped}");
    }
}

fn mean_sd(v: &[f64]) -> (f64, f64) {
    let mean = v.iter().sum::<f64>() / v.len() as f64;
    let var = v.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / v.len() as f64;
    (mean, var.sqrt())
}

/// The time a frame stands for, from the measured time since the last one. With vsync each
/// frame is on screen for whole refresh intervals, but the measured time wobbles with
/// scheduling; moving the camera by the wobble is judder. So under vsync it's rounded to whole
/// intervals of `refresh` seconds (a late frame still counts as the intervals it missed).
pub fn paced_dt(measured: f64, refresh: Option<f64>) -> f64 {
    match refresh {
        Some(r) if r > 0.0 => (measured / r).round().max(1.0) * r,
        _ => measured,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paced_dt_rounds_to_refresh_intervals() {
        let r = 1.0 / 240.0;
        assert_eq!(paced_dt(r * 0.8, Some(r)), r);
        assert_eq!(paced_dt(r * 1.3, Some(r)), r);
        assert_eq!(paced_dt(r * 2.1, Some(r)), 2.0 * r, "a dropped frame keeps its time");
        assert_eq!(paced_dt(0.0, Some(r)), r);
        assert_eq!(paced_dt(0.0123, None), 0.0123, "no vsync: as measured");
    }

    #[test]
    fn frame_log_writes_header_and_rows() {
        let path = std::env::temp_dir().join(format!("unleashed-frame-log-{}.csv", std::process::id()));
        {
            let mut log = FrameLog::create(&path).unwrap();
            log.row(0.0, 0.0, 0.0, 0.0, 0);
            log.row(16.667, 16.667, 6.0, 6.5, 2);
        }
        let text = std::fs::read_to_string(&path).unwrap();
        std::fs::remove_file(&path).ok();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[0], "t_ms,interval_ms,raw_step_px,snapped_step_px,skipped");
        assert_eq!(lines[1], "0.000,0.000,0.000,0.000,0");
        assert_eq!(lines[2], "16.667,16.667,6.000,6.500,2");
        assert_eq!(lines.len(), 3);
    }

    #[test]
    fn skipped_frames_are_counted_per_row() {
        let mut s = FrameStats::new();
        s.skipped();
        s.skipped();
        assert_eq!(s.take_skipped_row(), 2);
        assert_eq!(s.take_skipped_row(), 0);
        let t0 = s.window_start;
        assert!(s.first_presented().is_none());
        s.presented(t0);
        assert_eq!(s.first_presented(), Some(t0));
    }

    #[test]
    fn pan_steps_are_reported() {
        let mut s = FrameStats::new();
        let t0 = s.window_start;
        for i in 0..10 {
            s.presented(t0 + Duration::from_millis(i * 4));
            s.camera_step(6.0, if i % 2 == 0 { 6.0 } else { 7.0 });
            s.camera_step(0.0, 0.0);
        }
        let line = s.report(t0 + Duration::from_secs(2)).unwrap();
        assert!(line.contains("pan px/frame  6.00 sd 0.000 (snapped sd 0.500, 10 frames)"), "{line}");
    }
}
