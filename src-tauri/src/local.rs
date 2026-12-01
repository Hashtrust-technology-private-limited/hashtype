//! Local mode: speech-to-text on this computer with Parakeet v3, so no audio leaves it.
//!
//! The model is about 670 MB, so it is not shipped with the app. It is downloaded once
//! from a pinned revision on Hugging Face, each file is checked against a known SHA-256
//! before it is used, and it can be deleted again from settings.

use reqwest::{header::RANGE, Client, StatusCode};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, Manager};
use transcribe_rs::onnx::{
    parakeet::{ParakeetModel, ParakeetParams},
    Quantization,
};

/// NVIDIA Parakeet TDT 0.6b v3 (CC-BY-4.0), converted to ONNX by istupakov. The revision
/// is pinned so the files cannot change underneath the checksums below.
const SOURCE: &str = "https://huggingface.co/istupakov/parakeet-tdt-0.6b-v3-onnx/resolve/8f23f0c03c8761650bdb5b40aaf3e40d2c15f1ce";

pub struct ModelFile {
    pub name: &'static str,
    pub size: u64,
    pub sha256: &'static str,
}

pub const FILES: [ModelFile; 4] = [
    ModelFile {
        name: "encoder-model.int8.onnx",
        size: 652_183_999,
        sha256: "6139d2fa7e1b086097b277c7149725edbab89cc7c7ae64b23c741be4055aff09",
    },
    ModelFile {
        name: "decoder_joint-model.int8.onnx",
        size: 18_202_004,
        sha256: "eea7483ee3d1a30375daedc8ed83e3960c91b098812127a0d99d1c8977667a70",
    },
    ModelFile {
        name: "nemo128.onnx",
        size: 139_764,
        sha256: "a9fde1486ebfcc08f328d75ad4610c67835fea58c73ba57e3209a6f6cf019e9f",
    },
    ModelFile {
        name: "vocab.txt",
        size: 93_939,
        sha256: "d58544679ea4bc6ac563d1f545eb7d474bd6cfa467f0a6e2c1dc1c7d37e3c35d",
    },
];

pub fn total_size() -> u64 {
    FILES.iter().map(|f| f.size).sum()
}

#[derive(Default)]
pub struct Local {
    /// Loaded on first use and kept, because loading takes a few seconds.
    model: Arc<Mutex<Option<ParakeetModel>>>,
    downloading: AtomicBool,
    cancel: AtomicBool,
    /// Bytes on disk so far, across all files, while downloading.
    done: AtomicU64,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    /// "missing", "downloading" or "ready"
    pub state: &'static str,
    /// Bytes on disk, including a download that was stopped part way.
    pub done: u64,
    pub total: u64,
    /// Why the last download stopped, if it failed.
    pub error: Option<String>,
}

fn dir(app: &AppHandle) -> Result<PathBuf, String> {
    let base = app.path().app_data_dir().map_err(|e| e.to_string())?;
    Ok(base.join("models").join("parakeet-v3"))
}

fn part(dir: &Path, file: &ModelFile) -> PathBuf {
    dir.join(format!("{}.part", file.name))
}

fn len(path: &Path) -> u64 {
    fs::metadata(path).map(|m| m.len()).unwrap_or(0)
}

/// Every file is in place. A file only gets its final name after its checksum passed,
/// so the size is enough to check here.
pub fn is_ready(dir: &Path) -> bool {
    FILES.iter().all(|f| len(&dir.join(f.name)) == f.size)
}

/// Bytes of one file already on disk: all of it, or a part-way download.
fn on_disk_one(dir: &Path, file: &ModelFile) -> u64 {
    if len(&dir.join(file.name)) == file.size {
        file.size
    } else {
        len(&part(dir, file)).min(file.size)
    }
}

fn on_disk(dir: &Path) -> u64 {
    FILES.iter().map(|f| on_disk_one(dir, f)).sum()
}

pub fn ready(app: &AppHandle) -> bool {
    dir(app).map(|d| is_ready(&d)).unwrap_or(false)
}

pub fn status(app: &AppHandle) -> Status {
    let local = app.state::<Local>();
    let total = total_size();
    let Ok(dir) = dir(app) else {
        return Status { state: "missing", done: 0, total, error: None };
    };
    if local.downloading.load(Ordering::SeqCst) {
        return Status { state: "downloading", done: local.done.load(Ordering::SeqCst), total, error: None };
    }
    if is_ready(&dir) {
        Status { state: "ready", done: total, total, error: None }
    } else {
        Status { state: "missing", done: on_disk(&dir), total, error: None }
    }
}

fn announce(app: &AppHandle, error: Option<String>) {
    let _ = app.emit("model-status", Status { error, ..status(app) });
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Feeds a file that is already on disk into the hasher, so a download can carry on
/// from where it stopped and still be checked as a whole.
fn hash_existing(path: &Path, hasher: &mut Sha256) -> std::io::Result<u64> {
    let mut file = File::open(path)?;
    let mut buf = vec![0u8; 1 << 20];
    let mut total = 0;
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            return Ok(total);
        }
        hasher.update(&buf[..n]);
        total += n as u64;
    }
}

/// Size and checksum must both match before a file is trusted.
fn verify(file: &ModelFile, size: u64, digest: &str) -> Result<(), String> {
    if size != file.size || digest != file.sha256 {
        return Err("The download did not match the expected file. Try again.".into());
    }
    Ok(())
}

fn net(e: reqwest::Error) -> String {
    if e.is_connect() || e.is_timeout() {
        "The download stopped. Check the internet connection and try again.".into()
    } else {
        format!("The download stopped: {e}")
    }
}

const CANCELLED: &str = "cancelled";

/// Downloads one file to `<name>.part`, carrying on from a part-way file if there is
/// one, and renames it into place once its checksum passes.
async fn fetch(app: &AppHandle, client: &Client, dir: &Path, file: &ModelFile) -> Result<(), String> {
    let local = app.state::<Local>();
    let target = dir.join(file.name);
    if len(&target) == file.size {
        return Ok(());
    }
    let _ = fs::remove_file(&target);
    let part = part(dir, file);
    if len(&part) > file.size {
        let _ = fs::remove_file(&part);
    }
    // Everything on disk apart from this file, so progress never steps back when some
    // of the other files arrived in an earlier run.
    let others = on_disk(dir) - on_disk_one(dir, file);

    let mut hasher = Sha256::new();
    let mut have = 0;
    if part.exists() {
        let path = part.clone();
        let (h, n) = tauri::async_runtime::spawn_blocking(move || {
            let mut h = Sha256::new();
            hash_existing(&path, &mut h).map(|n| (h, n))
        })
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| format!("Could not read the part-way download: {e}"))?;
        hasher = h;
        have = n;
    }

    if have < file.size {
        let mut request = client.get(format!("{SOURCE}/{}", file.name));
        if have > 0 {
            request = request.header(RANGE, format!("bytes={have}-"));
        }
        let mut resp = request.send().await.map_err(net)?;
        let mut out = match resp.status() {
            StatusCode::PARTIAL_CONTENT if have > 0 => OpenOptions::new().append(true).open(&part),
            StatusCode::OK => {
                // The server sent the whole file, so start it again.
                hasher = Sha256::new();
                have = 0;
                File::create(&part)
            }
            status => return Err(format!("The download failed (error {}).", status.as_u16())),
        }
        .map_err(|e| format!("Could not write the model: {e}"))?;

        let mut last = Instant::now();
        loop {
            // Wait for data in short steps, so Stop works even while the connection is stalled.
            let chunk = match tokio::time::timeout(Duration::from_millis(250), resp.chunk()).await {
                _ if local.cancel.load(Ordering::SeqCst) => return Err(CANCELLED.into()),
                Err(_) => continue,
                Ok(chunk) => chunk.map_err(net)?,
            };
            let Some(chunk) = chunk else { break };
            have += chunk.len() as u64;
            if have > file.size {
                drop(out);
                let _ = fs::remove_file(&part);
                return Err("The download did not match the expected file. Try again.".into());
            }
            out.write_all(&chunk).map_err(|e| format!("Could not write the model: {e}"))?;
            hasher.update(&chunk);
            local.done.store(others + have, Ordering::SeqCst);
            if last.elapsed() >= Duration::from_millis(200) {
                last = Instant::now();
                announce(app, None);
            }
        }
        out.sync_all().map_err(|e| format!("Could not write the model: {e}"))?;
    }

    if let Err(e) = verify(file, have, &hex(&hasher.finalize())) {
        let _ = fs::remove_file(&part);
        return Err(e);
    }
    fs::rename(&part, &target).map_err(|e| format!("Could not save the model: {e}"))
}

async fn fetch_all(app: &AppHandle) -> Result<(), String> {
    let dir = dir(app)?;
    fs::create_dir_all(&dir).map_err(|e| format!("Could not create the model folder: {e}"))?;
    let client = Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .read_timeout(Duration::from_secs(30))
        .build()
        .map_err(|e| e.to_string())?;
    let local = app.state::<Local>();
    // Small files first, so a problem with the address shows up straight away.
    let mut order: Vec<&ModelFile> = FILES.iter().collect();
    order.sort_by_key(|f| f.size);
    for file in order {
        fetch(app, &client, &dir, file).await?;
        local.done.store(on_disk(&dir), Ordering::SeqCst);
    }
    Ok(())
}

/// Starts the download in the background. Progress arrives as "model-status" events.
pub fn start_download(app: &AppHandle) {
    let local = app.state::<Local>();
    if local.downloading.swap(true, Ordering::SeqCst) {
        return;
    }
    local.cancel.store(false, Ordering::SeqCst);
    local.done.store(dir(app).map(|d| on_disk(&d)).unwrap_or(0), Ordering::SeqCst);
    announce(app, None);
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let result = fetch_all(&app).await;
        app.state::<Local>().downloading.store(false, Ordering::SeqCst);
        match result {
            Ok(()) => {
                announce(&app, None);
                // The model takes a lot of memory: load it only if local mode is on.
                let mode = app.state::<crate::store::AppState>().data.lock().unwrap().settings.mode.clone();
                if mode == "local" {
                    warm(&app);
                }
            }
            Err(e) if e == CANCELLED => announce(&app, None),
            Err(e) => announce(&app, Some(e)),
        }
    });
}

/// Stops a download. What has arrived is kept, so it can carry on later.
pub fn cancel_download(app: &AppHandle) {
    app.state::<Local>().cancel.store(true, Ordering::SeqCst);
}

/// Frees the memory the loaded model uses, for example when switching to cloud.
pub fn unload(app: &AppHandle) {
    let model = app.state::<Local>().model.clone();
    // The lock is held while speech is being transcribed, so wait for it off the caller's thread.
    tauri::async_runtime::spawn_blocking(move || {
        *model.lock().unwrap_or_else(|e| e.into_inner()) = None;
    });
}

/// Removes the model files, including a part-way download.
pub fn delete(app: &AppHandle) -> Result<(), String> {
    let local = app.state::<Local>();
    if local.downloading.load(Ordering::SeqCst) {
        return Err("Stop the download first.".into());
    }
    *local.model.lock().unwrap_or_else(|e| e.into_inner()) = None;
    let dir = dir(app)?;
    if dir.exists() {
        fs::remove_dir_all(&dir).map_err(|e| format!("Could not delete the model: {e}"))?;
    }
    announce(app, None);
    Ok(())
}

fn load(dir: &Path) -> Result<ParakeetModel, String> {
    if !is_ready(dir) {
        return Err("Download the local speech model in Settings first.".into());
    }
    ParakeetModel::load(dir, &Quantization::Int8).map_err(|e| format!("Could not load the speech model: {e}"))
}

/// Loads the model ahead of the first words, so they are not kept waiting for it.
pub fn warm(app: &AppHandle) {
    let model = app.state::<Local>().model.clone();
    let Ok(dir) = dir(app) else { return };
    tauri::async_runtime::spawn_blocking(move || {
        let mut slot = model.lock().unwrap_or_else(|e| e.into_inner());
        if slot.is_none() {
            *slot = load(&dir).ok();
        }
    });
}

fn transcribe_in(slot: &Mutex<Option<ParakeetModel>>, dir: &Path, samples: &[f32]) -> Result<String, String> {
    let mut slot = slot.lock().unwrap_or_else(|e| e.into_inner());
    if slot.is_none() {
        *slot = Some(load(dir)?);
    }
    let model = slot.as_mut().expect("loaded just above");
    let result = model
        .transcribe_with(samples, &ParakeetParams::default())
        .map_err(|e| format!("Local speech-to-text failed: {e}"))?;
    Ok(result.text.trim().to_string())
}

/// Turns 16 kHz mono audio into text on this computer.
pub async fn transcribe(app: &AppHandle, samples: Vec<f32>) -> Result<String, String> {
    let model = app.state::<Local>().model.clone();
    let dir = dir(app)?;
    tauri::async_runtime::spawn_blocking(move || transcribe_in(&model, &dir, &samples))
        .await
        .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("hashtype-local-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn the_catalogue_adds_up() {
        assert_eq!(total_size(), 670_619_706);
        for f in &FILES {
            assert_eq!(f.sha256.len(), 64);
            assert!(f.sha256.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
        }
    }

    #[test]
    fn a_file_is_trusted_only_when_size_and_checksum_match() {
        let file = ModelFile {
            name: "x",
            size: 5,
            // sha256 of "hello"
            sha256: "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824",
        };
        let digest = hex(&Sha256::digest(b"hello"));
        assert!(verify(&file, 5, &digest).is_ok());
        assert!(verify(&file, 4, &digest).is_err());
        assert!(verify(&file, 5, &hex(&Sha256::digest(b"hellp"))).is_err());
    }

    #[test]
    fn a_part_way_file_hashes_the_same_as_the_whole() {
        let dir = scratch("resume");
        let path = dir.join("half.part");
        fs::write(&path, b"hel").unwrap();
        let mut hasher = Sha256::new();
        assert_eq!(hash_existing(&path, &mut hasher).unwrap(), 3);
        hasher.update(b"lo");
        assert_eq!(hex(&hasher.finalize()), hex(&Sha256::digest(b"hello")));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_model_is_ready_only_when_every_file_is_whole() {
        let dir = scratch("ready");
        assert!(!is_ready(&dir));
        assert_eq!(on_disk(&dir), 0);
        // A part-way download counts toward progress but not toward ready.
        fs::write(part(&dir, &FILES[3]), vec![0u8; 100]).unwrap();
        assert_eq!(on_disk(&dir), 100);
        assert!(!is_ready(&dir));
        assert!(load(&dir).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    /// Runs the real model. Needs the files, so it only runs when pointed at them:
    /// HASHTYPE_MODEL_DIR=/path/to/parakeet-v3 HASHTYPE_TEST_WAV=/path/to/16k-mono.wav
    #[test]
    fn real_speech_becomes_text() {
        let (Ok(dir), Ok(wav)) = (std::env::var("HASHTYPE_MODEL_DIR"), std::env::var("HASHTYPE_TEST_WAV")) else {
            return;
        };
        let dir = PathBuf::from(dir);
        for f in &FILES {
            let mut hasher = Sha256::new();
            let size = hash_existing(&dir.join(f.name), &mut hasher).unwrap();
            verify(f, size, &hex(&hasher.finalize())).unwrap_or_else(|_| panic!("{} does not match", f.name));
        }
        let mut reader = hound::WavReader::open(wav).unwrap();
        assert_eq!(reader.spec().sample_rate, crate::audio::TARGET_RATE);
        let samples: Vec<f32> = reader.samples::<i16>().map(|s| s.unwrap() as f32 / 32768.0).collect();
        let slot = Mutex::new(None);
        let started = Instant::now();
        let text = transcribe_in(&slot, &dir, &samples).unwrap();
        println!("heard in {:?}: {text}", started.elapsed());
        let again = Instant::now();
        transcribe_in(&slot, &dir, &samples).unwrap();
        println!("second time: {:?}", again.elapsed());
        assert!(text.to_lowercase().contains("ask not what your country can do for you"), "{text}");
    }
}
