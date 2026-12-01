//! Microphone recording. The audio stream lives on its own thread, because on some
//! systems a stream cannot move between threads. `Recorder` just sends it commands.

use cpal::{
    traits::{DeviceTrait, HostTrait, StreamTrait},
    SampleFormat, Stream,
};
use std::{
    io::Cursor,
    sync::{
        mpsc::{channel, Sender},
        Arc, Mutex,
    },
    thread,
};

/// What speech models expect: 16 kHz, one channel.
pub const TARGET_RATE: u32 = 16_000;
/// Stop collecting after ten minutes so a stuck key cannot fill memory.
const MAX_SECONDS: usize = 600;

pub struct Recording {
    /// Mono samples at `TARGET_RATE`.
    pub samples: Vec<f32>,
}

impl Recording {
    pub fn seconds(&self) -> f32 {
        self.samples.len() as f32 / TARGET_RATE as f32
    }

    /// True when almost none of the recording rises above very quiet, which means
    /// nothing was said or the microphone is muted. A short burst does not count as
    /// speech: the start sound and the click of the key are picked up by the microphone
    /// too, and the shortest word is longer than they are.
    pub fn is_silent(&self) -> bool {
        const FRAME: usize = TARGET_RATE as usize / 50; // 20 ms
        const SHORTEST_SPEECH: usize = 8; // frames, 160 ms
        // A frame is loud when a tenth of it is, so a lone spike does not make one.
        let loud = self
            .samples
            .chunks(FRAME)
            .filter(|frame| frame.iter().filter(|s| s.abs() >= 0.01).count() >= FRAME / 10)
            .count();
        loud < SHORTEST_SPEECH
    }

    /// 16-bit mono WAV, ready to upload.
    pub fn to_wav(&self) -> Result<Vec<u8>, String> {
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: TARGET_RATE,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut out = Cursor::new(Vec::new());
        {
            let mut w = hound::WavWriter::new(&mut out, spec).map_err(|e| e.to_string())?;
            for s in &self.samples {
                let v = (s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16;
                w.write_sample(v).map_err(|e| e.to_string())?;
            }
            w.finalize().map_err(|e| e.to_string())?;
        }
        Ok(out.into_inner())
    }
}

enum Cmd {
    Start(Sender<Result<(), String>>),
    Stop(Sender<Option<Recording>>),
}

pub struct Recorder {
    tx: Mutex<Sender<Cmd>>,
}

struct Active {
    _stream: Stream,
    buffer: Arc<Mutex<Vec<f32>>>,
    rate: u32,
    channels: usize,
}

impl Recorder {
    pub fn new() -> Self {
        let (tx, rx) = channel::<Cmd>();
        thread::spawn(move || {
            let mut active: Option<Active> = None;
            for cmd in rx {
                match cmd {
                    Cmd::Start(reply) => {
                        active = None; // drop any earlier stream first
                        let result = open().map(|a| active = Some(a));
                        let _ = reply.send(result);
                    }
                    Cmd::Stop(reply) => {
                        let recording = active.take().map(|a| {
                            let raw = std::mem::take(&mut *a.buffer.lock().unwrap());
                            Recording {
                                samples: resample(&to_mono(&raw, a.channels), a.rate, TARGET_RATE),
                            }
                        });
                        let _ = reply.send(recording);
                    }
                }
            }
        });
        Self { tx: Mutex::new(tx) }
    }

    /// Opens the default microphone and starts collecting sound.
    pub fn start(&self) -> Result<(), String> {
        let (reply, result) = channel();
        self.tx
            .lock()
            .unwrap()
            .send(Cmd::Start(reply))
            .map_err(|e| e.to_string())?;
        result.recv().map_err(|e| e.to_string())?
    }

    /// Stops and returns what was recorded, or `None` if nothing was being recorded.
    pub fn stop(&self) -> Option<Recording> {
        let (reply, result) = channel();
        self.tx.lock().unwrap().send(Cmd::Stop(reply)).ok()?;
        result.recv().ok()?
    }
}

fn open() -> Result<Active, String> {
    let device = cpal::default_host()
        .default_input_device()
        .ok_or("No microphone found.")?;
    let config = device
        .default_input_config()
        .map_err(|e| format!("Could not open the microphone: {e}"))?;
    let rate = config.sample_rate() as u32;
    let channels = config.channels() as usize;
    let buffer = Arc::new(Mutex::new(Vec::<f32>::new()));
    let limit = rate as usize * channels * MAX_SECONDS;
    let on_error = |e| eprintln!("hashtype: microphone error: {e}");

    macro_rules! stream {
        ($t:ty, $convert:expr) => {{
            let buffer = buffer.clone();
            device.build_input_stream(
                config.into(),
                move |data: &[$t], _: &_| {
                    if let Ok(mut b) = buffer.try_lock() {
                        if b.len() < limit {
                            b.extend(data.iter().map($convert));
                        }
                    }
                },
                on_error,
                None,
            )
        }};
    }
    let stream = match config.sample_format() {
        SampleFormat::F32 => stream!(f32, |s: &f32| *s),
        SampleFormat::I16 => stream!(i16, |s: &i16| *s as f32 / i16::MAX as f32),
        SampleFormat::U16 => stream!(u16, |s: &u16| (*s as f32 - 32768.0) / 32768.0),
        SampleFormat::I32 => stream!(i32, |s: &i32| *s as f32 / i32::MAX as f32),
        other => return Err(format!("Unsupported microphone format: {other}")),
    }
    .map_err(|e| format!("Could not open the microphone: {e}"))?;
    stream
        .play()
        .map_err(|e| format!("Could not start the microphone: {e}"))?;
    Ok(Active {
        _stream: stream,
        buffer,
        rate,
        channels,
    })
}

/// Averages interleaved channels into one.
pub fn to_mono(samples: &[f32], channels: usize) -> Vec<f32> {
    if channels <= 1 {
        return samples.to_vec();
    }
    samples
        .chunks_exact(channels)
        .map(|frame| frame.iter().sum::<f32>() / channels as f32)
        .collect()
}

/// Changes the sample rate. Going down, each output sample is the average of the input
/// samples it covers, which is enough filtering for speech. Going up, it interpolates.
pub fn resample(input: &[f32], from: u32, to: u32) -> Vec<f32> {
    if from == to || input.is_empty() {
        return input.to_vec();
    }
    let ratio = from as f64 / to as f64;
    let out_len = (input.len() as f64 / ratio).floor() as usize;
    let mut out = Vec::with_capacity(out_len);
    for i in 0..out_len {
        let start = i as f64 * ratio;
        if ratio > 1.0 {
            let a = start as usize;
            let b = (((i + 1) as f64 * ratio) as usize).clamp(a + 1, input.len());
            out.push(input[a..b].iter().sum::<f32>() / (b - a) as f32);
        } else {
            let a = start as usize;
            let b = (a + 1).min(input.len() - 1);
            let t = (start - a as f64) as f32;
            out.push(input[a] * (1.0 - t) + input[b] * t);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mono_averages_channels() {
        assert_eq!(to_mono(&[1.0, 0.0, 0.5, 0.5], 2), vec![0.5, 0.5]);
    }

    #[test]
    fn resample_changes_length_by_the_rate_ratio() {
        let one_second = vec![0.25f32; 48_000];
        let out = resample(&one_second, 48_000, 16_000);
        assert_eq!(out.len(), 16_000);
        assert!(out.iter().all(|s| (s - 0.25).abs() < 1e-6));
        assert_eq!(resample(&vec![0.0; 44_100], 44_100, 16_000).len(), 16_000);
        assert_eq!(resample(&vec![0.0; 8_000], 8_000, 16_000).len(), 16_000);
    }

    #[test]
    fn wav_has_header_and_two_bytes_per_sample() {
        let r = Recording { samples: vec![0.0; 1600] };
        assert_eq!(r.to_wav().unwrap().len(), 44 + 3200);
        assert!(r.is_silent());
        assert!((r.seconds() - 0.1).abs() < 1e-6);
    }

    #[test]
    fn a_tick_is_not_speech_but_a_short_word_is() {
        let second = TARGET_RATE as usize;
        let with_burst = |loud: usize| {
            let mut samples = vec![0.0f32; second];
            samples[2000..2000 + loud].fill(0.3);
            Recording { samples }
        };
        // The 70 ms start sound, or the click of the key.
        assert!(with_burst(second * 70 / 1000).is_silent());
        // "OK" takes about a quarter of a second.
        assert!(!with_burst(second / 4).is_silent());
        // Spikes of a single sample, however many frames they land in, are not speech.
        let mut samples = vec![0.0f32; second];
        samples.iter_mut().step_by(second / 50).for_each(|s| *s = 0.5);
        assert!(Recording { samples }.is_silent());
    }
}
