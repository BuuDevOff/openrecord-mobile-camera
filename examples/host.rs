//! Stands in for OpenRecord, to try the plugin with a browser and no app:
//! starts the program given first as OpenRecord does, in the folder given
//! second, and asks it for 60 pictures a second.
//!
//! Lines on standard input: `set key=value ...` for a source with those
//! settings, `hide` for no source, `save file.png` for the last picture, `quit`.
//! Lines on standard output are
//! JSON: the code read in the card, and each second what came.
//!
//! A picture that starts with a row of 40 squares, black or white, holds the
//! time it was drawn (`tests/browser.mjs` draws them): the delay is measured
//! from it, on one clock.

use std::io::{self, BufRead, Write};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use openrecord_plugin_kit::protocol::media::read_payload;
use openrecord_plugin_kit::protocol::{
    read_frame, write_frame, HostMessage, Outcome, PluginMessage, PROTOCOL_VERSION,
};
use serde_json::json;

#[derive(Default)]
struct Seen {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
    frames: u32,
    delays: Vec<f64>,
    /// When the last picture was asked for.
    asked: Option<Instant>,
    /// How long the plugin took to answer, in milliseconds.
    answers: Vec<f64>,
    code: String,
    loudest: f32,
    sounds: u32,
}

fn say(value: &serde_json::Value) {
    println!("{value}");
    let _ = io::stdout().flush();
}

fn now_ms() -> f64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.unwrap_or_default().as_secs_f64() * 1000.0
}

/// The time drawn in the first row of squares, if it is one.
fn drawn_at(rgba: &[u8], width: u32, height: u32) -> Option<f64> {
    let side = width as f64 / 40.0;
    let mut bits = 0_u64;
    for n in 0..40 {
        let x = ((n as f64 + 0.5) * side) as usize;
        let y = (f64::from(height) / 40.0) as usize;
        let green = *rgba.get((y * width as usize + x) * 4 + 1)?;
        if (64..192).contains(&green) {
            return None;
        }
        bits = bits << 1 | u64::from(green >= 192);
    }
    // 4 bits of a mark, then 36 of the time in milliseconds.
    (bits >> 36 == 0b1010).then_some((bits & 0xf_ffff_ffff) as f64)
}

/// The code of a card, read as a phone reads it.
fn code_of(rgba: &[u8], width: u32, height: u32) -> Option<String> {
    let light = |x: usize, y: usize| rgba[(y * width as usize + x) * 4 + 1];
    let mut image =
        rqrr::PreparedImage::prepare_from_greyscale(width as usize, height as usize, light);
    let grid = image.detect_grids().into_iter().next()?;
    grid.decode().ok().map(|(_, text)| text)
}

fn middle(values: &mut [f64], part: f64) -> Option<f64> {
    values.sort_by(f64::total_cmp);
    values
        .get(((values.len().max(1) - 1) as f64 * part) as usize)
        .map(|value| (value * 10.0).round() / 10.0)
}

fn answered_now(seen: &mut Seen) {
    if let Some(at) = seen.asked.take() {
        seen.answers.push(at.elapsed().as_secs_f64() * 1000.0);
    }
}

fn take(seen: &mut Seen, width: u32, height: u32, rgba: Vec<u8>) {
    answered_now(seen);
    seen.frames += 1;
    if let Some(at) = drawn_at(&rgba, width, height) {
        let now = now_ms() % (1_u64 << 36) as f64;
        seen.delays.push(now - at);
    } else if (width, height) == (1280, 720) {
        if let Some(code) = code_of(&rgba, width, height) {
            if code != seen.code {
                say(&json!({ "code": code }));
                seen.code = code;
            }
        }
    }
    (seen.width, seen.height, seen.rgba) = (width, height, rgba);
}

fn save(seen: &Seen, path: &str) {
    let file = std::fs::File::create(path).expect("a file");
    let mut out = png::Encoder::new(io::BufWriter::new(file), seen.width, seen.height);
    out.set_color(png::ColorType::Rgba);
    out.write_header()
        .and_then(|mut out| out.write_image_data(&seen.rgba))
        .expect("a picture");
    say(&json!({ "saved": path, "width": seen.width, "height": seen.height }));
}

fn report(seen: &Mutex<Seen>) {
    loop {
        thread::sleep(Duration::from_secs(1));
        let mut seen = seen.lock().expect("no panic");
        let (width, height, frames) = (seen.width, seen.height, seen.frames);
        let (loudest, sounds) = (seen.loudest, seen.sounds);
        say(&json!({
            "width": width, "height": height, "fps": frames,
            "delay": middle(&mut seen.delays, 0.5), "delay95": middle(&mut seen.delays, 0.95),
            "answer": middle(&mut seen.answers, 0.5), "answer95": middle(&mut seen.answers, 0.95),
            "sounds": sounds, "loudest": loudest,
        }));
        (seen.frames, seen.sounds, seen.loudest) = (0, 0, 0.0);
        seen.delays.clear();
        seen.answers.clear();
    }
}

fn commands() -> Receiver<String> {
    let (send, receive) = mpsc::channel();
    thread::spawn(move || {
        for line in io::stdin().lock().lines().map_while(Result::ok) {
            if send.send(line).is_err() {
                return;
            }
        }
    });
    receive
}

#[expect(
    clippy::zombie_processes,
    reason = "both programs end together, however this one does"
)]
fn main() {
    let mut arguments = std::env::args().skip(1);
    let program = arguments.next().expect("the program");
    let folder = arguments.next().expect("its data folder");
    std::fs::create_dir_all(&folder).expect("a folder");
    let mut child = Command::new(program)
        .env_clear()
        .current_dir(&folder)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("the plugin starts");
    let mut to = child.stdin.take().expect("a pipe");
    let mut from = child.stdout.take().expect("a pipe");
    let send = |to: &mut std::process::ChildStdin, message: &HostMessage| {
        write_frame(to, message).expect("the plugin reads");
    };
    send(
        &mut to,
        &HostMessage::Hello {
            protocol: PROTOCOL_VERSION,
            host_api: "0.1.3".into(),
            plugin_id: mobile_camera::plugin::ID.into(),
            granted: vec!["video-source".into(), "audio-source".into()],
        },
    );
    say(&json!({ "pid": child.id() }));
    let seen = Arc::new(Mutex::new(Seen::default()));
    let shared = Arc::clone(&seen);
    let (answers, answered) = mpsc::channel::<Option<u64>>();
    thread::spawn(move || {
        while let Ok(Some(message)) = read_frame::<_, PluginMessage>(&mut from) {
            match message {
                PluginMessage::Request { id, .. } => {
                    let _ = answers.send(Some(id));
                }
                PluginMessage::VideoFrame {
                    width,
                    height,
                    bytes,
                    ..
                } => {
                    let rgba = read_payload(&mut from, bytes).expect("a picture");
                    take(&mut shared.lock().expect("no panic"), width, height, rgba);
                    let _ = answers.send(None);
                }
                PluginMessage::NoFrame { .. } => {
                    answered_now(&mut shared.lock().expect("no panic"));
                    let _ = answers.send(None);
                }
                PluginMessage::SoundBlock { bytes, .. } => {
                    let bytes = read_payload(&mut from, bytes).expect("sound");
                    let mut seen = shared.lock().expect("no panic");
                    seen.sounds += u32::from(!bytes.is_empty());
                    for four in bytes.as_chunks::<4>().0 {
                        seen.loudest = seen.loudest.max(f32::from_le_bytes(*four).abs());
                    }
                }
                _ => {}
            }
        }
        // Asked to stop, it ends here too: the other thread says so.
        thread::sleep(Duration::from_secs(2));
        say(&json!({ "gone": true }));
        std::process::exit(1);
    });
    let shared = Arc::clone(&seen);
    thread::spawn(move || report(&shared));

    let commands = commands();
    let start = Instant::now();
    let (mut seq, mut picture, mut shown, mut pings) = (0_u64, 0_u32, false, 0_u64);
    let mut asked = false;
    for turn in 0_u64.. {
        while let Ok(answer) = answered.try_recv() {
            match answer {
                Some(id) => send(
                    &mut to,
                    &HostMessage::Reply {
                        id,
                        outcome: Outcome::Done,
                    },
                ),
                None => asked = false,
            }
        }
        while let Ok(line) = commands.try_recv() {
            let (word, rest) = line.split_once(' ').unwrap_or((&line, ""));
            match word {
                "set" | "hide" => {
                    let old = picture;
                    picture += 1;
                    let pairs = rest.split(' ').filter_map(|pair| pair.split_once('='));
                    let settings = pairs.map(|(key, value)| (key.into(), value.into()));
                    if word == "set" {
                        let settings = settings.collect();
                        send(&mut to, &HostMessage::PictureSettings { picture, settings });
                    }
                    if shown {
                        send(&mut to, &HostMessage::EndPicture { picture: old });
                    }
                    shown = word == "set";
                }
                "save" => save(&seen.lock().expect("no panic"), rest),
                "quit" => {
                    send(&mut to, &HostMessage::Shutdown {});
                    let ended = child.wait().expect("an end");
                    say(&json!({ "ended": ended.code() }));
                    return;
                }
                _ => say(&json!({ "unknown": line })),
            }
        }
        if shown && !asked {
            seq += 1;
            asked = true;
            seen.lock().expect("no panic").asked = Some(Instant::now());
            let time_us = u64::try_from(start.elapsed().as_micros()).unwrap_or(u64::MAX);
            send(
                &mut to,
                &HostMessage::DrawFrame {
                    seq,
                    time_us,
                    picture: Some(picture),
                },
            );
        }
        let elapsed = u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX);
        // Sound is asked for 20 ms at a time.
        while pings * 20 <= elapsed {
            seq += 1;
            send(&mut to, &HostMessage::MakeSound { seq, ms: 20 });
            pings += 1;
            if pings.is_multiple_of(50) {
                send(&mut to, &HostMessage::Ping { seq: pings / 50 });
            }
        }
        // 60 times a second, whatever the turns took.
        let next = Duration::from_micros((turn + 1) * 16_667);
        thread::sleep(next.saturating_sub(start.elapsed()));
    }
}
