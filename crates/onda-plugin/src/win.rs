//! Windows: the editor window, the sheet of glass over the DAW, and the thread that draws both.
use crate::bus::*;
use crate::capture::Capture;
use crate::film::Film;
use onda_core::booth::Booth;
use onda_core::console::{id, Act, Input, Settings, Status, Tape};
use onda_core::ears::Ears;
use onda_core::gpu::{Engine, Picture};
use onda_core::lettering::Type;
use onda_core::show::{Show, HEIGHT};
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering::*};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::{w, Interface, BOOL, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::{DirectComposition::*, Dwm::*, Gdi::*};
use windows::Win32::System::{Com::*, LibraryLoader::*, Threading::*};
use windows::Win32::UI::{HiDpi::*, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*};

const WM_ACTS: u32 = WM_APP + 1;
pub const STEPS: i32 = 66;

fn hwnd(v: isize) -> HWND { HWND(v as *mut _) }
fn raw(h: HWND) -> isize { h.0 as isize }

/// The host's thread side of one plugin instance.
pub struct Shell {
    pub bus: Arc<Bus>,
    pub handler: RefCell<Option<vst3::ComPtr<vst3::Steinberg::Vst::IComponentHandler>>>,
    thread: RefCell<Option<(std::thread::JoinHandle<()>, Arc<AtomicBool>)>>,
    pump: Cell<HWND>,
    desk: Cell<HWND>,
    by_hand: Cell<bool>,
    /// Closed windows that wait, hidden, until nothing draws into them.
    graves: RefCell<Vec<HWND>>,
    place: Cell<RECT>,
    shown: Cell<bool>,
    drag: Cell<Option<(i32, i32, f64, f64)>>,
}
// Only ever touched from the host's window thread; the pieces shared with others live in `Bus`.
unsafe impl Send for Shell {}
unsafe impl Sync for Shell {}

fn module() -> HINSTANCE {
    let mut m = HMODULE::default();
    unsafe { let _ = GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, PCWSTR(module as *const () as *const u16), &mut m); }
    m.into()
}
/// Class names carry the module address: a host may unload the plugin and load it elsewhere.
fn class(kind: &str) -> Vec<u16> { format!("Onda{kind}{:x}\0", module().0 as usize).encode_utf16().collect() }

fn register(kind: &str, proc: WNDPROC) -> Vec<u16> {
    let name = class(kind);
    let c = WNDCLASSEXW { cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32, style: CS_DBLCLKS, lpfnWndProc: proc, hInstance: module(), lpszClassName: PCWSTR(name.as_ptr()), ..Default::default() };
    unsafe { RegisterClassExW(&c) }; // fails harmlessly when it is registered already
    name
}
pub fn unregister() {
    for k in ["Pump", "View", "Desk"] { unsafe { let _ = UnregisterClassW(PCWSTR(class(k).as_ptr()), Some(module())); } }
}

unsafe fn shell_of<'a>(h: HWND) -> Option<&'a Shell> { (GetWindowLongPtrW(h, GWLP_USERDATA) as *const Shell).as_ref() }

pub fn system_scale() -> f32 { unsafe { (GetDpiForSystem() as f32 / 96.0).clamp(1.0, 4.0) } }

impl Shell {
    pub fn new(bus: Arc<Bus>) -> Shell {
        Shell { bus, handler: RefCell::new(None), thread: RefCell::new(None), pump: Cell::new(HWND::default()), desk: Cell::new(HWND::default()), by_hand: Cell::new(false), graves: RefCell::new(vec![]), place: Cell::new(RECT::default()), shown: Cell::new(true), drag: Cell::new(None) }
    }

    /// Everything that must happen on the window thread goes through this hidden window.
    pub fn start(&self) {
        if !self.pump.get().is_invalid() { return }
        let n = register("Pump", Some(pump_proc));
        unsafe {
            if let Ok(h) = CreateWindowExW(Default::default(), PCWSTR(n.as_ptr()), w!(""), Default::default(), 0, 0, 0, 0, Some(HWND_MESSAGE), None, Some(module()), None) {
                SetWindowLongPtrW(h, GWLP_USERDATA, self as *const Shell as isize);
                SetTimer(Some(h), 1, 200, None);
                self.pump.set(h);
                self.bus.pump.store(raw(h), Release);
            }
        }
    }

    pub fn stop(&self) {
        unsafe {
            let p = self.pump.replace(HWND::default());
            self.bus.pump.store(0, Release);
            if !p.is_invalid() { let _ = KillTimer(Some(p), 1); let _ = KillTimer(Some(p), 2); let _ = DestroyWindow(p); }
        }
        self.leave();
        self.bus.editor.close();
        *self.handler.borrow_mut() = None;
        let Some((t, quit)) = self.thread.borrow_mut().take() else { return };
        quit.store(true, Release);
        t.thread().unpark();
        let from = Instant::now();
        // a film that is being saved is worth waiting for; a slow frame is not
        while !t.is_finished() && from.elapsed() < Duration::from_millis(if self.bus.filming.load(Acquire) { 9000 } else { 700 }) { std::thread::sleep(Duration::from_millis(4)) }
        if t.is_finished() {
            let _ = t.join();
            self.bury();
        } else {
            // it ends by itself, but the module has to stay in memory for it
            crate::log("still drawing, staying loaded");
            let mut m = HMODULE::default();
            unsafe { let _ = GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_PIN, PCWSTR(module as *const () as *const u16), &mut m); }
        }
    }

    pub fn draw(&self) {
        let mut t = self.thread.borrow_mut();
        if t.as_ref().is_none_or(|t| t.0.is_finished()) {
            let (bus, quit) = (self.bus.clone(), Arc::new(AtomicBool::new(false)));
            let q = quit.clone();
            *t = std::thread::Builder::new().name("onda".into()).spawn(move || render_thread(bus, q)).ok().map(|t| (t, quit));
        }
        if let Some((t, _)) = t.as_ref() { t.thread().unpark() }
    }

    /// Takes a window off the screen now and destroys it once the drawing thread has let go.
    fn retire(&self, h: HWND) {
        unsafe {
            let _ = ShowWindow(h, SW_HIDE);
            SetWindowLongPtrW(h, GWLP_USERDATA, 0);
            if GetWindowLongPtrW(h, GWL_STYLE) as u32 & WS_CHILD.0 != 0 { let _ = SetParent(h, Some(HWND_MESSAGE)); }
        }
        self.graves.borrow_mut().push(h);
        self.bury();
    }
    fn bury(&self) {
        self.graves.borrow_mut().retain(|&h| {
            if self.bus.editor.busy(raw(h)) || self.bus.desk.busy(raw(h)) { return true }
            unsafe { let _ = DestroyWindow(h); }
            false
        });
    }

    /// Keeps the glass on the DAW and makes it touchable while Alt is held over her. On this
    /// thread, so it stays exact when the graphics card is busy.
    fn follow(&self) {
        let (h, daw) = (self.desk.get(), hwnd(self.bus.daw.load(Acquire)));
        if h.is_invalid() || daw.is_invalid() { return }
        unsafe {
            let show = !IsIconic(daw).as_bool() && IsWindowVisible(daw).as_bool();
            if self.shown.replace(show) != show { let _ = ShowWindow(h, if show { SW_SHOWNOACTIVATE } else { SW_HIDE }); }
            let Some(f) = frame_of(daw).filter(|_| show) else { return };
            if self.place.replace(f) != f { let _ = SetWindowPos(h, None, f.left, f.top, f.right - f.left, f.bottom - f.top, SWP_NOACTIVATE | SWP_NOZORDER); }
            let hold = self.drag.get().is_some() || over_her(&lock(&self.bus.settings), &f, raw(daw));
            let (ex, t) = (GetWindowLongPtrW(h, GWL_EXSTYLE), WS_EX_TRANSPARENT.0 as isize);
            let want = if hold { ex & !t } else { ex | t };
            if want != ex { SetWindowLongPtrW(h, GWL_EXSTYLE, want); }
        }
    }

    fn tick(&self) {
        let b = &self.bus;
        let daw = find_daw();
        b.daw.store(daw.map_or(0, raw), Release);
        if let Some(d) = daw {
            let mut t = [0u16; 256];
            let n = unsafe { GetWindowTextW(d, &mut t) } as usize;
            let name = project_name(&String::from_utf16_lossy(&t[..n]));
            let mut p = lock(&b.project);
            if *p != name { *p = name }
        }
        let on = lock(&b.settings).on_daw;
        let alive = !self.desk.get().is_invalid() && unsafe { IsWindow(Some(self.desk.get())).as_bool() };
        match (on && b.can_stand.load(Acquire), alive, daw) {
            (true, false, Some(d)) => self.step_onto(d),
            // the other kind of transparency needs another kind of window
            (true, true, Some(_)) if self.by_hand.get() != b.by_hand.load(Acquire) => self.leave(),
            (false, true, _) | (true, true, None) => self.leave(),
            _ => {}
        }
        if on { self.draw() }
        self.bury();
        self.report();
    }

    fn step_onto(&self, daw: HWND) {
        let Some(r) = frame_of(daw) else { return };
        let n = register("Desk", Some(desk_proc));
        unsafe {
            let slow = self.bus.by_hand.load(Acquire);
            self.by_hand.set(slow);
            let ex = if slow { Default::default() } else { WS_EX_NOREDIRECTIONBITMAP } | WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW;
            let made = CreateWindowExW(ex, PCWSTR(n.as_ptr()), w!("ONDA"), WS_POPUP, r.left, r.top, r.right - r.left, r.bottom - r.top, Some(daw), None, Some(module()), None);
            let Ok(h) = made else { crate::log("desk window refused"); self.bus.can_stand.store(false, Release); return };
            SetWindowLongPtrW(h, GWLP_USERDATA, self as *const Shell as isize);
            if !slow { let _ = SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA); }
            let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
            self.desk.set(h);
            self.place.set(RECT::default());
            self.shown.set(true);
            self.bus.desk.open(raw(h));
            SetTimer(Some(self.pump.get()), 2, 15, None);
        }
        self.draw();
    }
    fn leave(&self) {
        let h = self.desk.replace(HWND::default());
        if h.is_invalid() { return }
        self.bus.desk.close();
        self.bus.carried.store(false, Release);
        self.drag.set(None);
        unsafe { let _ = KillTimer(Some(self.pump.get()), 2); }
        self.retire(h);
    }

    /// Tells the host about edits made in the window or by dragging her.
    pub fn report(&self) {
        use vst3::Steinberg::Vst::IComponentHandlerTrait;
        let acts = std::mem::take(&mut *lock(&self.bus.acts));
        let h = self.handler.borrow().clone();
        let Some(h) = h else { return };
        for (a, v) in acts {
            unsafe {
                match a {
                    Act::Grab(i) => { h.beginEdit(i as u32); }
                    Act::Set(i) => { h.performEdit(i as u32, v); }
                    Act::Release(i) => { h.endEdit(i as u32); }
                    _ => {}
                }
            }
        }
    }

    pub fn open_view(&self, parent: isize, w: i32, h: i32) -> Option<isize> {
        self.start();
        let n = register("View", Some(view_proc));
        unsafe {
            let made = CreateWindowExW(Default::default(), PCWSTR(n.as_ptr()), w!("ONDA"), WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS, 0, 0, w, h, Some(hwnd(parent)), None, Some(module()), None).ok()?;
            SetWindowLongPtrW(made, GWLP_USERDATA, self as *const Shell as isize);
            self.bus.size.store((w as u64) << 32 | h as u64, Release);
            self.bus.editor.open(raw(made));
            self.tick();
            self.draw();
            Some(raw(made))
        }
    }
    pub fn close_view(&self, view: isize) {
        self.bus.editor.close();
        self.retire(hwnd(view));
    }
    pub fn size_view(&self, view: isize, w: i32, h: i32) {
        self.bus.size.store((w.max(1) as u64) << 32 | h.max(1) as u64, Release);
        unsafe { let _ = SetWindowPos(hwnd(view), None, 0, 0, w, h, SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOMOVE); }
    }

    fn edit(&self, i: usize, v: f64) {
        let v = { let mut s = lock(&self.bus.settings); s.set(i, v); s.get(i) };
        lock(&self.bus.acts).push((Act::Set(i), v));
    }
}

unsafe extern "system" fn pump_proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if let Some(s) = shell_of(h) {
        match m {
            WM_TIMER => { if wp.0 == 2 { s.follow() } else { s.tick() } return LRESULT(0) }
            WM_ACTS => { s.report(); return LRESULT(0) }
            _ => {}
        }
    }
    DefWindowProcW(h, m, wp, lp)
}

fn at(lp: LPARAM) -> (i32, i32) { ((lp.0 & 0xffff) as i16 as i32, (lp.0 >> 16 & 0xffff) as i16 as i32) }

unsafe extern "system" fn view_proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let Some(s) = shell_of(h) else { return DefWindowProcW(h, m, wp, lp) };
    let b = &s.bus;
    let push = |i: Input| lock(&b.inputs).push(i);
    let (x, y) = { let p = at(lp); (p.0 as f32, p.1 as f32) };
    match m {
        WM_ERASEBKGND => return LRESULT(1),
        WM_PAINT => { let _ = ValidateRect(Some(h), None); return LRESULT(0) }
        WM_MOUSEMOVE => {
            let mut t = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
            let _ = TrackMouseEvent(&mut t);
            push(Input::Move(x, y));
            return LRESULT(0);
        }
        WM_MOUSELEAVE_ => push(Input::Leave),
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => { SetCapture(h); let _ = SetFocus(Some(h)); push(Input::Down(x, y)); return LRESULT(0) }
        WM_LBUTTONUP => { let _ = ReleaseCapture(); push(Input::Up); return LRESULT(0) }
        WM_MOUSEWHEEL => { push(Input::Wheel((wp.0 >> 16) as i16 as f32 / 120.0)); return LRESULT(0) }
        WM_SETCURSOR if lp.0 & 0xffff == HTCLIENT as isize => {
            let c = if b.typing.load(Relaxed) { IDC_IBEAM } else if b.pointing.load(Relaxed) { IDC_HAND } else { IDC_ARROW };
            if let Ok(c) = LoadCursorW(None, c) { SetCursor(Some(c)); }
            return LRESULT(1);
        }
        WM_GETDLGCODE if b.typing.load(Relaxed) => return LRESULT((DLGC_WANTALLKEYS | DLGC_WANTCHARS) as isize),
        WM_KEYDOWN | WM_KEYUP if b.typing.load(Relaxed) => return LRESULT(0),
        WM_CHAR if b.typing.load(Relaxed) => {
            match wp.0 {
                8 => push(Input::Back),
                13 => push(Input::Enter),
                27 => push(Input::Escape),
                c => if let Some(c) = char::from_u32(c as u32) { push(Input::Char(c)) },
            }
            if matches!(wp.0, 13 | 27) { if let Ok(p) = GetParent(h) { let _ = SetFocus(Some(p)); } }
            return LRESULT(0);
        }
        // keys she does not use go back to the DAW, so space still plays the song
        WM_KEYDOWN | WM_KEYUP | WM_SYSKEYDOWN | WM_SYSKEYUP => if let Ok(p) = GetParent(h) { let _ = PostMessageW(Some(p), m, wp, lp); return LRESULT(0) },
        _ => {}
    }
    DefWindowProcW(h, m, wp, lp)
}
const WM_MOUSELEAVE_: u32 = 0x02A3;

unsafe extern "system" fn desk_proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let Some(s) = shell_of(h) else { return DefWindowProcW(h, m, wp, lp) };
    let b = &s.bus;
    match m {
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_SETCURSOR => { if let Ok(c) = LoadCursorW(None, IDC_SIZEALL) { SetCursor(Some(c)); } return LRESULT(1) }
        WM_LBUTTONDOWN => {
            let (x, y) = at(lp);
            let k = lock(&b.settings).clone();
            s.drag.set(Some((x, y, k.get(id::X), k.get(id::Y))));
            SetCapture(h);
            b.carried.store(true, Release);
            lock(&b.acts).extend([(Act::Grab(id::X), 0.0), (Act::Grab(id::Y), 0.0)]);
            return LRESULT(0);
        }
        WM_MOUSEMOVE => if let Some((x0, y0, vx, vy)) = s.drag.get() {
            let ((x, y), mut r) = (at(lp), RECT::default());
            if GetClientRect(h, &mut r).is_ok() && r.right > 0 && r.bottom > 0 {
                s.edit(id::X, vx + (x - x0) as f64 / r.right as f64);
                s.edit(id::Y, vy + (y - y0) as f64 / r.bottom as f64);
                s.report();
            }
            return LRESULT(0);
        },
        WM_LBUTTONUP | WM_CAPTURECHANGED => if s.drag.take().is_some() {
            b.carried.store(false, Release);
            lock(&b.acts).extend([(Act::Release(id::X), 0.0), (Act::Release(id::Y), 0.0)]);
            s.report();
            if m == WM_LBUTTONUP { let _ = ReleaseCapture(); }
            return LRESULT(0);
        },
        WM_MOUSEWHEEL => {
            let v = lock(&b.settings).get(id::TALL) + (wp.0 >> 16) as i16 as f64 / 120.0 * 0.03;
            lock(&b.acts).push((Act::Grab(id::TALL), 0.0));
            s.edit(id::TALL, v);
            lock(&b.acts).push((Act::Release(id::TALL), 0.0));
            s.report();
            return LRESULT(0);
        }
        _ => {}
    }
    DefWindowProcW(h, m, wp, lp)
}

/// FL Studio's main window, or in another host the largest window of this process.
fn find_daw() -> Option<HWND> {
    struct Look { pid: u32, fl: Option<HWND>, big: Option<(i32, HWND)> }
    unsafe extern "system" fn each(h: HWND, lp: LPARAM) -> BOOL {
        let k = &mut *(lp.0 as *mut Look);
        if !IsWindowVisible(h).as_bool() { return true.into() }
        let mut n = [0u16; 64];
        let l = GetClassNameW(h, &mut n) as usize;
        let class = String::from_utf16_lossy(&n[..l]);
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        // FL can run plugins in a helper process, so its own class counts from anywhere
        if class == "TFruityLoopsMainForm" && (pid == k.pid || k.fl.is_none()) { k.fl = Some(h) }
        // (FL's own window may be owned by a hidden one, as in many Delphi programs)
        let owned = GetWindow(h, GW_OWNER).is_ok_and(|o| !o.is_invalid());
        if pid == k.pid && !owned && !class.starts_with("Onda") {
            let mut r = RECT::default();
            if GetWindowRect(h, &mut r).is_ok() {
                let a = (r.right - r.left) * (r.bottom - r.top);
                if a > k.big.map_or(90_000, |b| b.0) { k.big = Some((a, h)) }
            }
        }
        true.into()
    }
    let mut k = Look { pid: unsafe { GetCurrentProcessId() }, fl: None, big: None };
    unsafe { let _ = EnumWindows(Some(each), LPARAM(&mut k as *mut Look as isize)); }
    k.fl.or(k.big.map(|b| b.1))
}

/// The part of a window one can see, which is also what Windows captures.
pub fn frame_of(h: HWND) -> Option<RECT> {
    let mut r = RECT::default();
    unsafe {
        if DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut RECT as *mut _, std::mem::size_of::<RECT>() as u32).is_err() || r.right <= r.left {
            GetWindowRect(h, &mut r).ok()?;
        }
    }
    (r.right > r.left && r.bottom > r.top).then_some(r)
}

fn folder(id: &windows::core::GUID) -> Option<PathBuf> {
    unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        s.map(PathBuf::from)
    }
}
pub fn data_dir() -> Option<PathBuf> {
    let d = folder(&FOLDERID_RoamingAppData)?.join("ONDA");
    std::fs::create_dir_all(&d).ok()?;
    Some(d)
}
/// Videos\ONDA\<name>.mp4, never over an existing film.
pub fn film_path(name: &str) -> Result<PathBuf, String> {
    let d = folder(&FOLDERID_Videos).ok_or("no Videos folder")?.join("ONDA");
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    let clean: String = name.chars().map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { ' ' } else { c }).collect();
    let clean = clean.trim().trim_end_matches('.').trim();
    let clean = if clean.is_empty() { "Onda" } else { clean };
    (1..1000).map(|i| d.join(if i == 1 { format!("{clean}.mp4") } else { format!("{clean} {i}.mp4") })).find(|p| !p.exists()).ok_or("too many films".into())
}

/// Characters Archivo lacks come from the fonts Windows ships.
fn system_font(c: char) -> Option<(Vec<u8>, u32)> {
    let files: &[&str] = match c as u32 {
        0x3040..=0x30ff | 0x31f0..=0x31ff | 0xff00..=0xffef => &["YuGothB.ttc", "msgothic.ttc", "msyhbd.ttc"],
        0x1100..=0x11ff | 0x3130..=0x318f | 0xac00..=0xd7af => &["malgunbd.ttf", "malgun.ttf"],
        0x2e80..=0x9fff | 0xf900..=0xfaff => &["msyhbd.ttc", "YuGothB.ttc", "simsun.ttc", "msgothic.ttc"],
        0x0900..=0x0dff => &["NirmalaB.ttf", "Nirmala.ttc"],
        0x0e00..=0x0e7f => &["LeelaUIb.ttf"],
        _ => &["segoeuib.ttf", "arialbd.ttf"],
    };
    let dir = PathBuf::from(std::env::var_os("WINDIR")?).join("Fonts");
    files.iter().find_map(|f| std::fs::read(dir.join(f)).ok()).map(|d| (d, 0))
}

// ---- drawing ----------------------------------------------------------------------------------

struct Out { window: isize, glass: bool, w: u32, h: u32, skin: Skin }
type Glass = (IDCompositionDevice, IDCompositionTarget, IDCompositionVisual);
enum Skin {
    Card { surface: wgpu::Surface<'static>, cfg: wgpu::SurfaceConfiguration, glass: Option<Glass> },
    /// Drawn off screen, read back and handed to Windows as a bitmap.
    Hand { target: Option<(Picture, wgpu::Buffer)>, dc: HDC, bmp: HBITMAP, bits: *mut u8 },
}
enum Shown { Card(wgpu::SurfaceTexture, wgpu::TextureView), Hand(wgpu::TextureView) }
impl Shown { fn view(&self) -> &wgpu::TextureView { match self { Shown::Card(_, v) | Shown::Hand(v) => v } } }

struct Gpu { bad: Arc<AtomicBool>, soft: bool, inst: wgpu::Instance, adapter: wgpu::Adapter, dx: bool, booth: Booth }

fn open_gpu(rate: f32) -> Result<Gpu, String> {
    let force = std::env::var("ONDA_BACKEND").unwrap_or_default();
    let mut why = String::new();
    for (b, dx) in [(wgpu::Backends::DX12, true), (wgpu::Backends::VULKAN, false)] {
        if (force == "vulkan" && dx) || (force == "dx12" && !dx) { continue }
        let mut d = wgpu::InstanceDescriptor::new_without_display_handle();
        d.backends = b;
        d.flags = wgpu::InstanceFlags::empty();
        let inst = wgpu::Instance::new(d);
        let ad = pollster::block_on(inst.request_adapter(&wgpu::RequestAdapterOptions { power_preference: wgpu::PowerPreference::HighPerformance, ..Default::default() }))
            .or_else(|_| pollster::block_on(inst.request_adapter(&wgpu::RequestAdapterOptions { force_fallback_adapter: true, ..Default::default() })));
        let adapter = match ad { Ok(a) => a, Err(e) => { why += &format!("{b:?}: {e}. "); continue } };
        let limits = wgpu::Limits::downlevel_webgl2_defaults().using_resolution(adapter.limits());
        match pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor { label: Some("onda"), required_limits: limits, ..Default::default() })) {
            Ok((device, queue)) => {
                let i = adapter.get_info();
                crate::log(&format!("drawing with {} ({:?})", i.name, i.backend));
                let bad = Arc::new(AtomicBool::new(false));
                let b = bad.clone();
                device.on_uncaptured_error(Arc::new(move |e: wgpu::Error| { b.store(true, Release); crate::log(&format!("gpu: {e}")) }));
                let t = Instant::now();
                let show = Show::new(rate);
                let eng = Engine::new(device, queue, show.dance.rig());
                let booth = Booth::new(eng, show, Type::with_finder(system_font));
                crate::log(&format!("ready in {:.1} s", t.elapsed().as_secs_f32()));
                let soft = i.device_type == wgpu::DeviceType::Cpu;
                return Ok(Gpu { bad, soft, inst, adapter, dx, booth });
            }
            Err(e) => why += &format!("{b:?}: {e}. "),
        }
    }
    Err(why)
}

impl Out {
    fn by_hand(window: isize, glass: bool) -> Out {
        Out { window, glass, w: 0, h: 0, skin: Skin::Hand { target: None, dc: unsafe { CreateCompatibleDC(None) }, bmp: HBITMAP::default(), bits: std::ptr::null_mut() } }
    }
    fn new(g: &Gpu, window: isize, glass: bool) -> Result<Out, String> {
        let mut keep = None;
        let target = if glass {
            if !g.dx { return Err("transparent windows need Direct3D 12".into()) }
            unsafe {
                let go = || -> windows::core::Result<_> {
                    let d: IDCompositionDevice = DCompositionCreateDevice2(None)?;
                    let t = d.CreateTargetForHwnd(hwnd(window), true)?;
                    let v = d.CreateVisual()?;
                    t.SetRoot(&v)?;
                    Ok((d, t, v))
                };
                let k = go().map_err(|e| e.to_string())?;
                let v = k.2.as_raw();
                keep = Some(k);
                wgpu::SurfaceTargetUnsafe::CompositionVisual(v)
            }
        } else {
            let mut h = wgpu::rwh::Win32WindowHandle::new(std::num::NonZeroIsize::new(window).ok_or("no window")?);
            h.hinstance = std::num::NonZeroIsize::new(module().0 as isize);
            wgpu::SurfaceTargetUnsafe::RawHandle { raw_display_handle: Some(wgpu::rwh::WindowsDisplayHandle::new().into()), raw_window_handle: h.into() }
        };
        let surface = unsafe { g.inst.create_surface_unsafe(target) }.map_err(|e| e.to_string())?;
        let caps = surface.get_capabilities(&g.adapter);
        // the picture is already encoded, so a plain format, not an sRGB one
        let format = [wgpu::TextureFormat::Bgra8Unorm, wgpu::TextureFormat::Rgba8Unorm].into_iter().find(|f| caps.formats.contains(f)).ok_or("no 8-bit surface")?;
        let mut cfg = surface.get_default_config(&g.adapter, 16, 16).ok_or("surface not supported")?;
        cfg.format = format;
        cfg.view_formats = vec![];
        cfg.present_mode = wgpu::PresentMode::AutoNoVsync; // paced by hand, because there can be two windows
        cfg.desired_maximum_frame_latency = 1;
        cfg.alpha_mode = if glass { wgpu::CompositeAlphaMode::PreMultiplied } else { wgpu::CompositeAlphaMode::Opaque };
        cfg.width = 0;
        if !caps.alpha_modes.contains(&cfg.alpha_mode) { if glass { return Err("no transparency".into()) } cfg.alpha_mode = wgpu::CompositeAlphaMode::Auto }
        Ok(Out { window, glass, w: 0, h: 0, skin: Skin::Card { surface, cfg, glass: keep } })
    }
    fn format(&self) -> wgpu::TextureFormat { match &self.skin { Skin::Card { cfg, .. } => cfg.format, Skin::Hand { .. } => wgpu::TextureFormat::Rgba8Unorm } }

    /// Something to draw `w` x `h` pixels into, or nothing while the window is hidden.
    fn frame(&mut self, g: &Gpu, w: u32, h: u32) -> Option<Shown> {
        use wgpu::CurrentSurfaceTexture::*;
        let dev = &g.booth.eng.device;
        let max = dev.limits().max_texture_dimension_2d;
        let (w, h) = (w.clamp(1, max), h.clamp(1, max));
        let fresh = (self.w, self.h) != (w, h);
        (self.w, self.h) = (w, h);
        match &mut self.skin {
            Skin::Card { surface, cfg, glass } => {
                if fresh || cfg.width == 0 {
                    (cfg.width, cfg.height) = (w, h);
                    g.bad.store(false, Release);
                    surface.configure(dev, cfg);
                    // asking an unconfigured surface for a picture would end the thread
                    if g.bad.swap(false, AcqRel) { cfg.width = 0; return None }
                    if let Some((d, ..)) = glass { unsafe { let _ = d.Commit(); } }
                }
                match surface.get_current_texture() {
                    Success(t) | Suboptimal(t) => { let v = t.texture.create_view(&Default::default()); Some(Shown::Card(t, v)) }
                    Outdated | Lost => { cfg.width = 0; None }
                    _ => None,
                }
            }
            Skin::Hand { target, dc, bmp, bits } => {
                if fresh || target.is_none() {
                    let size = w.next_multiple_of(64) as u64 * 4 * h as u64;
                    let buf = dev.create_buffer(&wgpu::BufferDescriptor { label: Some("by hand"), size, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false });
                    *target = Some((g.booth.eng.picture(w, h), buf));
                    unsafe {
                        let b = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: 40, biWidth: w as i32, biHeight: -(h as i32), biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
                        let mut p = std::ptr::null_mut();
                        let n = CreateDIBSection(Some(*dc), &b, DIB_RGB_COLORS, &mut p, None, 0).ok()?;
                        SelectObject(*dc, n.into());
                        if !bmp.is_invalid() { let _ = DeleteObject((*bmp).into()); }
                        (*bmp, *bits) = (n, p as *mut u8);
                    }
                }
                Some(Shown::Hand(target.as_ref()?.0.view.clone()))
            }
        }
    }

    fn show(&mut self, g: &Gpu, mut e: wgpu::CommandEncoder, s: Shown, at: Option<&RECT>) {
        let eng = &g.booth.eng;
        match (&mut self.skin, s) {
            (_, Shown::Card(t, _)) => { eng.queue.submit([e.finish()]); eng.queue.present(t); }
            (Skin::Hand { target: Some((pic, buf)), dc, bits, .. }, _) => unsafe {
                let (w, h) = (self.w as usize, self.h as usize);
                let pitch = self.w.next_multiple_of(64) as usize * 4;
                e.copy_texture_to_buffer(pic.tex.as_image_copy(), wgpu::TexelCopyBufferInfo { buffer: buf, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(pitch as u32), rows_per_image: None } },
                    wgpu::Extent3d { width: self.w, height: self.h, depth_or_array_layers: 1 });
                eng.queue.submit([e.finish()]);
                buf.slice(..).map_async(wgpu::MapMode::Read, |_| {});
                let _ = eng.device.poll(wgpu::PollType::wait_indefinitely());
                if let Ok(m) = buf.slice(..).get_mapped_range() {
                    let out = std::slice::from_raw_parts_mut(*bits, w * h * 4);
                    for (o, i) in out.chunks_exact_mut(w * 4).zip(m.chunks_exact(pitch)) {
                        for (o, i) in o.chunks_exact_mut(4).zip(i.chunks_exact(4)) { o.copy_from_slice(&[i[2], i[1], i[0], i[3]]) }
                    }
                }
                buf.unmap();
                let win = hwnd(self.window);
                if self.glass {
                    let (p, z, from) = (at.map(|r| POINT { x: r.left, y: r.top }), SIZE { cx: w as i32, cy: h as i32 }, POINT::default());
                    let b = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
                    let _ = UpdateLayeredWindow(win, None, p.as_ref().map(|p| p as *const _), Some(&z), Some(*dc), Some(&from), COLORREF(0), Some(&b), ULW_ALPHA);
                } else {
                    let to = GetDC(Some(win));
                    let _ = BitBlt(to, 0, 0, w as i32, h as i32, Some(*dc), 0, 0, SRCCOPY);
                    ReleaseDC(Some(win), to);
                }
            },
            _ => {}
        }
    }
}

impl Drop for Skin {
    fn drop(&mut self) {
        if let Skin::Hand { dc, bmp, .. } = self { unsafe { let _ = DeleteDC(*dc); if !bmp.is_invalid() { let _ = DeleteObject((*bmp).into()); } } }
    }
}

fn render_thread(bus: Arc<Bus>, quit: Arc<AtomicBool>) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL); // sound comes first
    }
    for go in 0..4 {
        let b = bus.clone();
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| render(&b, &quit))) {
            Ok(()) => break,
            Err(e) => {
                let m = e.downcast_ref::<String>().cloned().or(e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default();
                crate::log(&format!("drawing stopped ({m}), attempt {go}"));
                bus.editor.attached(None);
                bus.desk.attached(None);
                if go == 3 { bus.can_stand.store(false, Release) }
                std::thread::sleep(Duration::from_millis(500));
            }
        }
    }
    unsafe { CoUninitialize() }
}

/// Seconds between frames: the display's own rhythm, divided until it is near 60.
fn rhythm() -> (u32, f32) {
    let mut t = DWM_TIMING_INFO { cbSize: std::mem::size_of::<DWM_TIMING_INFO>() as u32, ..Default::default() };
    let hz = unsafe {
        match DwmGetCompositionTimingInfo(HWND::default(), &mut t) {
            Ok(()) if t.rateRefresh.uiDenominator > 0 => t.rateRefresh.uiNumerator as f32 / t.rateRefresh.uiDenominator as f32,
            _ => 60.0,
        }
    };
    let hz = if (24.0..1000.0).contains(&hz) { hz } else { 60.0 };
    let n = (hz / 60.0).round().max(1.0);
    (n as u32, n / hz)
}

fn render(bus: &Arc<Bus>, quit: &AtomicBool) {
    let mut gpu: Option<Gpu> = None;
    let (mut ed, mut dk): (Option<Out>, Option<Out>) = (None, None);
    let mut cap: Option<Capture> = None;
    let mut cap_try = Instant::now() - Duration::from_secs(9);
    let mut film = Film::default();
    let mut follow = Follow::default();
    let mut heard = bus.ring.head();
    let mut rate = 0u32;
    let mut last = Instant::now();
    let mut idle = Instant::now();
    let mut pace = Pace::default();
    let mut sent: Option<wgpu::SubmissionIndex> = None;
    let mut was = (0.0f32, 0.0f32);
    let mut speed = glam_vec2(0.0, 0.0);
    let mut stood = false;
    let mut out_since = Instant::now(); // when she stepped out; real time, however slow the frames are
    let (mut dust, mut splash) = (CUES.dust.load(Acquire), CUES.splash.load(Acquire));
    let (mut l, mut r) = (vec![], vec![]);
    let (mut beats, mut period) = rhythm();
    let mut count = 0u64;

    while !quit.load(Acquire) {
        // windows that are going away must not be drawn into again
        let (we, wd) = (bus.editor.wanted(), bus.desk.wanted());
        if ed.as_ref().is_some_and(|o| Some(o.window) != we) {
            ed = None;
            if let Some(g) = &mut gpu { g.booth.close_editor(); g.booth.console.input(Input::Leave, &mut lock(&bus.settings), None); }
            bus.editor.attached(None);
        }
        if dk.as_ref().is_some_and(|o| Some(o.window) != wd) {
            dk = None;
            if let Some(g) = &mut gpu { g.booth.close_desk() }
            bus.desk.attached(None);
        }
        if we.is_none() && wd.is_none() && !film.busy() {
            heard = bus.ring.head();
            if gpu.is_some() && idle.elapsed() > Duration::from_secs(20) { cap = None; gpu = None; crate::log("resting") }
            std::thread::park_timeout(Duration::from_millis(if gpu.is_some() { 30 } else { 200 }));
            last = Instant::now();
            continue;
        }
        idle = Instant::now();

        let sr = bus.rate.load(Acquire).clamp(8000, 768_000);
        if gpu.is_none() {
            // claim the windows while the shaders compile, so closing them waits for us
            match open_gpu(sr as f32) {
                Ok(g) => gpu = Some(g),
                Err(e) => { crate::log(&format!("no usable graphics: {e}")); bus.can_stand.store(false, Release); for _ in 0..50 { if quit.load(Acquire) { return } std::thread::sleep(Duration::from_millis(100)) } continue }
            }
            rate = sr;
            heard = bus.ring.head();
            last = Instant::now();
            continue;
        }
        let g = gpu.as_mut().unwrap();
        for (want, have, slot, glass) in [(we, &mut ed, &bus.editor, false), (wd, &mut dk, &bus.desk, true)] {
            if let (Some(w), None) = (want, &have) {
                if !slot.claim(w) { continue }
                let made = if glass && bus.by_hand.load(Acquire) { Ok(Out::by_hand(w, true)) } else { Out::new(g, w, glass) };
                match made {
                    Ok(o) => *have = Some(o),
                    Err(e) => {
                        crate::log(&format!("{} window by hand: {e}", if glass { "desk" } else { "editor" }));
                        if !glass { *have = Some(Out::by_hand(w, false)) }
                        else if bus.by_hand.swap(true, AcqRel) { *have = Some(Out::by_hand(w, true)) }
                        else { slot.attached(None) } // the shell answers with a window of the right kind
                    }
                }
            }
        }

        // -- time, sound, orders
        let dt = last.elapsed().as_secs_f32().clamp(0.001, 0.1);
        last = Instant::now();
        if sr != rate { rate = sr; g.booth.show.ears = Ears::new(sr as f32); }
        l.clear();
        r.clear();
        bus.ring.read(&mut heard, &mut l, &mut r);
        g.booth.show.ears.feed(&l, &r);
        let beat = follow.step(bus.transport.read(), dt as f64);

        let inputs = std::mem::take(&mut *lock(&bus.inputs));
        let mut news = vec![];
        let s = {
            let mut s = lock(&bus.settings);
            bus.take_automation(&mut s);
            let worn = CUES.outfit.swap(-1, AcqRel);
            if worn >= 0 { s.look.fit = worn as usize }
            for i in inputs {
                let span = g.booth.preview_span(&s);
                for a in g.booth.console.input(i, &mut s, Some(span)) {
                    match a {
                        Act::Record => film.press(),
                        Act::OpenFilm => if let Some(p) = &film.done { let _ = std::process::Command::new("explorer").arg(format!("/select,{}", p.display())).spawn(); },
                        Act::Edited => crate::remember(&s),
                        Act::Grab(i) | Act::Set(i) | Act::Release(i) => { let v = s.get(i); news.push((a, v)) }
                    }
                }
            }
            s.clone()
        };
        if !news.is_empty() {
            lock(&bus.acts).extend(news);
            let p = bus.pump.load(Acquire);
            if p != 0 { unsafe { let _ = PostMessageW(Some(hwnd(p)), WM_ACTS, WPARAM(0), LPARAM(0)); } }
        }
        let c = &g.booth.console;
        bus.pointing.store(c.pointing(), Relaxed);
        bus.typing.store(c.typing_title().is_some(), Relaxed);
        g.booth.apply(&s);
        let step = CUES.step.load(Acquire);
        g.booth.show.direction.cue = (step >= 0).then_some(step as usize);
        let (d, p) = (CUES.dust.load(Acquire), CUES.splash.load(Acquire));
        if d != dust { dust = d; g.booth.show.dust() }
        if p != splash { splash = p; g.booth.show.splash() }

        // -- the DAW's window
        let daw = bus.daw.load(Acquire);
        let need = dk.is_some() || s.stage != 1;
        if !need || daw == 0 { if cap.is_some() && !need { cap = None } }
        else if cap.as_ref().is_none_or(|c| c.window != daw) && cap_try.elapsed() > Duration::from_secs(2) {
            cap_try = Instant::now();
            cap = Capture::new(daw, &g.booth);
        }
        if let Some(c) = &mut cap { if c.update(&mut g.booth) { g.booth.daw_changed() } }

        // -- carrying her: she swings with the speed of the hand
        let span = daw_span(daw, &g.booth, &s);
        let ppm = (s.tall * span.1 / HEIGHT).max(1.0);
        let v = glam_vec2((s.x - was.0) * span.0 / ppm / dt, (was.1 - s.y) * span.1 / ppm / dt);
        was = (s.x, s.y);
        speed = speed + (v - speed) * (dt * 14.0).min(1.0);
        let held = bus.carried.load(Acquire) || g.booth.console.carrying();
        g.booth.show.direction.carried = held.then_some(speed.clamp_length_max(9.0));
        g.booth.show.tick(dt, beat);

        // -- on FL Studio
        if let Some(o) = &mut dk {
            let h = hwnd(o.window);
            let show = unsafe { daw != 0 && !IsIconic(hwnd(daw)).as_bool() && IsWindowVisible(hwnd(daw)).as_bool() };
            if let (true, Some(f)) = (show, frame_of(hwnd(daw))) {
                let (w, hh) = ((f.right - f.left) as u32, (f.bottom - f.top) as u32);
                // she makes room while somebody works in the plugin's window, but not right after stepping out
                let desk = own_window(ed.as_ref().map(|e| e.window), h, &f);
                let v = &mut g.booth.veil;
                if let Some((r, _)) = desk { v.0 = r }
                let to = (out_since.elapsed().as_secs_f32() > 5.0 && !bus.carried.load(Acquire) && desk.is_some_and(|d| d.1)) as u32 as f32;
                v.1 += (to - v.1) * (dt * 9.0).min(1.0);
                if let Some(t) = o.frame(g, w, hh) {
                    let mut e = g.booth.eng.device.create_command_encoder(&Default::default());
                    g.booth.draw_desk(&mut e, &s, t.view(), o.format(), o.w, o.h);
                    o.show(g, e, t, Some(&f));
                }
            }
        }

        let project = lock(&bus.project).clone();
        film.step(&mut g.booth, bus, &s, &project, beat, dt);

        // -- the plugin window
        if dk.is_some() && !stood { out_since = Instant::now() }
        stood = dk.is_some();
        if let Some(o) = &mut ed {
            let z = bus.size.load(Acquire);
            let (w, h) = ((z >> 32) as u32, z as u32);
            g.booth.console.scale = f32::from_bits(bus.scale.load(Relaxed));
            if let (true, Some(t)) = (w > 8 && h > 8, o.frame(g, w, h)) {
                let clips = &g.booth.show.dance.moves().clips;
                let i = g.booth.show.dance.current_clip();
                let step = beat.playing.then(|| (clips[i].genre as usize, clips[..=i].iter().filter(|c| c.genre == clips[i].genre).count()));
                let film_note = !film.note.is_empty();
                let note = if film_note { film.note.clone() } else if stood && out_since.elapsed().as_secs_f32() < 9.0 { "Hold Alt to drag her".into() } else { String::new() };
                let st = Status {
                    tape: film.tape(), project: &project, step, daw_seen: g.booth.eng.has_daw(), note: &note, note_opens: film.done.is_some() && film_note,
                    time: g.booth.show.time, can_stand: bus.can_stand.load(Relaxed), can_record: true,
                };
                let mut e = g.booth.eng.device.create_command_encoder(&Default::default());
                g.booth.draw_editor(&mut e, &s, &st, t.view(), o.format(), o.w, o.h, dt);
                o.show(g, e, t, None);
            }
        }
        // never more than one frame ahead of the graphics card, so nothing here lags behind the music
        if let Some(i) = sent.take() { let _ = g.booth.eng.device.poll(wgpu::PollType::Wait { submission_index: Some(i), timeout: Some(Duration::from_secs(3)) }); }
        sent = g.booth.eng.queue.submit([]);
        bus.filming.store(film.busy() && !matches!(film.tape(), Tape::Armed), Release);

        // -- pace: wait for the compositor, and never run faster than it needs
        let work = last.elapsed().as_secs_f32();
        for _ in 0..beats { if unsafe { DwmFlush() }.is_err() { break } }
        let spent = last.elapsed().as_secs_f32();
        if spent < period * 0.6 { std::thread::sleep(Duration::from_secs_f32(period - spent)) }
        count += 1;
        if count % 300 == 0 { (beats, period) = rhythm() }
        if let Some(q) = pace.step(work, spent, period, g.soft) {
            g.booth.quality = q;
            crate::log(&format!("frames take {:.0} ms, drawing at {:.0}%", spent * 1000.0, q * 100.0));
        }
        if count == 120 || count % 3600 == 0 { crate::log(&format!("frame {count}: {:.1} ms of work, {:.1} ms in all", work * 1000.0, spent * 1000.0)) }
    }
    film.close();
    drop((ed, dk));
    bus.editor.attached(None);
    bus.desk.attached(None);
}

use onda_core::Vec2;
fn glam_vec2(x: f32, y: f32) -> Vec2 { Vec2::new(x, y) }

fn daw_span(daw: isize, b: &Booth, _s: &Settings) -> (f32, f32) {
    if let Some((w, h)) = b.eng.daw_size() { return (w as f32, h as f32) }
    frame_of(hwnd(daw)).filter(|_| daw != 0).map_or((1920.0, 1080.0), |r| ((r.right - r.left) as f32, (r.bottom - r.top) as f32))
}

/// The editor's rectangle on the overlay, and whether the pointer is in it.
fn own_window(view: Option<isize>, glass: HWND, f: &RECT) -> Option<([f32; 4], bool)> {
    let v = hwnd(view?);
    let (mut r, mut p) = (RECT::default(), POINT::default());
    unsafe {
        if !IsWindowVisible(v).as_bool() { return None }
        GetWindowRect(v, &mut r).ok()?;
        GetCursorPos(&mut p).ok()?;
        // the overlay lets clicks through, but asked from this thread it can still be the answer
        let top = WindowFromPoint(p);
        let on = PtInRect(&r, p).as_bool() && (top == v || top == glass);
        Some(([r.left - f.left, r.top - f.top, r.right - f.left, r.bottom - f.top].map(|v| v as f32), on))
    }
}

/// Alt held with the pointer on her body, while the DAW is the window in use.
fn over_her(s: &Settings, f: &RECT, daw: isize) -> bool {
    unsafe {
        if GetAsyncKeyState(VK_MENU.0 as i32) >= 0 { return false }
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd(daw), Some(&mut pid));
        let mut front = 0;
        GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut front));
        if pid != front { return false }
        let mut p = POINT::default();
        if GetCursorPos(&mut p).is_err() { return false }
        let (w, h) = ((f.right - f.left) as f32, (f.bottom - f.top) as f32);
        let (x, y) = ((p.x - f.left) as f32 - s.x * w, (p.y - f.top) as f32 - s.y * h);
        let t = s.tall * h;
        x.abs() < t * 0.24 && y < t * 0.04 && y > -t * 1.02
    }
}
