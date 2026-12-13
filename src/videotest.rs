//! `memory_palace --video-test <out folder> <video>...`: a check of the
//! video path on the machine it runs on (Arnd: "write a targeted test on my
//! computer and execute it"). For each video it writes into the out folder
//! (never beside the video): what the header reader, the shell poster, the
//! decoder and the player do, the poster and first frame as PNG, frames the
//! player shows over two seconds, and raw decoder buffers. The report is
//! printed and saved as `report.txt`.

use std::fmt::Write;
use std::path::{Path, PathBuf};

pub fn run(args: &[String]) -> Result<(), String> {
    let (out, files) = args.split_first().ok_or("usage: memory_palace --video-test <out folder> <video>...")?;
    let out = PathBuf::from(out);
    std::fs::create_dir_all(&out).map_err(|e| format!("cannot make {}: {e}", out.display()))?;
    let mut rep = String::new();
    for (k, f) in files.iter().enumerate() {
        let path = Path::new(f);
        let stem = format!("v{k}");
        let _ = writeln!(rep, "== {stem}: {}", path.display());
        one(path, &out, &stem, &mut rep);
        std::fs::write(out.join("report.txt"), &rep).map_err(|e| e.to_string())?;
    }
    print!("{rep}");
    Ok(())
}

fn one(path: &Path, out: &Path, stem: &str, rep: &mut String) {
    let turn = match crate::mov::read(path) {
        Ok(v) => {
            let _ = writeln!(rep, "  header: {}x{} turn {} seconds {:?} time {:?} gps {:?}", v.width, v.height, v.turn, v.seconds, v.time, v.gps);
            v.turn
        }
        Err(e) => {
            let _ = writeln!(rep, "  header: {e}");
            0
        }
    };
    match crate::poster::grab(path, 1024) {
        Ok(im) => {
            let file = out.join(format!("{stem}_poster.png"));
            let _ = im.save(&file);
            let _ = writeln!(rep, "  shell poster: {}x{} -> {}", im.width(), im.height(), file.display());
        }
        Err(e) => {
            let _ = writeln!(rep, "  shell poster: {e}");
        }
    }
    rep.push_str(&crate::video::probe(path, out, stem));
    match crate::video::first_frame(path, turn) {
        Ok(im) => {
            let file = out.join(format!("{stem}_first.png"));
            let _ = im.save(&file);
            let _ = writeln!(rep, "  first frame: {}x{} -> {}", im.width(), im.height(), file.display());
        }
        Err(e) => {
            let _ = writeln!(rep, "  first frame: {e}");
        }
    }
    // The player as the app drives it, 60 ticks a second for two seconds:
    // once with the sound taken as a sound device would, once with the
    // sound left alone (no sound device).
    for with_sound in [true, false] {
        let tag = if with_sound { "with sound" } else { "sound unplayed" };
        match crate::video::Player::open(path, turn) {
            Ok((mut player, mut sound)) => {
                let rate = sound.as_ref().map(|s| engine::audio::LiveSound::rate(s));
                let _ = writeln!(rep, "  player ({tag}): {}x{} sound {}", player.width, player.height, rate.map_or("none".to_string(), |r| format!("{r} Hz")));
                let (mut shown, mut saved, mut last_t) = (0, 0, String::new());
                let mut buf = vec![0f32; 2 * (rate.unwrap_or(48000) as usize / 60)];
                let started = std::time::Instant::now();
                for tick in 0..120 {
                    std::thread::sleep(std::time::Duration::from_millis(16));
                    if with_sound {
                        if let Some(s) = sound.as_mut() {
                            engine::audio::LiveSound::fill(s, &mut buf);
                        }
                    }
                    if let Some(rgba) = player.tick(1.0 / 60.0) {
                        shown += 1;
                        last_t = format!("{:.2}", started.elapsed().as_secs_f32());
                        if with_sound && tick >= 30 * saved && saved < 4 {
                            if let Some(im) = image::RgbaImage::from_raw(player.width, player.height, rgba) {
                                let _ = im.save(out.join(format!("{stem}_play{saved}.png")));
                            }
                            saved += 1;
                        }
                    }
                    if let Some(e) = &player.error {
                        let _ = writeln!(rep, "  player error: {e}");
                        break;
                    }
                    if player.ended() {
                        break;
                    }
                }
                let _ = writeln!(rep, "  player ({tag}) showed {shown} frames in 2 s, the last at {last_t} s (saved {saved}), ended {}", player.ended());
            }
            Err(e) => {
                let _ = writeln!(rep, "  player ({tag}): {e}");
            }
        }
    }
}
