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
    /// Not played yet. It arrives with todo reminders.
    #[allow(dead_code)]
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

    /// How long the start sound lasts, so the microphone can open after it.
    pub const START_LENGTH: Duration = Duration::from_millis(70);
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

/// Plays through the default output on a short-lived thread and returns at once.
/// The system volume applies on top of `volume` (0 to 1). Failures are silent: a missing
/// sound must never get in the way of dictation.
pub fn play_now(set: &str, sound: Sound, volume: f32) {
    let Some((samples, rate)) = decode(wav(set, sound)) else {
        return;
    };
    let volume = volume.clamp(0.0, 1.0);
    thread::spawn(move || {
        let Some(device) = cpal::default_host().default_output_device() else {
            return;
        };
        let Ok(config) = device.default_output_config() else {
            return;
        };
        let channels = config.channels() as usize;
        let samples = crate::audio::resample(&samples, rate, config.sample_rate() as u32);
        let seconds = samples.len() as f32 / config.sample_rate() as f32;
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
        if stream.play().is_ok() {
            // Keep the stream alive until the sound has finished, plus a little slack.
            thread::sleep(Duration::from_secs_f32(seconds + 0.15));
        }
    });
}

/// Plays a sound if sounds are switched on in settings.
pub fn play(app: &AppHandle, sound: Sound) {
    let state = app.state::<AppState>();
    let (on, set, volume) = {
        let data = state.data.lock().unwrap();
        (
            data.settings.sounds,
            data.settings.sound_set.clone(),
            data.settings.sound_volume,
        )
    };
    if on {
        play_now(&set, sound, volume);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SETS: [&str; 3] = ["soft", "wood", "glass"];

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
    fn the_start_sound_fits_the_wait_before_the_microphone_opens() {
        let (samples, rate) = decode(wav("soft", Sound::Start)).unwrap();
        assert!(Duration::from_secs_f32(samples.len() as f32 / rate as f32) <= Sound::START_LENGTH);
    }
}
