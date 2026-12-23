//! Background decoding of pictures: a pool of low-priority threads takes
//! requests (a picture at a tier) and hands back pixels. The main thread
//! decides what to ask for and when to put results on the walls
//! (`palace.rs`); this module only decodes.
//!
//! Newer requests for the same picture replace older queued ones, and the
//! queue is served nearest-first by the priority the caller gives.

use crate::images::{self, Tier};
use crate::library::Kind;
use image::RgbaImage;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex};

/// What to decode.
#[derive(Clone, Debug)]
pub struct Request {
    /// The caller's key for the picture (a media index).
    pub key: usize,
    pub tier: Tier,
    /// Lower is sooner.
    pub priority: f32,
    pub path: PathBuf,
    pub rel: PathBuf,
    pub kind: Kind,
    pub bytes: u64,
    pub time: i64,
}

pub struct Done {
    pub key: usize,
    pub tier: Tier,
    pub result: Result<RgbaImage, String>,
}

#[derive(Default)]
struct Shared {
    queue: HashMap<usize, Request>,
    busy: usize,
    done: Vec<Done>,
    stop: bool,
}

pub struct Loader {
    shared: Arc<(Mutex<Shared>, Condvar)>,
}

impl Loader {
    pub fn new(cache: PathBuf) -> Loader {
        let threads = std::thread::available_parallelism().map_or(2, |n| n.get().saturating_sub(1)).clamp(1, 6);
        let shared = Arc::new((Mutex::new(Shared::default()), Condvar::new()));
        for i in 0..threads {
            let shared = shared.clone();
            let cache = cache.clone();
            engine::parallel::spawn_background(format!("picture-loader-{i}"), move || work(&shared, &cache)).expect("cannot start a picture loader thread");
        }
        Loader { shared }
    }

    /// Ask for a picture; replaces a queued request for the same key.
    pub fn request(&self, r: Request) {
        let (lock, cv) = &*self.shared;
        let mut s = lock.lock().expect("loader lock");
        s.queue.insert(r.key, r);
        cv.notify_one();
    }

    /// Forget a queued (not yet started) request.
    pub fn cancel(&self, key: usize) {
        let (lock, _) = &*self.shared;
        lock.lock().expect("loader lock").queue.remove(&key);
    }

    pub fn take_done(&self) -> Vec<Done> {
        let (lock, _) = &*self.shared;
        std::mem::take(&mut lock.lock().expect("loader lock").done)
    }

    /// Queued plus in progress.
    pub fn pending(&self) -> usize {
        let (lock, _) = &*self.shared;
        let s = lock.lock().expect("loader lock");
        s.queue.len() + s.busy
    }

    /// Block until nothing is queued or running (verify runs: the same
    /// frames every time, whatever the machine's speed).
    pub fn wait_idle(&self) {
        let (lock, cv) = &*self.shared;
        let mut s = lock.lock().expect("loader lock");
        while !s.queue.is_empty() || s.busy > 0 {
            s = cv.wait(s).expect("loader lock");
        }
    }
}

impl Drop for Loader {
    fn drop(&mut self) {
        let (lock, cv) = &*self.shared;
        lock.lock().expect("loader lock").stop = true;
        cv.notify_all();
    }
}

fn work(shared: &Arc<(Mutex<Shared>, Condvar)>, cache: &std::path::Path) {
    let (lock, cv) = &**shared;
    loop {
        let req = {
            let mut s = lock.lock().expect("loader lock");
            loop {
                if s.stop {
                    return;
                }
                let best = s.queue.values().min_by(|a, b| a.priority.total_cmp(&b.priority).then(a.key.cmp(&b.key))).map(|r| r.key);
                if let Some(k) = best {
                    s.busy += 1;
                    break s.queue.remove(&k).expect("queued request");
                }
                s = cv.wait(s).expect("loader lock");
            }
        };
        let result = crate::guard::catch(|| images::load(&req.path, req.kind, cache, &req.rel, req.bytes, req.time, req.tier));
        let mut s = lock.lock().expect("loader lock");
        s.busy -= 1;
        s.done.push(Done { key: req.key, tier: req.tier, result });
        cv.notify_all();
    }
}
