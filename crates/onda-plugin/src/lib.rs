//! ONDA for FL Studio and other VST3 hosts on Windows.
//!
//! Two plugins live in this module. "ONDA" goes on the master and passes sound through
//! untouched while it listens. "ONDA Keys" takes notes from the piano roll and turns them
//! into steps, outfits and effects for every ONDA in the project.
#![allow(non_snake_case)]

pub mod bus;
#[cfg(windows)]
mod capture;
#[cfg(windows)]
mod film;
#[cfg(windows)]
pub mod record;
#[cfg(windows)]
mod vst;
#[cfg(windows)]
mod win;

/// What goes wrong ends up in %APPDATA%\ONDA\log.txt, so people can send it.
#[cfg(windows)]
pub(crate) fn log(m: &str) {
    use std::io::Write;
    static FILE: std::sync::OnceLock<std::sync::Mutex<Option<std::fs::File>>> = std::sync::OnceLock::new();
    let f = FILE.get_or_init(|| std::sync::Mutex::new(win::data_dir().and_then(|d| {
        let p = d.join("log.txt");
        let fresh = std::fs::metadata(&p).is_ok_and(|m| m.len() > 256 * 1024);
        std::fs::OpenOptions::new().create(true).write(true).append(!fresh).truncate(fresh).open(p).ok()
    })));
    static LAST: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
    { let mut l = bus::lock(&LAST); if *l == m { return } m.clone_into(&mut l); }
    if let Some(f) = bus::lock(f).as_mut() {
        let _ = writeln!(f, "{:9.3}  {m}", bus::now() as f64 / 1e9);
    }
}

/// The producer's name is the same in every project, so it is kept per person.
#[cfg(windows)]
pub(crate) fn remember(s: &onda_core::console::Settings) {
    if let Some(d) = win::data_dir() { let _ = std::fs::write(d.join("name.txt"), &s.by); }
}
#[cfg(windows)]
pub(crate) fn remembered() -> String {
    win::data_dir().and_then(|d| std::fs::read_to_string(d.join("name.txt")).ok()).unwrap_or_default().chars().take(60).collect()
}
