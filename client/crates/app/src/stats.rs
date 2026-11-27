//! Frame-time statistics, logged once a second: the first, rough check of smooth presentation.
//! (Exact display times from `wp_presentation` come later.)

use std::time::{Duration, Instant};

pub struct FrameStats {
    window_start: Instant,
    intervals: Vec<f64>,
    last_frame: Option<Instant>,
    skipped: u32,
    /// Datagram arrival to frame submission, ms, for frames that applied new messages.
    net_latency: Vec<f64>,
}

impl FrameStats {
    pub fn new() -> Self {
        Self {
            window_start: Instant::now(),
            intervals: Vec::with_capacity(512),
            last_frame: None,
            skipped: 0,
            net_latency: Vec::new(),
        }
    }

    /// Records a presented frame. Returns the time since the previous one, in seconds.
    pub fn presented(&mut self, now: Instant) -> f64 {
        let dt = self.last_frame.map_or(0.0, |t| (now - t).as_secs_f64());
        if self.last_frame.is_some() {
            self.intervals.push(dt * 1000.0);
        }
        self.last_frame = Some(now);
        dt
    }

    /// Records that the frame just submitted applied messages that arrived at `received`.
    pub fn net_applied(&mut self, received: Instant, submitted: Instant) {
        self.net_latency.push((submitted - received).as_secs_f64() * 1000.0);
    }

    pub fn skipped(&mut self) {
        self.skipped += 1;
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
        self.window_start = now;
        self.skipped = 0;
        Some(line)
    }
}
