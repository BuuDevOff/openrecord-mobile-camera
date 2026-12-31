//! The phone: who may send, what it is asked for, and the last picture it
//! sent. Shared by the server and by the conversation with OpenRecord.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use ring::digest::{digest, SHA256};
use ring::rand::{SecureRandom, SystemRandom};
use serde::Serialize;

use crate::decode::{self, Decoder, Frame, Problem};
use crate::settings::{Settings, Wanted};
use crate::sound::Sound;
use crate::wire::{records, Record};

/// A phone that says nothing for this long is away, in milliseconds.
const SILENCE: f64 = 4_000.0;
/// So is one that sends no picture, though it says something: its camera
/// stopped.
const STILL: f64 = 4_000.0;

/// A picture and its number: each one has another.
#[derive(Debug)]
pub struct Shown {
    pub number: u64,
    pub frame: Frame,
}

/// How the phone is.
#[derive(Debug, Clone)]
pub enum Now {
    /// None was here yet.
    Nobody,
    /// It is here, and its camera is not on yet.
    Joined,
    /// Its camera is on.
    Live(Arc<Shown>),
    /// It left; the last picture it sent, if any.
    Left(Option<Arc<Shown>>),
}

#[derive(Debug)]
struct State {
    /// What the code shown holds. Good once.
    secret: String,
    /// What the phone that used it keeps, to come back.
    token: Option<String>,
    /// The page that sends now.
    run: Option<String>,
    /// The number of the last request taken from it.
    turn: u64,
    /// When it last said something, on our clock.
    heard: Option<f64>,
    /// When it last sent a picture.
    seen: Option<f64>,
    picture: Option<Arc<Shown>>,
    numbers: u64,
    wanted: Wanted,
    needs_key: bool,
    /// Set once this system turned out to have no decoder.
    no_h264: bool,
    /// How long the last pictures took from the phone's camera to here.
    delays: VecDeque<f64>,
}

/// Answer to a page that wants to join.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Joined {
    pub token: String,
    pub run: String,
}

/// What the phone is told each time it sends something.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Told {
    pub wanted: Wanted,
    /// The next H.264 picture has to be a key one.
    pub key: bool,
    /// The middle one of the last delays, in milliseconds.
    pub delay: Option<f64>,
}

pub struct Phone {
    start: Instant,
    random: SystemRandom,
    state: Mutex<State>,
    sound: Mutex<Sound>,
    decoder: Mutex<Decoder>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether two secrets are the same. Their digests are compared: how long
/// that takes says nothing of the secrets.
fn same(one: &str, other: Option<&str>) -> bool {
    let of = |text: &str| digest(&SHA256, text.as_bytes());
    other.is_some_and(|other| of(one).as_ref() == of(other).as_ref())
}

/// 128 bits nobody can guess, in 32 characters.
fn secret(random: &SystemRandom) -> String {
    let mut bytes = [0_u8; 16];
    // Without randomness nothing here is safe: the plugin stops.
    #[allow(clippy::expect_used)]
    random
        .fill(&mut bytes)
        .expect("the system gives randomness");
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

impl Default for Phone {
    fn default() -> Self {
        Self::new()
    }
}

impl Phone {
    #[must_use]
    pub fn new() -> Self {
        let random = SystemRandom::new();
        let state = State {
            secret: secret(&random),
            token: None,
            run: None,
            turn: 0,
            heard: None,
            seen: None,
            picture: None,
            numbers: 0,
            wanted: Settings::default().wanted,
            needs_key: false,
            no_h264: !decode::H264,
            delays: VecDeque::new(),
        };
        Self {
            start: Instant::now(),
            random,
            state: Mutex::new(state),
            sound: Mutex::default(),
            decoder: Mutex::default(),
        }
    }

    /// Our clock, in milliseconds.
    #[must_use]
    pub fn clock(&self) -> f64 {
        self.start.elapsed().as_secs_f64() * 1000.0
    }

    /// What the code holds now.
    #[must_use]
    pub fn secret(&self) -> String {
        lock(&self.state).secret.clone()
    }

    pub fn ask(&self, wanted: &Wanted) {
        lock(&self.state).wanted = wanted.clone();
        if !wanted.sound {
            lock(&self.sound).clear();
        }
    }

    /// Let a page send, if it has what the code holds, or what the phone was
    /// given for it. The page that sent before does not send any more.
    pub fn join(&self, from_code: Option<&str>, token: Option<&str>) -> Option<Joined> {
        let mut state = lock(&self.state);
        if from_code.is_some_and(|given| same(given, Some(&state.secret))) {
            // Good once: the next code is another, and the phone that was
            // here before cannot come back.
            state.secret = secret(&self.random);
            state.token = Some(secret(&self.random));
        } else if !token.is_some_and(|given| same(given, state.token.as_deref())) {
            return None;
        }
        let token = state.token.clone()?;
        let run = secret(&self.random);
        state.run = Some(run.clone());
        state.turn = 0;
        state.heard = Some(self.clock());
        state.seen = None;
        state.delays.clear();
        state.needs_key = true;
        Some(Joined { token, run })
    }

    /// Whether the page `run` is the one that sends.
    #[must_use]
    pub fn sends(&self, run: &str) -> bool {
        same(run, lock(&self.state).run.as_deref())
    }

    /// The phone turned its camera off.
    pub fn leave(&self, run: &str) {
        if self.sends(run) {
            lock(&self.state).heard = None;
            lock(&self.sound).clear();
            lock(&self.decoder).rest();
        }
    }

    /// What to tell the page.
    #[must_use]
    pub fn told(&self) -> Told {
        let mut state = lock(&self.state);
        let mut wanted = state.wanted.clone();
        wanted.h264 &= !state.no_h264;
        let mut delays: Vec<f64> = state.delays.iter().copied().collect();
        delays.sort_by(f64::total_cmp);
        Told {
            wanted,
            key: std::mem::take(&mut state.needs_key),
            delay: delays.get(delays.len() / 2).copied(),
        }
    }

    /// Take the body of the request number `turn` of the page `run`.
    pub fn take(&self, run: &str, turn: u64, body: &[u8]) {
        let mut decoder = lock(&self.decoder);
        {
            let mut state = lock(&self.state);
            if !same(run, state.run.as_deref()) || turn <= state.turn {
                return;
            }
            if turn == 1 {
                decoder.restart();
            }
            state.turn = turn;
            state.heard = Some(self.clock());
        }
        // Of several JPEG pictures only the last is worth decoding.
        let last = records(body)
            .filter(|one| matches!(one, Record::Jpeg { .. }))
            .last();
        if let Some(Record::Jpeg { at, data }) = last {
            if let Ok(frame) = decoder.jpeg(data) {
                self.show(&mut decoder, at, frame);
            }
        }
        for record in records(body) {
            match record {
                Record::Jpeg { .. } => {}
                Record::H264 {
                    at,
                    key,
                    colors,
                    data,
                } => match decoder.h264((at, key, colors), data) {
                    Ok(Some((at, frame))) => self.show(&mut decoder, at, frame),
                    Ok(None) => {}
                    Err(Problem::NoDecoder) => lock(&self.state).no_h264 = true,
                    Err(_) => lock(&self.state).needs_key = true,
                },
                Record::Sound { rate, data } => {
                    if lock(&self.state).wanted.sound {
                        lock(&self.sound).push(data, rate);
                    }
                }
            }
        }
    }

    fn show(&self, decoder: &mut Decoder, at: f64, frame: Frame) {
        let now = self.clock();
        let mut state = lock(&self.state);
        state.numbers += 1;
        let number = state.numbers;
        state.seen = Some(now);
        if (0.0..10_000.0).contains(&(now - at)) {
            if state.delays.len() >= 60 {
                state.delays.pop_front();
            }
            state.delays.push_back(now - at);
        }
        let old = state.picture.replace(Arc::new(Shown { number, frame }));
        drop(state);
        if let Some(old) = old.and_then(Arc::into_inner) {
            decoder.give_back(old.frame.rgba);
        }
    }

    /// How the phone is now.
    #[must_use]
    pub fn now(&self) -> Now {
        let state = lock(&self.state);
        let now = self.clock();
        let within = |at: Option<f64>, most: f64| at.is_some_and(|at| now - at < most);
        if state.token.is_none() {
            return Now::Nobody;
        }
        if within(state.heard, SILENCE) {
            return match &state.picture {
                Some(picture) if within(state.seen, STILL) => Now::Live(Arc::clone(picture)),
                _ => Now::Joined,
            };
        }
        Now::Left(state.picture.clone())
    }

    /// The next `ms` milliseconds of sound, or nothing for silence.
    #[must_use]
    pub fn sound(&self, ms: u32) -> Option<Vec<f32>> {
        lock(&self.sound).pull(ms)
    }

    /// No source shows the plugin any more: give the memory back. The phone
    /// may come back with what it was given.
    pub fn rest(&self) {
        lock(&self.sound).clear();
        lock(&self.decoder).rest();
        let mut state = lock(&self.state);
        state.picture = None;
        state.heard = None;
        state.seen = None;
        state.needs_key = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const JPEG: &[u8] = include_bytes!("../tests/data/red-blue.jpg");

    fn body(at: f64) -> Vec<u8> {
        let mut out = vec![1, 0, 0, 0];
        out.extend(u32::try_from(JPEG.len()).unwrap().to_le_bytes());
        out.extend(at.to_le_bytes());
        out.extend(JPEG);
        out
    }

    #[test]
    fn a_code_is_good_once_and_the_phone_can_come_back() {
        let phone = Phone::new();
        assert!(matches!(phone.now(), Now::Nobody));
        let code = phone.secret();
        assert_eq!(phone.join(Some("wrong"), None), None);
        assert_eq!(phone.join(None, Some("")), None);
        let first = phone.join(Some(&code), None).unwrap();
        assert_eq!(phone.join(Some(&code), None), None, "used already");
        assert_ne!(phone.secret(), code);
        // The same phone, after its page was loaded again.
        let again = phone.join(Some(&code), Some(&first.token)).unwrap();
        assert_eq!(again.token, first.token);
        assert!(!phone.sends(&first.run) && phone.sends(&again.run));
        // Another phone: the first is out for good.
        let other = phone.join(Some(&phone.secret()), None).unwrap();
        assert!(!phone.sends(&again.run) && phone.sends(&other.run));
        assert_eq!(phone.join(None, Some(&first.token)), None);
    }

    #[test]
    fn pictures_of_the_phone_that_sends_are_shown_in_order() {
        let phone = Phone::new();
        let run = phone.join(Some(&phone.secret()), None).unwrap().run;
        assert!(matches!(phone.now(), Now::Joined));
        phone.take("another", 1, &body(0.0));
        assert!(matches!(phone.now(), Now::Joined));
        phone.take(&run, 1, &body(phone.clock()));
        let Now::Live(first) = phone.now() else {
            panic!("no picture");
        };
        assert_eq!((first.frame.width, first.frame.height), (32, 16));
        phone.take(&run, 1, &body(phone.clock()));
        phone.take(&run, 3, &body(phone.clock()));
        let Now::Live(next) = phone.now() else {
            panic!("no picture");
        };
        assert_eq!(next.number, first.number + 1, "a request counts once");
        assert!(phone.told().delay.is_some_and(|delay| delay < 1_000.0));
        phone.leave(&run);
        assert!(matches!(phone.now(), Now::Left(Some(_))));
        phone.rest();
        assert!(matches!(phone.now(), Now::Left(None)));
    }
}
