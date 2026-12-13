//! Playing a video on its wall: frames into a texture the Engine rewrites
//! in place (`World::update_texture_rgba`), sound through a `LiveSound`
//! that follows the screen. The sound is the clock: a frame shows once the
//! sound has played up to its time, so picture and sound stay together.
//! Videos without sound (or past its end) run on the frame clock.
//!
//! Decoding uses Windows Media Foundation: the codecs Windows already has
//! (H.264, AAC; HEVC with Microsoft's HEVC extension, as iPhones record),
//! nothing to download or ship. Two readers on the file, one for frames
//! and one for sound, each on its own thread, so neither waits for the
//! other. Elsewhere `Player::open` says playback needs Windows for now.

use std::collections::VecDeque;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};

#[cfg_attr(not(windows), allow(dead_code))] // used by the Windows decoder
/// Frames larger than this on their long side are halved (4K phone video
/// would be 33 MB a frame to the card; a wall never needs it).
pub const MAX_SIDE: u32 = 1920;
/// Decoded frames held ahead of the clock.
const AHEAD: usize = 3;

/// One decoded frame: its time in seconds and upright RGBA pixels.
pub struct Frame {
    pub t: f64,
    pub rgba: Vec<u8>,
}

#[cfg_attr(not(windows), allow(dead_code))] // used by the Windows decoder
enum Msg {
    Frame(Frame),
    End,
    Failed(String),
}

#[derive(Default)]
struct Shared {
    paused: AtomicBool,
    stop: AtomicBool,
    /// Sound frames played (the clock), and whether the sound has ended.
    played: AtomicU64,
    sound_done: AtomicBool,
    /// Interleaved stereo samples waiting to be played.
    ring: Mutex<VecDeque<f32>>,
}

pub struct Player {
    /// The frames' size (upright, after halving): the texture's size.
    pub width: u32,
    pub height: u32,
    rx: mpsc::Receiver<Msg>,
    next: Option<Frame>,
    shared: Arc<Shared>,
    rate: Option<u32>,
    clock: f64,
    /// The sound stopped moving the clock on (no sound device): frames
    /// run on their own clock from then on.
    free_running: bool,
    frames_done: bool,
    /// Why the frames stopped early, when they did.
    pub error: Option<String>,
}

/// The video's sound, for `World::play_live`.
pub struct Sound {
    rate: u32,
    shared: Arc<Shared>,
}

impl engine::audio::LiveSound for Sound {
    fn rate(&self) -> u32 {
        self.rate
    }

    fn fill(&mut self, out: &mut [f32]) -> bool {
        let s = &self.shared;
        if s.stop.load(Ordering::Relaxed) {
            return false;
        }
        if s.paused.load(Ordering::Relaxed) {
            return true;
        }
        // Never wait on the audio thread: a busy ring plays silence once.
        if let Ok(mut ring) = s.ring.try_lock() {
            let n = out.len().min(ring.len()) & !1;
            for (o, v) in out.iter_mut().zip(ring.drain(..n)) {
                *o = v;
            }
            s.played.fetch_add(n as u64 / 2, Ordering::Relaxed);
            if ring.is_empty() && s.sound_done.load(Ordering::Relaxed) {
                return false;
            }
        }
        true
    }
}

impl Player {
    /// Start decoding the video at `path`, stored `turn` quarter turns off
    /// upright (`mov::MovInfo::turn`). Returns the player and its sound
    /// (`None` for a silent video).
    pub fn open(path: &Path, turn: u8) -> Result<(Player, Option<Sound>), String> {
        let shared = Arc::new(Shared::default());
        let (tx, rx) = mpsc::sync_channel(AHEAD);
        let (width, height) = imp::start_frames(path, turn, tx, shared.clone())?;
        let rate = imp::start_sound(path, shared.clone());
        let player = Player { width, height, rx, next: None, shared: shared.clone(), rate, clock: 0.0, free_running: false, frames_done: false, error: None };
        Ok((player, rate.map(|rate| Sound { rate, shared })))
    }

    pub fn paused(&self) -> bool {
        self.shared.paused.load(Ordering::Relaxed)
    }

    pub fn set_paused(&mut self, paused: bool) {
        self.shared.paused.store(paused, Ordering::Relaxed);
    }

    fn sound_over(&self) -> bool {
        self.rate.is_none() || (self.shared.sound_done.load(Ordering::Relaxed) && self.shared.ring.lock().map_or(true, |r| r.is_empty()))
    }

    /// Move the clock on by `dt` and return the newest frame now due.
    pub fn tick(&mut self, dt: f32) -> Option<Vec<u8>> {
        if !self.paused() {
            self.clock += dt as f64;
        }
        if let (Some(rate), false, false) = (self.rate, self.sound_over(), self.free_running) {
            let heard = self.shared.played.load(Ordering::Relaxed) as f64 / rate as f64;
            if self.clock - heard > 0.5 {
                self.free_running = true;
            } else {
                self.clock = heard;
            }
        }
        let mut due = None;
        loop {
            if self.next.is_none() && !self.frames_done {
                match self.rx.try_recv() {
                    Ok(Msg::Frame(f)) => self.next = Some(f),
                    Ok(Msg::End) | Err(mpsc::TryRecvError::Disconnected) => self.frames_done = true,
                    Ok(Msg::Failed(e)) => {
                        self.error = Some(e);
                        self.frames_done = true;
                    }
                    Err(mpsc::TryRecvError::Empty) => {}
                }
            }
            match &self.next {
                Some(f) if f.t <= self.clock => due = self.next.take().map(|f| f.rgba),
                _ => break,
            }
        }
        due
    }

    /// Every frame shown and the sound played out.
    pub fn ended(&self) -> bool {
        self.frames_done && self.next.is_none() && self.sound_over()
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
    }
}

#[cfg_attr(not(windows), allow(dead_code))] // used by the Windows decoder
/// How many times to halve a `w` x `h` frame to fit [`MAX_SIDE`].
pub fn shrink_steps(w: u32, h: u32) -> u32 {
    let mut s = 0;
    while w.max(h) >> s > MAX_SIDE {
        s += 1;
    }
    s
}

#[cfg_attr(not(windows), allow(dead_code))] // used by the Windows decoder
/// The upright size of a `w` x `h` stored frame.
pub fn out_size(w: u32, h: u32, turn: u8, steps: u32) -> (u32, u32) {
    let (w, h) = ((w >> steps).max(1), (h >> steps).max(1));
    if turn % 2 == 1 {
        (h, w)
    } else {
        (w, h)
    }
}

#[cfg_attr(not(windows), allow(dead_code))] // used by the Windows decoder
/// Top-down BGRX rows (as Windows decodes them) to upright RGBA: halved
/// `steps` times (box filter), then turned `turn` quarter turns clockwise.
pub fn convert(bgrx: &[u8], w: u32, h: u32, turn: u8, steps: u32) -> Vec<u8> {
    let (w, h) = (w as usize, h as usize);
    let k = 1usize << steps;
    let (sw, sh) = ((w / k).max(1), (h / k).max(1));
    let mut small = vec![0u8; sw * sh * 4];
    for y in 0..sh {
        for x in 0..sw {
            let mut acc = [0u32; 3];
            for dy in 0..k.min(h) {
                let row = ((y * k + dy).min(h - 1)) * w;
                for dx in 0..k.min(w) {
                    let p = (row + (x * k + dx).min(w - 1)) * 4;
                    acc[0] += bgrx[p + 2] as u32;
                    acc[1] += bgrx[p + 1] as u32;
                    acc[2] += bgrx[p] as u32;
                }
            }
            let n = (k.min(h) * k.min(w)) as u32;
            let o = (y * sw + x) * 4;
            small[o] = (acc[0] / n) as u8;
            small[o + 1] = (acc[1] / n) as u8;
            small[o + 2] = (acc[2] / n) as u8;
            small[o + 3] = 255;
        }
    }
    if turn.is_multiple_of(4) {
        return small;
    }
    let (ow, oh) = if turn % 2 == 1 { (sh, sw) } else { (sw, sh) };
    let mut out = vec![0u8; small.len()];
    for y in 0..sh {
        for x in 0..sw {
            // Where stored pixel (x, y) lands after the turn.
            let (nx, ny) = match turn % 4 {
                1 => (sh - 1 - y, x),
                2 => (sw - 1 - x, sh - 1 - y),
                _ => (y, sw - 1 - x),
            };
            let (i, o) = ((y * sw + x) * 4, (ny * ow + nx) * 4);
            out[o..o + 4].copy_from_slice(&small[i..i + 4]);
        }
    }
    debug_assert_eq!(ow * oh * 4, out.len());
    out
}

#[cfg(not(windows))]
mod imp {
    use super::*;

    pub fn start_frames(_path: &Path, _turn: u8, _tx: mpsc::SyncSender<Msg>, _shared: Arc<Shared>) -> Result<(u32, u32), String> {
        Err("video playback needs Windows for now".into())
    }

    pub fn start_sound(_path: &Path, _shared: Arc<Shared>) -> Option<u32> {
        None
    }
}

#[cfg(windows)]
mod imp {
    use super::*;
    use windows::core::{Interface, HSTRING};
    use windows::Win32::Foundation::BOOL;
    use windows::Win32::Media::MediaFoundation::*;
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

    const VIDEO: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
    const AUDIO: u32 = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;
    const ALL: u32 = MF_SOURCE_READER_ALL_STREAMS.0 as u32;

    /// Media Foundation for this thread; shut down when dropped.
    struct Mf;
    impl Mf {
        fn start() -> Result<Mf, String> {
            // SAFETY: per-thread COM and MF start-up, balanced in Drop.
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                MFStartup(MF_VERSION, MFSTARTUP_LITE).map_err(|e| format!("Media Foundation did not start: {e}"))?;
            }
            Ok(Mf)
        }
    }
    impl Drop for Mf {
        fn drop(&mut self) {
            // SAFETY: matches the MFStartup in Mf::start.
            unsafe {
                let _ = MFShutdown();
            }
        }
    }

    /// A reader of one stream of `path`, decoding to `subtype`.
    unsafe fn reader(
        path: &Path,
        stream: u32,
        major: &windows::core::GUID,
        subtype: &windows::core::GUID,
        convert: bool,
    ) -> windows::core::Result<IMFSourceReader> {
        let mut attrs: Option<IMFAttributes> = None;
        MFCreateAttributes(&mut attrs, 1)?;
        let attrs = attrs.expect("MFCreateAttributes gave none");
        if convert {
            // Colour conversion to RGB32 inside the reader.
            attrs.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)?;
        }
        let r = MFCreateSourceReaderFromURL(&HSTRING::from(path.as_os_str()), &attrs)?;
        r.SetStreamSelection(ALL, BOOL(0))?;
        r.SetStreamSelection(stream, BOOL(1))?;
        let mt = MFCreateMediaType()?;
        mt.SetGUID(&MF_MT_MAJOR_TYPE, major)?;
        mt.SetGUID(&MF_MT_SUBTYPE, subtype)?;
        r.SetCurrentMediaType(stream, None, &mt)?;
        Ok(r)
    }

    pub fn start_frames(path: &Path, turn: u8, tx: mpsc::SyncSender<Msg>, shared: Arc<Shared>) -> Result<(u32, u32), String> {
        let path = path.to_path_buf();
        let (ready_tx, ready_rx) = mpsc::channel();
        // A normal-priority thread, not engine::parallel's low-priority one:
        // a playing video must keep up while pictures load beside it.
        std::thread::Builder::new()
            .name("video-frames".into())
            .spawn(move || {
                let _mf = match Mf::start() {
                    Ok(m) => m,
                    Err(e) => {
                        let _ = ready_tx.send(Err(e));
                        return;
                    }
                };
                // SAFETY: COM calls on this thread's own objects; every
                // locked buffer is unlocked before the next call, and rows
                // are read only inside the locked size.
                unsafe {
                    let r = match reader(&path, VIDEO, &MFMediaType_Video, &MFVideoFormat_RGB32, true) {
                        Ok(r) => r,
                        Err(e) => {
                            let _ = ready_tx.send(Err(format!("Windows cannot play this video (is its codec installed?): {e}")));
                            return;
                        }
                    };
                    let size = r.GetCurrentMediaType(VIDEO).and_then(|t| t.GetUINT64(&MF_MT_FRAME_SIZE));
                    let Ok(size) = size else {
                        let _ = ready_tx.send(Err("the video has no frame size".into()));
                        return;
                    };
                    let (w, h) = ((size >> 32) as u32, size as u32);
                    let steps = shrink_steps(w, h);
                    let _ = ready_tx.send(Ok(out_size(w, h, turn, steps)));
                    let mut rows = vec![0u8; w as usize * h as usize * 4];
                    loop {
                        if shared.stop.load(Ordering::Relaxed) {
                            return;
                        }
                        let (mut flags, mut ts) = (0u32, 0i64);
                        let mut sample: Option<IMFSample> = None;
                        if let Err(e) = r.ReadSample(VIDEO, 0, None, Some(&mut flags), Some(&mut ts), Some(&mut sample)) {
                            let _ = tx.send(Msg::Failed(format!("video stopped: {e}")));
                            return;
                        }
                        if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                            let _ = tx.send(Msg::End);
                            return;
                        }
                        let Some(sample) = sample else { continue };
                        let Ok(buf) = sample.ConvertToContiguousBuffer() else { continue };
                        let row = w as usize * 4;
                        let copied = if let Ok(b2) = buf.cast::<IMF2DBuffer>() {
                            let (mut p, mut pitch) = (std::ptr::null_mut(), 0i32);
                            if b2.Lock2D(&mut p, &mut pitch).is_ok() {
                                for y in 0..h as usize {
                                    let src = p.offset(y as isize * pitch as isize);
                                    std::ptr::copy_nonoverlapping(src, rows[y * row..].as_mut_ptr(), row);
                                }
                                let _ = b2.Unlock2D();
                                true
                            } else {
                                false
                            }
                        } else {
                            let (mut p, mut len) = (std::ptr::null_mut(), 0u32);
                            if buf.Lock(&mut p, None, Some(&mut len)).is_ok() {
                                let ok = len as usize >= rows.len();
                                if ok {
                                    std::ptr::copy_nonoverlapping(p, rows.as_mut_ptr(), rows.len());
                                }
                                let _ = buf.Unlock();
                                ok
                            } else {
                                false
                            }
                        };
                        if !copied {
                            continue;
                        }
                        let frame = Frame { t: ts as f64 * 1e-7, rgba: convert(&rows, w, h, turn, steps) };
                        if tx.send(Msg::Frame(frame)).is_err() {
                            return;
                        }
                    }
                }
            })
            .map_err(|e| format!("cannot start the video thread: {e}"))?;
        ready_rx.recv_timeout(std::time::Duration::from_secs(10)).map_err(|_| "the video did not open in time".to_string())?
    }

    pub fn start_sound(path: &Path, shared: Arc<Shared>) -> Option<u32> {
        let path = path.to_path_buf();
        let (ready_tx, ready_rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("video-sound".into())
            .spawn(move || {
                let Ok(_mf) = Mf::start() else {
                    let _ = ready_tx.send(None);
                    return;
                };
                // SAFETY: as for the frames; samples are read only inside
                // the locked buffer's current length.
                unsafe {
                    let Ok(r) = reader(&path, AUDIO, &MFMediaType_Audio, &MFAudioFormat_Float, false) else {
                        let _ = ready_tx.send(None);
                        return;
                    };
                    let Ok(t) = r.GetCurrentMediaType(AUDIO) else {
                        let _ = ready_tx.send(None);
                        return;
                    };
                    let ch = t.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS).unwrap_or(2).max(1) as usize;
                    let rate = t.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND).unwrap_or(48_000).max(1);
                    let _ = ready_tx.send(Some(rate));
                    let mut stereo = Vec::new();
                    loop {
                        // About a second ahead is plenty.
                        while shared.ring.lock().map_or(0, |r| r.len()) > rate as usize * 2 {
                            if shared.stop.load(Ordering::Relaxed) {
                                return;
                            }
                            std::thread::sleep(std::time::Duration::from_millis(5));
                        }
                        if shared.stop.load(Ordering::Relaxed) {
                            return;
                        }
                        let mut flags = 0u32;
                        let mut sample: Option<IMFSample> = None;
                        if r.ReadSample(AUDIO, 0, None, Some(&mut flags), None, Some(&mut sample)).is_err()
                            || flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0
                        {
                            shared.sound_done.store(true, Ordering::Relaxed);
                            return;
                        }
                        let Some(sample) = sample else { continue };
                        let Ok(buf) = sample.ConvertToContiguousBuffer() else { continue };
                        let (mut p, mut len) = (std::ptr::null_mut(), 0u32);
                        if buf.Lock(&mut p, None, Some(&mut len)).is_err() {
                            continue;
                        }
                        let samples = std::slice::from_raw_parts(p as *const f32, len as usize / 4);
                        stereo.clear();
                        for f in samples.chunks_exact(ch) {
                            let (l, r) = (f[0], if ch > 1 { f[1] } else { f[0] });
                            stereo.push(l);
                            stereo.push(r);
                        }
                        let _ = buf.Unlock();
                        if let Ok(mut ring) = shared.ring.lock() {
                            ring.extend(stereo.iter().copied());
                        }
                    }
                }
            })
            .ok()?;
        ready_rx.recv_timeout(std::time::Duration::from_secs(10)).ok().flatten()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 2 x 1 stored frame: red left, blue right (BGRX).
    fn two() -> Vec<u8> {
        vec![0, 0, 255, 0, 255, 0, 0, 0]
    }

    #[test]
    fn frames_turn_upright_and_become_rgba() {
        // No turn: red, blue left to right.
        assert_eq!(convert(&two(), 2, 1, 0, 0), vec![255, 0, 0, 255, 0, 0, 255, 255]);
        // A quarter turn clockwise: the left pixel goes to the top.
        assert_eq!(convert(&two(), 2, 1, 1, 0), vec![255, 0, 0, 255, 0, 0, 255, 255]);
        assert_eq!(out_size(2, 1, 1, 0), (1, 2));
        // Three quarters: the left pixel ends at the bottom.
        assert_eq!(convert(&two(), 2, 1, 3, 0), vec![0, 0, 255, 255, 255, 0, 0, 255]);
        // Half a turn: right to left.
        assert_eq!(convert(&two(), 2, 1, 2, 0), vec![0, 0, 255, 255, 255, 0, 0, 255]);
    }

    #[test]
    fn big_frames_are_halved_to_fit() {
        assert_eq!(shrink_steps(3840, 2160), 1);
        assert_eq!(shrink_steps(1920, 1080), 0);
        assert_eq!(out_size(3840, 2160, 1, 1), (1080, 1920));
        // A 2 x 2 frame halved once is the average of its four pixels.
        let f = vec![0, 0, 0, 0, 0, 0, 200, 0, 0, 0, 200, 0, 0, 0, 0, 0];
        assert_eq!(convert(&f, 2, 2, 0, 1), vec![100, 0, 0, 255]);
    }
}
