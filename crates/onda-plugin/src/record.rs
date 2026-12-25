//! Writes an MP4: H.264 from the graphics card's encoder when there is one, and the
//! project's own audio, untouched by any loopback.
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering::*};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::Arc;
use windows::core::{Result, HSTRING};
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::{Com::*, LibraryLoader::{GetProcAddress, LoadLibraryW}};

/// Media Foundation, loaded only when somebody records: Windows N comes without it, and there
/// the rest of the plugin still has to work.
mod mf {
    use super::*;
    use windows::core::{s, w, Interface, HRESULT, PCSTR, PCWSTR};
    use windows::Win32::Foundation::E_NOTIMPL;
    type P = *mut std::ffi::c_void;
    fn get(plat: bool, name: PCSTR) -> Result<unsafe extern "system" fn() -> isize> {
        unsafe {
            let m = LoadLibraryW(if plat { w!("mfplat.dll") } else { w!("mfreadwrite.dll") })?;
            GetProcAddress(m, name).ok_or(E_NOTIMPL.into())
        }
    }
    macro_rules! make { ($name:ident, $sym:literal, $out:ty, ($($a:ident: $t:ty),*)) => {
        pub unsafe fn $name($($a: $t),*) -> Result<$out> {
            let f: unsafe extern "system" fn($($t,)* *mut P) -> HRESULT = std::mem::transmute(get(true, s!($sym))?);
            let mut p: P = std::ptr::null_mut();
            f($($a,)* &mut p).ok()?;
            Ok(<$out>::from_raw(p))
        }
    } }
    make!(media_type, "MFCreateMediaType", IMFMediaType, ());
    make!(sample, "MFCreateSample", IMFSample, ());
    make!(buffer, "MFCreateMemoryBuffer", IMFMediaBuffer, (n: u32));
    pub unsafe fn attributes(n: u32) -> Result<IMFAttributes> {
        let f: unsafe extern "system" fn(*mut P, u32) -> HRESULT = std::mem::transmute(get(true, s!("MFCreateAttributes"))?);
        let mut p: P = std::ptr::null_mut();
        f(&mut p, n).ok()?;
        Ok(IMFAttributes::from_raw(p))
    }
    pub unsafe fn writer(url: &HSTRING, a: &IMFAttributes) -> Result<IMFSinkWriter> {
        let f: unsafe extern "system" fn(PCWSTR, P, P, *mut P) -> HRESULT = std::mem::transmute(get(false, s!("MFCreateSinkWriterFromURL"))?);
        let mut p: P = std::ptr::null_mut();
        f(PCWSTR(url.as_ptr()), std::ptr::null_mut(), a.as_raw(), &mut p).ok()?;
        Ok(IMFSinkWriter::from_raw(p))
    }
    pub unsafe fn startup() -> Result<()> {
        let f: unsafe extern "system" fn(u32, u32) -> HRESULT = std::mem::transmute(get(true, s!("MFStartup"))?);
        f(MF_VERSION, MFSTARTUP_FULL).ok()
    }
    pub unsafe fn shutdown() {
        if let Ok(f) = get(true, s!("MFShutdown")) { let f: unsafe extern "system" fn() -> HRESULT = std::mem::transmute(f); let _ = f(); }
    }
}

pub enum Msg { Picture { at: u64, nv12: Vec<u8> }, Sound(Vec<f32>), Done }

pub struct Recorder { tx: Sender<Msg>, waiting: Arc<AtomicUsize>, thread: Option<std::thread::JoinHandle<Result<()>>>, pub path: PathBuf, pub dropped: u32 }

pub const FPS: u64 = 60;

impl Recorder {
    pub fn start(path: PathBuf, w: u32, h: u32, rate: u32) -> std::result::Result<Recorder, String> {
        let (tx, rx) = std::sync::mpsc::channel();
        let waiting = Arc::new(AtomicUsize::new(0));
        let left = waiting.clone();
        let (ok_tx, ok_rx) = std::sync::mpsc::channel();
        let p = path.clone();
        let thread = std::thread::Builder::new().name("onda film".into()).spawn(move || unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            mf::startup()?;
            let r = write(&p, w, h, rate, rx, ok_tx, &left);
            mf::shutdown();
            CoUninitialize();
            r
        }).map_err(|e| e.to_string())?;
        match ok_rx.recv() {
            Ok(Ok(())) => Ok(Recorder { tx, waiting, thread: Some(thread), path, dropped: 0 }),
            Ok(Err(e)) => Err(e),
            Err(_) => Err(match thread.join() { Ok(Err(e)) => e.to_string(), _ => "the encoder stopped".into() }),
        }
    }
    pub fn picture(&mut self, at: u64, nv12: Vec<u8>) {
        // better to miss a frame than to stall her
        if self.waiting.load(Relaxed) > 24 { self.dropped += 1; return }
        self.waiting.fetch_add(1, Relaxed);
        let _ = self.tx.send(Msg::Picture { at, nv12 });
    }
    pub fn sound(&self, s: Vec<f32>) { let _ = self.tx.send(Msg::Sound(s)); }
    pub fn stop(&mut self) { let _ = self.tx.send(Msg::Done); }
    /// `None` while the file is still being finished.
    pub fn result(&mut self) -> Option<std::result::Result<PathBuf, String>> {
        if !self.thread.as_ref()?.is_finished() { return None }
        Some(match self.thread.take()?.join() {
            Ok(Ok(())) => Ok(self.path.clone()),
            Ok(Err(e)) => Err(e.message()),
            Err(_) => Err("the encoder stopped".into()),
        })
    }
}

fn pair(a: u32, b: u32) -> u64 { (a as u64) << 32 | b as u64 }

unsafe fn video(kind: &windows::core::GUID, w: u32, h: u32) -> Result<IMFMediaType> {
    let t = mf::media_type()?;
    t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
    t.SetGUID(&MF_MT_SUBTYPE, kind)?;
    t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
    t.SetUINT64(&MF_MT_FRAME_SIZE, pair(w, h))?;
    t.SetUINT64(&MF_MT_FRAME_RATE, pair(FPS as u32, 1))?;
    t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pair(1, 1))?;
    t.SetUINT32(&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0 as u32)?;
    t.SetUINT32(&MF_MT_VIDEO_PRIMARIES, MFVideoPrimaries_BT709.0 as u32)?;
    t.SetUINT32(&MF_MT_TRANSFER_FUNCTION, MFVideoTransFunc_709.0 as u32)?;
    t.SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0 as u32)?;
    Ok(t)
}

unsafe fn audio(kind: &windows::core::GUID, rate: u32) -> Result<IMFMediaType> {
    let t = mf::media_type()?;
    t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
    t.SetGUID(&MF_MT_SUBTYPE, kind)?;
    t.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
    t.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, rate)?;
    t.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2)?;
    Ok(t)
}

unsafe fn sample(data: &[u8], at: i64, long: i64) -> Result<IMFSample> {
    let b = mf::buffer(data.len() as u32)?;
    let mut p = std::ptr::null_mut();
    b.Lock(&mut p, None, None)?;
    std::ptr::copy_nonoverlapping(data.as_ptr(), p, data.len());
    b.Unlock()?;
    b.SetCurrentLength(data.len() as u32)?;
    let s = mf::sample()?;
    s.AddBuffer(&b)?;
    s.SetSampleTime(at)?;
    s.SetSampleDuration(long)?;
    Ok(s)
}

unsafe fn open(path: &Path, w: u32, h: u32, out_rate: u32, hardware: bool) -> Result<(IMFSinkWriter, u32, u32)> {
    let a = mf::attributes(3)?;
    a.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, hardware as u32)?;
    a.SetUINT32(&MF_SINK_WRITER_DISABLE_THROTTLING, 1)?;
    let k = mf::writer(&HSTRING::from(path), &a)?;
    let v = video(&MFVideoFormat_H264, w, h)?;
    // enough that glass and ripples survive a second encode by YouTube or Instagram
    v.SetUINT32(&MF_MT_AVG_BITRATE, (w as u64 * h as u64 * FPS * 16 / 100) as u32)?;
    v.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_High.0 as u32)?;
    let vi = k.AddStream(&v)?;
    k.SetInputMediaType(vi, &video(&MFVideoFormat_NV12, w, h)?, None)?;
    let s = audio(&MFAudioFormat_AAC, out_rate)?;
    s.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, 24000)?;
    let ai = k.AddStream(&s)?;
    let pcm = audio(&MFAudioFormat_PCM, out_rate)?;
    pcm.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 4)?;
    pcm.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, out_rate * 4)?;
    k.SetInputMediaType(ai, &pcm, None)?;
    k.BeginWriting()?;
    Ok((k, vi, ai))
}

unsafe fn write(path: &Path, w: u32, h: u32, rate: u32, rx: Receiver<Msg>, ok: std::sync::mpsc::Sender<std::result::Result<(), String>>, left: &AtomicUsize) -> Result<()> {
    let out_rate = if rate == 44100 { 44100 } else { 48000 };
    // the graphics card's encoder first, then Windows' own
    let (k, vi, ai) = match open(path, w, h, out_rate, true).or_else(|e| {
        crate::log(&format!("record: no hardware encoder ({})", e.message()));
        // the first attempt may still hold the file for a moment
        for _ in 0..20 {
            if !path.exists() || std::fs::remove_file(path).is_ok() { break }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        open(path, w, h, out_rate, false)
    }) {
        Ok(k) => { let _ = ok.send(Ok(())); k }
        Err(e) => { let _ = ok.send(Err(e.message())); return Err(e) }
    };
    let mut res = Resampler::new(rate, out_rate);
    let mut sent = 0i64;
    let tick = |n: i64, per: i64| (n as i128 * 10_000_000 / per as i128) as i64;
    for m in rx {
        match m {
            Msg::Picture { at, nv12 } => {
                left.fetch_sub(1, Relaxed);
                let (a, b) = (tick(at as i64, FPS as i64), tick(at as i64 + 1, FPS as i64));
                k.WriteSample(vi, &sample(&nv12, a, b - a)?)?;
            }
            Msg::Sound(s) => {
                let pcm = res.run(&s);
                let n = pcm.len() as i64 / 4;
                if n > 0 {
                    let (a, b) = (tick(sent, out_rate as i64), tick(sent + n, out_rate as i64));
                    k.WriteSample(ai, &sample(&pcm, a, b - a)?)?;
                    sent += n;
                }
            }
            Msg::Done => break,
        }
    }
    k.Finalize()
}

/// Windowed-sinc rate conversion to what AAC accepts, then 16-bit.
pub struct Resampler { step: f64, at: f64, l: Vec<f32>, r: Vec<f32>, table: Vec<[f32; TAPS]> }
const TAPS: usize = 48;
const PHASES: usize = 512;

impl Resampler {
    pub fn new(from: u32, to: u32) -> Resampler {
        let step = from as f64 / to as f64;
        let cut = (1.0 / step).min(1.0) * 0.96;
        let table = (0..=PHASES).map(|p| {
            let f = p as f64 / PHASES as f64;
            let mut t = [0.0f32; TAPS];
            let mut sum = 0.0;
            for (i, t) in t.iter_mut().enumerate() {
                let x = i as f64 - (TAPS / 2 - 1) as f64 - f;
                let s = if x.abs() < 1e-9 { cut } else { (std::f64::consts::PI * x * cut).sin() / (std::f64::consts::PI * x) };
                let w = 0.5 + 0.5 * (std::f64::consts::PI * x / (TAPS / 2) as f64).clamp(-std::f64::consts::PI, std::f64::consts::PI).cos();
                *t = (s * w) as f32;
                sum += s * w;
            }
            t.iter_mut().for_each(|t| *t /= sum as f32);
            t
        }).collect();
        Resampler { step, at: 0.0, l: vec![], r: vec![], table }
    }
    /// Interleaved floats in, interleaved 16-bit out.
    pub fn run(&mut self, s: &[f32]) -> Vec<u8> {
        let mut out = Vec::with_capacity(s.len() * 2 + 64);
        let mut put = |l: f32, r: f32| for v in [l, r] { out.extend_from_slice(&((v.clamp(-1.0, 1.0) * 32767.0).round() as i16).to_le_bytes()) };
        if self.step == 1.0 { s.chunks_exact(2).for_each(|c| put(c[0], c[1])); return out }
        for c in s.chunks_exact(2) { self.l.push(c[0]); self.r.push(c[1]) }
        while self.at as usize + TAPS <= self.l.len() {
            let i = self.at as usize;
            let t = &self.table[((self.at - i as f64) * PHASES as f64).round() as usize];
            let (mut l, mut r) = (0.0, 0.0);
            for k in 0..TAPS { l += t[k] * self.l[i + k]; r += t[k] * self.r[i + k] }
            put(l, r);
            self.at += self.step;
        }
        let used = (self.at as usize).min(self.l.len());
        self.l.drain(..used);
        self.r.drain(..used);
        self.at -= used as f64;
        out
    }
}
