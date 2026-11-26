//! Loads sprite pixels off the render thread: worker threads decode PNG files from the install
//! and cut out the rectangles asked for. Each file is decoded once per batch of requests.

use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result, ensure};

use crate::graphics::SpriteRect;
use crate::install::Install;

/// Straight-alpha RGBA8 pixels of one rectangle.
pub struct Pixels {
    pub w: u32,
    pub h: u32,
    pub rgba: Vec<u8>,
}

pub struct Loaded {
    pub rect: SpriteRect,
    pub pixels: Result<Pixels>,
}

pub struct SpriteLoader {
    jobs: Sender<(Arc<str>, Vec<SpriteRect>)>,
    results: Receiver<Loaded>,
    /// Rectangles asked for and not yet delivered.
    pending: HashMap<Arc<str>, Vec<SpriteRect>>,
}

impl SpriteLoader {
    pub fn new(install: Arc<Install>, workers: usize) -> Self {
        let (jobs, job_rx) = mpsc::channel::<(Arc<str>, Vec<SpriteRect>)>();
        let job_rx = Arc::new(Mutex::new(job_rx));
        let (result_tx, results) = mpsc::channel();
        for i in 0..workers.max(1) {
            let job_rx = job_rx.clone();
            let result_tx = result_tx.clone();
            let install = install.clone();
            std::thread::Builder::new()
                .name(format!("sprites-{i}"))
                .spawn(move || {
                    loop {
                        let job = job_rx.lock().unwrap().recv();
                        let Ok((file, rects)) = job else { return };
                        let image = load_file(&install, &file);
                        for rect in rects {
                            let pixels = match &image {
                                Ok(img) => crop(img, &rect),
                                Err(e) => Err(anyhow::anyhow!("{e:#}")),
                            };
                            if result_tx.send(Loaded { rect, pixels }).is_err() {
                                return;
                            }
                        }
                    }
                })
                .expect("starting a sprite loader thread");
        }
        Self { jobs, results, pending: HashMap::new() }
    }

    /// Asks for a rectangle. Call [`SpriteLoader::flush`] once a frame to send what was asked.
    pub fn request(&mut self, rect: SpriteRect) {
        self.pending.entry(rect.file.clone()).or_default().push(rect);
    }

    /// Sends this frame's requests to the workers, one job per file.
    pub fn flush(&mut self) {
        for (file, rects) in self.pending.drain() {
            let _ = self.jobs.send((file, rects));
        }
    }

    /// Rectangles loaded since the last call.
    pub fn poll(&self) -> Vec<Loaded> {
        self.results.try_iter().collect()
    }
}

fn load_file(install: &Install, file: &str) -> Result<image::RgbaImage> {
    let path = install.resolve(file)?;
    Ok(image::open(&path).with_context(|| format!("decoding {}", path.display()))?.to_rgba8())
}

fn crop(img: &image::RgbaImage, r: &SpriteRect) -> Result<Pixels> {
    ensure!(
        r.x + r.w <= img.width() && r.y + r.h <= img.height(),
        "{}: rectangle {}x{} at {},{} is outside the {}x{} image",
        r.file,
        r.w,
        r.h,
        r.x,
        r.y,
        img.width(),
        img.height()
    );
    let mut rgba = Vec::with_capacity((r.w * r.h * 4) as usize);
    let stride = img.width() as usize * 4;
    let raw = img.as_raw();
    for row in r.y..r.y + r.h {
        let start = row as usize * stride + r.x as usize * 4;
        rgba.extend_from_slice(&raw[start..start + r.w as usize * 4]);
    }
    Ok(Pixels { w: r.w, h: r.h, rgba })
}
