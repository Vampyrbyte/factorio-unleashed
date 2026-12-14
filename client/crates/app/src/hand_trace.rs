//! `--hand-trace`: a CSV of every drawn inserter hand, per frame, and every new hand event applied.
//! It is a measurement tool: it compares the client's hands with the game's per-tick hand log
//! (`tools/capture/hand_trace.py`). Nothing here changes what is drawn.

use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;
use std::time::Instant;

use anyhow::{Context, Result};

use crate::inserters::Event;

/// The hand trace's file. Rows are flushed once per `scene()` call and when the client exits.
pub struct HandTrace {
    file: BufWriter<File>,
    start: Instant,
}

impl HandTrace {
    /// Creates the file at `path` and writes the header.
    pub fn create(path: &Path) -> Result<Self> {
        let file = File::create(path).with_context(|| format!("creating {}", path.display()))?;
        let mut file = BufWriter::new(file);
        writeln!(file, "row,wall_ms,t,world_tick,unit,a,b,c").with_context(|| format!("writing {}", path.display()))?;
        Ok(Self { file, start: Instant::now() })
    }

    /// Writes one drawn hand: the animation time in ticks, the game's tick, the inserter's unit,
    /// the hand's position in tiles and how far it is lifted. Write errors are ignored: a trace
    /// that fails mustn't stop the client.
    pub fn frame(&mut self, ticks: f64, world_tick: u64, unit: u64, pos: [f64; 2], lift: f64) {
        let wall_ms = self.wall_ms();
        let [x, y] = pos;
        let _ = writeln!(self.file, "f,{wall_ms:.3},{ticks:.4},{world_tick},{unit},{x:.4},{y:.4},{lift:.4}");
    }

    /// Writes one new `ie` event applied to an inserter's hand: its kind, its tick, the game's tick
    /// when it was applied, and the hand's position after it.
    pub fn event(&mut self, world_tick: u64, unit: u64, e: &Event) {
        let wall_ms = self.wall_ms();
        let [hx, hy] = e.hand;
        let _ = writeln!(self.file, "e,{wall_ms:.3},{},{world_tick},{unit},{},{hx:.4},{hy:.4}", e.tick, e.kind);
    }

    /// Flushes the buffer. Errors are ignored, as for the rows.
    pub fn flush(&mut self) {
        let _ = self.file.flush();
    }

    /// Milliseconds since the trace was created.
    fn wall_ms(&self) -> f64 {
        self.start.elapsed().as_secs_f64() * 1000.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_frame_and_event_rows() {
        let path = std::env::temp_dir().join(format!("hand-trace-test-{}.csv", std::process::id()));
        {
            let mut trace = HandTrace::create(&path).unwrap();
            trace.frame(100.25, 101, 7, [1.5, -2.0], 0.5);
            trace.event(101, 7, &Event { kind: 7, tick: 99, a: 0, b: 0, c: 0, hand: [1.25, -2.5], belt: 0 });
            trace.flush();
        }
        let text = std::fs::read_to_string(&path).unwrap();
        std::fs::remove_file(&path).ok();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0], "row,wall_ms,t,world_tick,unit,a,b,c");
        assert!(lines[1].starts_with("f,"), "{}", lines[1]);
        assert!(lines[1].ends_with(",100.2500,101,7,1.5000,-2.0000,0.5000"), "{}", lines[1]);
        assert!(lines[2].starts_with("e,"), "{}", lines[2]);
        assert!(lines[2].ends_with(",99,101,7,7,1.2500,-2.5000"), "{}", lines[2]);
    }
}
