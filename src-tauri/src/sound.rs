//! The short sounds that say what happened without looking at the screen. They are made
//! by `sounds/generate.py` and built into the app, in three sets to choose from.

use crate::store::AppState;
use cpal::{
    traits::{DeviceTrait, HostTrait, StreamTrait},
    SampleFormat,
};
use std::{
    io::Cursor,
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};
use tauri::{AppHandle, Manager};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sound {
    Start,
    Stop,
    Typed,
    Todo,
    Learning,
    Ticked,
    Error,
    Reminder,
}

impl Sound {
    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "start" => Self::Start,
            "stop" => Self::Stop,
            "typed" => Self::Typed,
            "todo" => Self::Todo,
            "learning" => Self::Learning,
            "ticked" => Self::Ticked,
            "error" => Self::Error,
            "reminder" => Self::Reminder,
            _ => return None,
        })
    }
}

macro_rules! set {
    ($dir:literal) => {
        |sound: Sound| -> &'static [u8] {
            match sound {
                Sound::Start => include_bytes!(concat!("../sounds/", $dir, "/start.wav")),
                Sound::Stop => include_bytes!(concat!("../sounds/", $dir, "/stop.wav")),
                Sound::Typed => include_bytes!(concat!("../sounds/", $dir, "/typed.wav")),
                Sound::Todo => include_bytes!(concat!("../sounds/", $dir, "/todo.wav")),
                Sound::Learning => include_bytes!(concat!("../sounds/", $dir, "/learning.wav")),
                Sound::Ticked => include_bytes!(concat!("../sounds/", $dir, "/ticked.wav")),
                Sound::Error => include_bytes!(concat!("../sounds/", $dir, "/error.wav")),
                Sound::Reminder => include_bytes!(concat!("../sounds/", $dir, "/reminder.wav")),
            }
        }
    };
}

fn wav(set: &str, sound: Sound) -> &'static [u8] {
    match set {
        "wood" => set!("wood")(sound),
        "glass" => set!("glass")(sound),
        _ => set!("soft")(sound),
    }
}

/// Mono samples and their rate.
fn decode(bytes: &[u8]) -> Option<(Vec<f32>, u32)> {
    let mut reader = hound::WavReader::new(Cursor::new(bytes)).ok()?;
    let rate = reader.spec().sample_rate;
    let samples = reader
        .samples::<i16>()
        .filter_map(Result::ok)
        .map(|s| s as f32 / i16::MAX as f32)
        .collect();
    Some((samples, rate))
}

/// Plays through the default output and returns once the whole sound has been handed
/// to the device, plus `tail` for it to leave the speaker. Gives up quietly if there is
/// no output device or it stalls: a missing sound must never get in the way of dictation.
fn play_and_wait(set: &str, sound: Sound, volume: f32, tail: Duration) {
    let Some((samples, rate)) = decode(wav(set, sound)) else {
        return;
    };
    let volume = volume.clamp(0.0, 1.0);
    let Some(device) = cpal::default_host().default_output_device() else {
        return;
    };
    let Ok(config) = device.default_output_config() else {
        return;
    };
    let channels = config.channels() as usize;
    let samples = crate::audio::resample(&samples, rate, config.sample_rate() as u32);
    let total = samples.len();
    let seconds = total as f32 / config.sample_rate() as f32;
    let source = Arc::new(Mutex::new((samples, 0usize)));

    macro_rules! stream {
        ($t:ty, $convert:expr) => {{
            let source = source.clone();
            device.build_output_stream(
                config.into(),
                move |out: &mut [$t], _: &_| {
                    let mut guard = source.lock().unwrap();
                    let (samples, position) = &mut *guard;
                    for frame in out.chunks_mut(channels) {
                        let s = samples.get(*position).copied().unwrap_or(0.0) * volume;
                        *position += 1;
                        frame.fill($convert(s));
                    }
                },
                |_| {},
                None,
            )
        }};
    }
    let stream = match config.sample_format() {
        SampleFormat::F32 => stream!(f32, |s: f32| s),
        SampleFormat::I16 => stream!(i16, |s: f32| (s * i16::MAX as f32) as i16),
        SampleFormat::U16 => stream!(u16, |s: f32| ((s + 1.0) * 32767.5) as u16),
        _ => return,
    };
    let Ok(stream) = stream else {
        return;
    };
    if stream.play().is_err() {
        return;
    }
    // Wait until the device has taken every sample. Starting an output stream takes an
    // unknown moment, so the sound's own length is not a safe wait.
    let give_up = std::time::Instant::now() + Duration::from_secs_f32(seconds + 0.5);
    while source.lock().unwrap().1 < total && std::time::Instant::now() < give_up {
        thread::sleep(Duration::from_millis(5));
    }
    thread::sleep(tail);
}

/// Plays on a short-lived thread and returns at once. The system volume applies on top
/// of `volume` (0 to 1).
pub fn play_now(set: &str, sound: Sound, volume: f32) {
    let set = set.to_string();
    thread::spawn(move || play_and_wait(&set, sound, volume, Duration::from_millis(150)));
}

fn sound_settings(app: &AppHandle) -> (bool, String, f32) {
    let state = app.state::<AppState>();
    let data = state.data.lock().unwrap();
    (
        data.settings.sounds,
        data.settings.sound_set.clone(),
        data.settings.sound_volume,
    )
}

/// Who plays the chime that goes with a reminder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Chime {
    /// Nobody: it is switched off, or the system is in Do Not Disturb.
    Silent,
    /// Hashtype, in the chosen sound set.
    Ours,
    /// The system, with the notification, so that it can leave it out in a Focus.
    Systems,
}

/// The reminder chime has its own switch as well as the main one, and stays silent in
/// Do Not Disturb, when the notification it goes with is being held back anyway.
pub fn reminder_chime(app: &AppHandle) -> Chime {
    let (on, quiet_in_focus) = {
        let state = app.state::<AppState>();
        let data = state.data.lock().unwrap();
        (data.settings.sounds && data.settings.reminder_sound, data.settings.quiet_in_focus)
    };
    choose_chime(on, quiet_in_focus, crate::quiet::SYSTEM_PLAYS_CHIME, crate::quiet::active)
}

fn choose_chime(on: bool, quiet_in_focus: bool, system_plays: bool, in_focus: impl Fn() -> bool) -> Chime {
    if !on {
        Chime::Silent
    } else if !quiet_in_focus {
        Chime::Ours
    } else if system_plays {
        Chime::Systems
    } else if in_focus() {
        Chime::Silent
    } else {
        Chime::Ours
    }
}

/// Plays a sound if sounds are switched on in settings.
pub fn play(app: &AppHandle, sound: Sound) {
    let (on, set, volume) = sound_settings(app);
    if on {
        play_now(&set, sound, volume);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SETS: [&str; 3] = ["soft", "wood", "glass"];

    #[test]
    fn the_reminder_chime_respects_do_not_disturb() {
        let (focus, no_focus) = (|| true, || false);
        assert_eq!(choose_chime(false, true, false, no_focus), Chime::Silent);
        assert_eq!(choose_chime(true, true, false, no_focus), Chime::Ours);
        assert_eq!(choose_chime(true, true, false, focus), Chime::Silent);
        // With the setting off, the chime plays whatever the system is doing.
        assert_eq!(choose_chime(true, false, false, focus), Chime::Ours);
        assert_eq!(choose_chime(true, false, true, focus), Chime::Ours);
        // Where the system cannot be asked, it plays the chime itself.
        assert_eq!(choose_chime(true, true, true, no_focus), Chime::Systems);
    }

    #[test]
    fn every_sound_in_every_set_is_built_in_and_short() {
        for set in SETS {
            for name in ["start", "stop", "typed", "todo", "learning", "ticked", "error", "reminder"] {
                let sound = Sound::from_name(name).unwrap();
                let (samples, rate) = decode(wav(set, sound)).expect("valid WAV");
                let seconds = samples.len() as f32 / rate as f32;
                let limit = if sound == Sound::Reminder { 1.0 } else { 0.34 };
                assert!(seconds > 0.0 && seconds <= limit, "{set}/{name} is {seconds}s");
                assert!(samples.iter().all(|s| s.abs() <= 0.51), "{set}/{name} is too loud");
            }
        }
    }

    #[test]
    fn the_start_sound_is_short_enough_to_wait_for() {
        for set in SETS {
            let (samples, rate) = decode(wav(set, Sound::Start)).unwrap();
            assert!(samples.len() as f32 / rate as f32 <= 0.08, "{set} start sound is too long");
        }
    }
}
