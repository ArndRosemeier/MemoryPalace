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
    clock: Clock,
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
            let gain = crate::settings::video_volume();
            for (o, v) in out.iter_mut().zip(ring.drain(..n)) {
                *o = v * gain;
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
        let player = Player { width, height, rx, next: None, shared: shared.clone(), rate, clock: Clock::default(), frames_done: false, error: None };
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
        let heard = match (self.rate, self.sound_over()) {
            (Some(rate), false) => Some(self.shared.played.load(Ordering::Relaxed) as f64 / rate as f64),
            _ => None,
        };
        let now = self.clock.tick(dt as f64, self.paused(), heard);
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
                Some(f) if f.t <= now => due = self.next.take().map(|f| f.rgba),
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

/// The playing position. It follows the sound while the sound moves on;
/// when the sound stands still for half a second (no sound device, the
/// sound not picked up) it runs on by itself from then on. Before, the
/// position was set back to the sound's every frame and, with the sound
/// standing still, never moved: one frame, then nothing (Arnd's PC).
#[derive(Default)]
struct Clock {
    t: f64,
    heard: f64,
    still: f64,
    free: bool,
}

impl Clock {
    /// Move on by `dt` (unless paused), given how far the sound has played
    /// (`None`: silent video or the sound is over). Returns the position.
    fn tick(&mut self, dt: f64, paused: bool, heard: Option<f64>) -> f64 {
        if paused {
            return self.t;
        }
        self.t += dt;
        if let (Some(h), false) = (heard, self.free) {
            if h > self.heard {
                self.heard = h;
                self.still = 0.0;
                self.t = h;
            } else {
                self.still += dt;
                if self.still > 0.5 {
                    self.free = true;
                }
            }
        }
        self.t
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
    }
}

/// The video's first frame, upright: its poster when the system has none.
/// The decoder's own report on `path` (`--video-test`).
pub fn probe(path: &Path, out: &Path, stem: &str) -> String {
    imp::probe(path, out, stem)
}

pub fn first_frame(path: &Path, turn: u8) -> Result<image::RgbaImage, String> {
    let shared = Arc::new(Shared::default());
    let (tx, rx) = mpsc::sync_channel(1);
    let (w, h) = imp::start_frames(path, turn, tx, shared.clone())?;
    let got = rx.recv_timeout(std::time::Duration::from_secs(10));
    shared.stop.store(true, Ordering::Relaxed);
    drop(rx);
    match got {
        Ok(Msg::Frame(f)) => image::RgbaImage::from_raw(w, h, f.rgba).ok_or_else(|| "the first frame has a wrong size".into()),
        Ok(Msg::Failed(e)) => Err(e),
        Ok(Msg::End) => Err("the video has no frames".into()),
        Err(_) => Err("the video's first frame did not come in time".into()),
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

/// How a decoder's YUV frame is laid out and coded.
#[cfg_attr(not(windows), allow(dead_code))] // used by the Windows decoder
#[derive(Clone, Copy, Debug, Default)]
pub struct Yuv {
    /// P010 (10 bits in the top of 16) instead of NV12 (8 bits).
    pub ten_bit: bool,
    /// Colour matrix: BT.709 unless one of these.
    pub bt601: bool,
    pub bt2020: bool,
    /// 0..255 instead of studio range (16..235).
    pub full_range: bool,
}

/// A decoded NV12 or P010 frame to upright RGBA: `buf` holds the luma
/// rows (`pitch` bytes apart, `coded_h` of them), then the half-height
/// chroma rows; the picture is `w` x `h` at the top left. Shrunk `steps`
/// times (by picking), then turned `turn` quarter turns clockwise. `None`
/// when `buf` is too short for that layout.
#[cfg_attr(not(windows), allow(dead_code))] // used by the Windows decoder
#[allow(clippy::too_many_arguments)]
pub fn yuv_to_rgba(buf: &[u8], pitch: usize, coded_h: usize, w: u32, h: u32, f: Yuv, turn: u8, steps: u32) -> Option<Vec<u8>> {
    let (w, h) = (w as usize, h as usize);
    let bps = if f.ten_bit { 2 } else { 1 };
    if w * bps > pitch || h > coded_h || buf.len() < pitch * coded_h + pitch * h.div_ceil(2) {
        return None;
    }
    let (kr, kb) = if f.bt2020 {
        (0.2627, 0.0593)
    } else if f.bt601 {
        (0.299, 0.114)
    } else {
        (0.2126, 0.0722)
    };
    let max = if f.ten_bit { 1023.0 } else { 255.0 };
    // Ten-bit studio levels are the eight-bit ones times four (64..940).
    let scale = if f.ten_bit { 4.0 } else { 1.0 };
    // Studio range: luma 16..235 and chroma 16..240 (scaled for 10 bit).
    let (y0, ys, cs) = if f.full_range { (0.0, 1.0 / max, 1.0 / max) } else { (16.0 * scale, 1.0 / (219.0 * scale), 1.0 / (224.0 * scale)) };
    let c0 = 128.0 * scale;
    let sample = |at: usize| -> f32 {
        if f.ten_bit {
            (u16::from_le_bytes([buf[at], buf[at + 1]]) >> 6) as f32
        } else {
            buf[at] as f32
        }
    };
    let uv = pitch * coded_h;
    let k = 1usize << steps;
    let (sw, sh) = ((w / k).max(1), (h / k).max(1));
    let mut out = vec![0u8; sw * sh * 4];
    let to8 = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    for oy in 0..sh {
        let y = (oy * k).min(h - 1);
        for ox in 0..sw {
            let x = (ox * k).min(w - 1);
            let luma = (sample(y * pitch + x * bps) - y0) * ys;
            let c = uv + (y / 2) * pitch + (x / 2) * 2 * bps;
            let (u, v) = ((sample(c) - c0) * cs, (sample(c + bps) - c0) * cs);
            let r = luma + 2.0 * (1.0 - kr) * v;
            let b = luma + 2.0 * (1.0 - kb) * u;
            let g = (luma - kr * r - kb * b) / (1.0 - kr - kb);
            let o = (oy * sw + ox) * 4;
            out[o] = to8(r);
            out[o + 1] = to8(g);
            out[o + 2] = to8(b);
            out[o + 3] = 255;
        }
    }
    Some(turn_rgba(out, sw, sh, turn))
}

/// Rows of the luma plane in a frame buffer of `len` bytes, `pitch` apart:
/// the chroma plane starts after them. A buffer that holds exactly whole
/// planes tells it (decoders pad the height, 1080 to 1088, without saying);
/// otherwise the coded height, as far as the buffer reaches.
#[cfg_attr(not(windows), allow(dead_code))] // used by the Windows decoder
fn plane_rows(len: usize, pitch: usize, coded: usize) -> usize {
    let rows = len * 2 / (3 * pitch);
    if rows >= coded && rows * pitch * 3 / 2 == len {
        rows
    } else {
        coded.min(rows)
    }
}

/// Turn an RGBA picture `turn` quarter turns clockwise.
#[cfg_attr(not(windows), allow(dead_code))] // used by the Windows decoder
fn turn_rgba(small: Vec<u8>, sw: usize, sh: usize, turn: u8) -> Vec<u8> {
    if turn.is_multiple_of(4) {
        return small;
    }
    let ow = if turn % 2 == 1 { sh } else { sw };
    let mut out = vec![0u8; small.len()];
    for y in 0..sh {
        for x in 0..sw {
            // Where pixel (x, y) lands after the turn.
            let (nx, ny) = match turn % 4 {
                1 => (sh - 1 - y, x),
                2 => (sw - 1 - x, sh - 1 - y),
                _ => (y, sw - 1 - x),
            };
            let (i, o) = ((y * sw + x) * 4, (ny * ow + nx) * 4);
            out[o..o + 4].copy_from_slice(&small[i..i + 4]);
        }
    }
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

    pub fn probe(_path: &Path, _out: &Path, _stem: &str) -> String {
        "the decoder probe needs Windows\n".into()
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

    /// How the decoder hands frames over, read from its output type.
    struct Layout {
        yuv: Yuv,
        coded: (u32, u32),
        shown: (u32, u32),
    }

    unsafe fn layout(t: &IMFMediaType, ten_bit: bool) -> Result<Layout, String> {
        let size = t.GetUINT64(&MF_MT_FRAME_SIZE).map_err(|e| format!("the video has no frame size: {e}"))?;
        let coded = ((size >> 32) as u32, size as u32);
        // The picture inside the coded frame (1080 of 1088 lines, say).
        let mut area = [0u8; std::mem::size_of::<MFVideoArea>()];
        let shown = match t.GetBlob(&MF_MT_MINIMUM_DISPLAY_APERTURE, &mut area, None) {
            Ok(()) => {
                let a: MFVideoArea = std::ptr::read_unaligned(area.as_ptr() as *const MFVideoArea);
                let (w, h) = (a.Area.cx as u32, a.Area.cy as u32);
                if w > 0 && h > 0 && w <= coded.0 && h <= coded.1 {
                    (w, h)
                } else {
                    coded
                }
            }
            Err(_) => coded,
        };
        let matrix = t.GetUINT32(&MF_MT_YUV_MATRIX).unwrap_or(0) as i32;
        let range = t.GetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE).unwrap_or(0) as i32;
        let yuv = Yuv {
            ten_bit,
            bt601: matrix == MFVideoTransferMatrix_BT601.0,
            // HDR phone video (HLG, BT.2020) is shown as its signal: HLG is
            // made to look right on an ordinary screen.
            bt2020: matrix == MFVideoTransferMatrix_BT2020_10.0 || (matrix == 0 && ten_bit),
            full_range: range == MFNominalRange_0_255.0,
        };
        Ok(Layout { yuv, coded, shown })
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
                // locked buffer is unlocked before the next call, and the
                // frame is read only inside the locked buffer's length.
                unsafe {
                    // Raw YUV from the decoder, converted here: the reader's
                    // own RGB conversion garbled iPhone HEVC (Arnd's shot).
                    // NV12 for 8-bit video, P010 when only that is offered.
                    let opened = reader(&path, VIDEO, &MFMediaType_Video, &MFVideoFormat_NV12, false)
                        .map(|r| (r, false))
                        .or_else(|_| reader(&path, VIDEO, &MFMediaType_Video, &MFVideoFormat_P010, false).map(|r| (r, true)));
                    let (r, ten_bit) = match opened {
                        Ok(x) => x,
                        Err(e) => {
                            let _ = ready_tx.send(Err(format!("Windows cannot play this video (is its codec installed?): {e}")));
                            return;
                        }
                    };
                    let mut lay = match r.GetCurrentMediaType(VIDEO).map_err(|e| e.to_string()).and_then(|t| layout(&t, ten_bit)) {
                        Ok(l) => l,
                        Err(e) => {
                            let _ = ready_tx.send(Err(e));
                            return;
                        }
                    };
                    // The decoder often gives no display aperture (iPhone
                    // HEVC: 1088 coded lines, 1080 shown; the rest is junk,
                    // Arnd's PC). The file's own header has the true size.
                    if lay.shown == lay.coded {
                        if let Ok(v) = crate::mov::read(&path) {
                            let (hw, hh) = if v.turn % 2 == 1 { (v.height, v.width) } else { (v.width, v.height) };
                            if hw > 0 && hh > 0 && hw <= lay.coded.0 && hh <= lay.coded.1 {
                                lay.shown = (hw, hh);
                            }
                        }
                    }
                    let (w, h) = lay.shown;
                    let steps = shrink_steps(w, h);
                    let _ = ready_tx.send(Ok(out_size(w, h, turn, steps)));
                    let bps = if ten_bit { 2 } else { 1 };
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
                        if flags & MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32 != 0 {
                            // Same picture size, maybe new padding.
                            if let Ok(l) = r.GetCurrentMediaType(VIDEO).map_err(|e| e.to_string()).and_then(|t| layout(&t, ten_bit)) {
                                if l.coded == lay.coded || l.shown == lay.shown {
                                    lay = Layout { shown: lay.shown, ..l };
                                }
                            }
                        }
                        let Some(sample) = sample else { continue };
                        let Ok(buf) = sample.ConvertToContiguousBuffer() else { continue };
                        let len = buf.GetCurrentLength().unwrap_or(0) as usize;
                        let mut rgba = None;
                        if let Ok(b2) = buf.cast::<IMF2DBuffer>() {
                            let (mut p, mut pitch) = (std::ptr::null_mut(), 0i32);
                            if b2.Lock2D(&mut p, &mut pitch).is_ok() {
                                if pitch > 0 && len > 0 {
                                    let data = std::slice::from_raw_parts(p as *const u8, len);
                                    let pitch = pitch as usize;
                                    let coded_h = plane_rows(len, pitch, lay.coded.1 as usize);
                                    rgba = yuv_to_rgba(data, pitch, coded_h, w, h, lay.yuv, turn, steps);
                                }
                                let _ = b2.Unlock2D();
                            }
                        } else {
                            let (mut p, mut l) = (std::ptr::null_mut(), 0u32);
                            if buf.Lock(&mut p, None, Some(&mut l)).is_ok() {
                                let data = std::slice::from_raw_parts(p as *const u8, l as usize);
                                let pitch = lay.coded.0 as usize * bps;
                                let coded_h = plane_rows(l as usize, pitch.max(1), lay.coded.1 as usize);
                                rgba = yuv_to_rgba(data, pitch, coded_h, w, h, lay.yuv, turn, steps);
                                let _ = buf.Unlock();
                            }
                        }
                        let Some(rgba) = rgba else {
                            let _ = tx.send(Msg::Failed("a video frame came in a layout this app cannot read".into()));
                            return;
                        };
                        if tx.send(Msg::Frame(Frame { t: ts as f64 * 1e-7, rgba })).is_err() {
                            return;
                        }
                    }
                }
            })
            .map_err(|e| format!("cannot start the video thread: {e}"))?;
        ready_rx.recv_timeout(std::time::Duration::from_secs(10)).map_err(|_| "the video did not open in time".to_string())?
    }

    /// What the decoder offers and hands over for `path`, for the video
    /// test (`--video-test`): native types, the negotiated type, the first
    /// samples' buffers (raw dumps `<stem>_<n>.yuv` in `out`).
    pub fn probe(path: &Path, out: &Path, stem: &str) -> String {
        use std::fmt::Write;
        let mut rep = String::new();
        let _mf = match Mf::start() {
            Ok(m) => m,
            Err(e) => return format!("  {e}\n"),
        };
        let sub = |t: &IMFMediaType| -> String {
            // SAFETY: reading attributes of a live media type.
            unsafe {
                match t.GetGUID(&MF_MT_SUBTYPE) {
                    Ok(g) => {
                        let fourcc = g.data1.to_le_bytes();
                        if fourcc.iter().all(|c| c.is_ascii_graphic()) {
                            format!("{} ({g:?})", String::from_utf8_lossy(&fourcc))
                        } else {
                            format!("{g:?}")
                        }
                    }
                    Err(e) => format!("no subtype: {e}"),
                }
            }
        };
        // SAFETY: COM calls on this thread's own objects; buffers are read
        // only while locked and only within their length.
        unsafe {
            let attrs = {
                let mut a: Option<IMFAttributes> = None;
                if let Err(e) = MFCreateAttributes(&mut a, 1) {
                    return format!("  MFCreateAttributes: {e}\n");
                }
                a.expect("attributes")
            };
            match MFCreateSourceReaderFromURL(&HSTRING::from(path.as_os_str()), &attrs) {
                Ok(r) => {
                    for k in 0..8 {
                        match r.GetNativeMediaType(VIDEO, k) {
                            Ok(t) => {
                                let size = t.GetUINT64(&MF_MT_FRAME_SIZE).unwrap_or(0);
                                let _ = writeln!(rep, "  native type {k}: {} {}x{}", sub(&t), size >> 32, size as u32);
                            }
                            Err(_) => break,
                        }
                    }
                }
                Err(e) => {
                    let _ = writeln!(rep, "  cannot open: {e}");
                    return rep;
                }
            }
            for (name, fmt, ten) in [("NV12", &MFVideoFormat_NV12, false), ("P010", &MFVideoFormat_P010, true)] {
                let r = match reader(path, VIDEO, &MFMediaType_Video, fmt, false) {
                    Ok(r) => r,
                    Err(e) => {
                        let _ = writeln!(rep, "  {name}: refused: {e}");
                        continue;
                    }
                };
                let t = match r.GetCurrentMediaType(VIDEO) {
                    Ok(t) => t,
                    Err(e) => {
                        let _ = writeln!(rep, "  {name}: no current type: {e}");
                        continue;
                    }
                };
                let stride = t.GetUINT32(&MF_MT_DEFAULT_STRIDE).map(|v| v as i32);
                match layout(&t, ten) {
                    Ok(l) => {
                        let _ = writeln!(
                            rep,
                            "  {name}: current {} coded {}x{} shown {}x{} yuv {:?} matrix {:?} range {:?} default stride {stride:?}",
                            sub(&t),
                            l.coded.0,
                            l.coded.1,
                            l.shown.0,
                            l.shown.1,
                            l.yuv,
                            t.GetUINT32(&MF_MT_YUV_MATRIX).ok(),
                            t.GetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE).ok()
                        );
                    }
                    Err(e) => {
                        let _ = writeln!(rep, "  {name}: layout: {e}");
                        continue;
                    }
                }
                for n in 0..3 {
                    let (mut flags, mut ts) = (0u32, 0i64);
                    let mut sample: Option<IMFSample> = None;
                    if let Err(e) = r.ReadSample(VIDEO, 0, None, Some(&mut flags), Some(&mut ts), Some(&mut sample)) {
                        let _ = writeln!(rep, "    sample {n}: ReadSample failed: {e}");
                        break;
                    }
                    let Some(sample) = sample else {
                        let _ = writeln!(rep, "    sample {n}: none (flags {flags:#x})");
                        continue;
                    };
                    let count = sample.GetBufferCount().unwrap_or(0);
                    let Ok(buf) = sample.ConvertToContiguousBuffer() else {
                        let _ = writeln!(rep, "    sample {n}: no contiguous buffer");
                        continue;
                    };
                    let len = buf.GetCurrentLength().unwrap_or(0);
                    let mut line = format!("    sample {n}: t {:.3}s flags {flags:#x} buffers {count} length {len}", ts as f64 * 1e-7);
                    match buf.cast::<IMF2DBuffer>() {
                        Ok(b2) => {
                            let (mut p, mut pitch) = (std::ptr::null_mut(), 0i32);
                            match b2.Lock2D(&mut p, &mut pitch) {
                                Ok(()) => {
                                    let contiguous = b2.IsContiguousFormat().unwrap_or(BOOL(0));
                                    let clen = b2.GetContiguousLength().unwrap_or(0);
                                    let _ = write!(line, " | 2D pitch {pitch} contiguous {} contiguous length {clen}", contiguous.as_bool());
                                    let _ = b2.Unlock2D();
                                }
                                Err(e) => {
                                    let _ = write!(line, " | Lock2D failed: {e}");
                                }
                            }
                        }
                        Err(_) => line.push_str(" | not a 2D buffer"),
                    }
                    let (mut p, mut l) = (std::ptr::null_mut(), 0u32);
                    if buf.Lock(&mut p, None, Some(&mut l)).is_ok() {
                        let data = std::slice::from_raw_parts(p as *const u8, l as usize);
                        let file = out.join(format!("{stem}_{name}_{n}.yuv"));
                        match std::fs::write(&file, data) {
                            Ok(()) => {
                                let _ = write!(line, " | dumped {}", file.display());
                            }
                            Err(e) => {
                                let _ = write!(line, " | dump failed: {e}");
                            }
                        }
                        let _ = buf.Unlock();
                    }
                    let _ = writeln!(rep, "{line}");
                }
            }
        }
        rep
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

    /// An NV12 frame of 2 x 2 pixels (pitch 4, coded height 2) from one
    /// luma value and one chroma pair.
    fn nv12(y: u8, u: u8, v: u8) -> Vec<u8> {
        let mut b = vec![y; 8];
        b.extend_from_slice(&[u, v, 0, 0]);
        b
    }

    #[test]
    fn studio_range_yuv_becomes_the_right_colours() {
        let f = Yuv::default();
        let px = |b: &[u8]| yuv_to_rgba(b, 4, 2, 2, 2, f, 0, 0).unwrap()[..4].to_vec();
        assert_eq!(px(&nv12(235, 128, 128)), vec![255, 255, 255, 255]);
        assert_eq!(px(&nv12(16, 128, 128)), vec![0, 0, 0, 255]);
        // BT.709 red in studio range.
        let red = px(&nv12(63, 102, 240));
        assert!(red[0] > 245 && red[1] < 10 && red[2] < 10, "{red:?}");
        // P010: the same white, ten bits in the top of each 16.
        let w10 = |v: u16| (v << 6).to_le_bytes();
        let mut p = Vec::new();
        for _ in 0..4 {
            p.extend_from_slice(&w10(940));
        }
        for v in [512u16, 512, 0, 0] {
            p.extend_from_slice(&w10(v));
        }
        let ten = Yuv { ten_bit: true, ..f };
        assert_eq!(yuv_to_rgba(&p, 4, 2, 2, 2, ten, 0, 0).unwrap()[..4], [255, 255, 255, 255]);
        assert!(yuv_to_rgba(&p[..6], 4, 2, 2, 2, ten, 0, 0).is_none(), "too short");
    }

    #[test]
    fn the_clock_follows_the_sound_and_runs_on_without_it() {
        let mut c = Clock::default();
        // The sound moves on: the clock is the sound's position.
        for k in 1..=30 {
            let t = c.tick(1.0 / 60.0, false, Some(k as f64 / 60.0));
            assert!((t - k as f64 / 60.0).abs() < 1e-9);
        }
        // No sound device: the clock still moves, from the first tick.
        let mut c = Clock::default();
        let mut t = 0.0;
        for _ in 0..120 {
            t = c.tick(1.0 / 60.0, false, Some(0.0));
        }
        assert!((t - 2.0).abs() < 1e-6, "{t}");
        // Paused: it stands.
        assert_eq!(c.tick(1.0 / 60.0, true, Some(0.0)), t);
    }

    #[test]
    fn padded_planes_are_found_from_the_buffer_length() {
        // 1920x1080 said, 1088 rows in the buffer: chroma after 1088 rows.
        assert_eq!(plane_rows(1920 * 1088 * 3 / 2, 1920, 1080), 1088);
        assert_eq!(plane_rows(1920 * 1088 * 3 / 2, 1920, 1088), 1088);
        // Spare bytes at the end: the coded height.
        assert_eq!(plane_rows(1920 * 1088 * 3 / 2 + 4096, 1920, 1088), 1088);
        assert_eq!(plane_rows(1472 * 1088 * 3 / 2, 1472, 1088), 1088);
    }

    #[test]
    fn frames_turn_upright() {
        // Red left, blue right.
        let two = vec![255, 0, 0, 255, 0, 0, 255, 255];
        // A quarter turn clockwise: the left pixel goes to the top.
        assert_eq!(turn_rgba(two.clone(), 2, 1, 1), two);
        assert_eq!(out_size(2, 1, 1, 0), (1, 2));
        // Three quarters or half a turn: the left pixel ends last.
        let flipped = vec![0, 0, 255, 255, 255, 0, 0, 255];
        assert_eq!(turn_rgba(two.clone(), 2, 1, 3), flipped);
        assert_eq!(turn_rgba(two, 2, 1, 2), flipped);
    }

    #[test]
    fn big_frames_are_halved_to_fit() {
        assert_eq!(shrink_steps(3840, 2160), 1);
        assert_eq!(shrink_steps(1920, 1080), 0);
        assert_eq!(out_size(3840, 2160, 1, 1), (1080, 1920));
    }
}
