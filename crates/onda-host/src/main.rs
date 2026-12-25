//! A small VST3 host that behaves like a DAW, for testing ONDA on a machine without one:
//! a main window with a playlist and mixer, a plugin window, audio in real time, and a script
//! of clicks with a screenshot after each.
//!
//! onda-host <onda.vst3> <beat.wav> <out dir>
#[cfg(not(windows))]
fn main() { eprintln!("Windows only") }

#[cfg(windows)]
fn main() { win::main() }

#[cfg(windows)]
mod win {
    use onda_core::{ears::Heard, standin::StandIn};
    use std::cell::RefCell;
    use std::ffi::c_void;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::*};
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};
    use vst3::{Class, ComPtr, ComWrapper, Steinberg::Vst::*, Steinberg::*};
    use windows::core::{s, w, HSTRING, PCSTR};
    use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
    use windows::Win32::Graphics::Gdi::*;
    use windows::Win32::System::{Com::*, LibraryLoader::*};
    use windows::Win32::UI::{HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*};

    static BEAT: AtomicU64 = AtomicU64::new(0);
    thread_local! { static DAW: RefCell<Option<StandIn>> = const { RefCell::new(None) }; }

    unsafe extern "system" fn main_proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        match m {
            WM_TIMER => { let _ = InvalidateRect(Some(h), None, false); return LRESULT(0) }
            WM_ERASEBKGND => return LRESULT(1),
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(h, &mut ps);
                DAW.with_borrow_mut(|d| {
                    let mut r = RECT::default();
                    let _ = GetClientRect(h, &mut r);
                    let (cw, ch) = (r.right.max(64) as usize, r.bottom.max(64) as usize);
                    if d.as_ref().is_none_or(|d| d.w != cw || d.h != ch) { *d = Some(StandIn::new(cw, ch)) }
                    let d = d.as_mut().unwrap();
                    d.update(f64::from_bits(BEAT.load(Relaxed)), &Heard { level: 0.6, bass: 0.7, mid: 0.4, air: 0.4, ..Default::default() }, &[0.1; 64]);
                    let mut px = d.px.clone();
                    px.chunks_exact_mut(4).for_each(|p| p.swap(0, 2));
                    let b = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: 40, biWidth: cw as i32, biHeight: -(ch as i32), biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
                    SetDIBitsToDevice(dc, 0, 0, cw as u32, ch as u32, 0, 0, 0, ch as u32, px.as_ptr() as *const _, &b, DIB_RGB_COLORS);
                });
                let _ = EndPaint(h, &ps);
                return LRESULT(0);
            }
            _ => {}
        }
        DefWindowProcW(h, m, wp, lp)
    }

    struct Handler { edits: Mutex<Vec<(u32, f64)>>, open: Mutex<i32> }
    impl Class for Handler { type Interfaces = (IComponentHandler,); }
    impl IComponentHandlerTrait for Handler {
        unsafe fn beginEdit(&self, _: u32) -> tresult { *self.open.lock().unwrap() += 1; kResultOk }
        unsafe fn performEdit(&self, i: u32, v: f64) -> tresult { self.edits.lock().unwrap().push((i, v)); kResultOk }
        unsafe fn endEdit(&self, _: u32) -> tresult { *self.open.lock().unwrap() -= 1; kResultOk }
        unsafe fn restartComponent(&self, _: i32) -> tresult { kResultOk }
    }

    struct Bytes { data: Mutex<(Vec<u8>, usize)> }
    impl Class for Bytes { type Interfaces = (IBStream,); }
    impl IBStreamTrait for Bytes {
        unsafe fn read(&self, to: *mut c_void, n: i32, got: *mut i32) -> tresult {
            let mut d = self.data.lock().unwrap();
            let k = (n as usize).min(d.0.len() - d.1);
            std::ptr::copy_nonoverlapping(d.0.as_ptr().add(d.1), to as *mut u8, k);
            d.1 += k;
            if !got.is_null() { *got = k as i32 }
            kResultOk
        }
        unsafe fn write(&self, from: *mut c_void, n: i32, got: *mut i32) -> tresult {
            self.data.lock().unwrap().0.extend_from_slice(std::slice::from_raw_parts(from as *const u8, n as usize));
            if !got.is_null() { *got = n }
            kResultOk
        }
        unsafe fn seek(&self, p: i64, _: i32, at: *mut i64) -> tresult { self.data.lock().unwrap().1 = p as usize; if !at.is_null() { *at = p } kResultOk }
        unsafe fn tell(&self, p: *mut i64) -> tresult { *p = self.data.lock().unwrap().1 as i64; kResultOk }
    }

    struct Module { lib: windows::Win32::Foundation::HMODULE, factory: Option<ComPtr<IPluginFactory>> }
    impl Module {
        unsafe fn open(p: &Path) -> Module {
            let lib = LoadLibraryW(&HSTRING::from(p)).unwrap_or_else(|e| panic!("cannot load {}: {e}", p.display()));
            let f = |n: PCSTR| GetProcAddress(lib, n);
            if let Some(i) = f(s!("InitDll")) { let i: extern "system" fn() -> bool = std::mem::transmute(i); assert!(i()) }
            let g: extern "system" fn() -> *mut IPluginFactory = std::mem::transmute(f(s!("GetPluginFactory")).expect("GetPluginFactory"));
            Module { lib, factory: ComPtr::from_raw(g()) }
        }
        unsafe fn make(&self, name: &str) -> ComPtr<IComponent> {
            let f = self.factory.as_ref().unwrap();
            for i in 0..f.countClasses() {
                let mut c: PClassInfo = std::mem::zeroed();
                assert_eq!(f.getClassInfo(i, &mut c), kResultOk);
                let n: String = c.name.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect();
                if n == name {
                    let mut o = std::ptr::null_mut();
                    assert_eq!(f.createInstance(c.cid.as_ptr() as *const _, IComponent_iid.as_ptr() as *const _, &mut o), kResultOk);
                    return ComPtr::from_raw(o as *mut IComponent).unwrap();
                }
            }
            panic!("no {name} in the module")
        }
        unsafe fn close(mut self) {
            self.factory = None;
            if let Some(i) = GetProcAddress(self.lib, s!("ExitDll")) { let i: extern "system" fn() -> bool = std::mem::transmute(i); i(); }
            windows::Win32::Foundation::FreeLibrary(self.lib).expect("unload");
        }
    }

    fn state(c: &ComPtr<IComponent>) -> String {
        let b = ComWrapper::new(Bytes { data: Mutex::new((vec![], 0)) });
        unsafe { assert_eq!(c.getState(b.to_com_ptr::<IBStream>().unwrap().as_ptr()), kResultOk) }
        let s = String::from_utf8(b.data.lock().unwrap().0.clone()).unwrap();
        s
    }
    fn restore(c: &ComPtr<IComponent>, s: &str) {
        let b = ComWrapper::new(Bytes { data: Mutex::new((s.as_bytes().to_vec(), 0)) });
        unsafe { assert_eq!(c.setState(b.to_com_ptr::<IBStream>().unwrap().as_ptr()), kResultOk) }
    }

    fn pump(d: Duration) {
        let t = Instant::now();
        let mut m = MSG::default();
        while t.elapsed() < d {
            unsafe { while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() { let _ = TranslateMessage(&m); DispatchMessageW(&m); } }
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// What is on the screen, as a person would see it.
    fn shoot(p: &Path) -> Vec<u8> {
        unsafe {
            let (w, h) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
            let screen = GetDC(None);
            let dc = CreateCompatibleDC(Some(screen));
            let b = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: 40, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
            let mut bits = std::ptr::null_mut();
            let bmp = CreateDIBSection(Some(dc), &b, DIB_RGB_COLORS, &mut bits, None, 0).unwrap();
            SelectObject(dc, bmp.into());
            let _ = BitBlt(dc, 0, 0, w, h, Some(screen), 0, 0, SRCCOPY | CAPTUREBLT);
            let _ = GdiFlush();
            let mut px = std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize).to_vec();
            px.chunks_exact_mut(4).for_each(|p| { p.swap(0, 2); p[3] = 255 });
            let _ = DeleteDC(dc);
            let _ = DeleteObject(bmp.into());
            ReleaseDC(None, screen);
            let mut e = png::Encoder::new(std::io::BufWriter::new(std::fs::File::create(p).unwrap()), w as u32, h as u32);
            e.set_color(png::ColorType::Rgba);
            e.set_depth(png::BitDepth::Eight);
            e.write_header().unwrap().write_image_data(&px).unwrap();
            println!("shot {} {w}x{h}", p.file_name().unwrap().to_string_lossy());
            px
        }
    }

    struct Audio { stop: Arc<AtomicBool>, play: Arc<AtomicBool>, changed: Arc<AtomicUsize>, worst: Arc<AtomicU64>, t: Option<std::thread::JoinHandle<()>> }
    fn audio(c: &ComPtr<IComponent>, wav: &Path, notes: bool) -> Audio {
        let b = std::fs::read(wav).expect("wav");
        let rate = u32::from_le_bytes(b[24..28].try_into().unwrap()) as f64;
        let (l, r): (Vec<f32>, Vec<f32>) = b[44..].chunks_exact(4).map(|c| (i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0, i16::from_le_bytes([c[2], c[3]]) as f32 / 32768.0)).unzip();
        let a = Audio { stop: Default::default(), play: Arc::new(AtomicBool::new(true)), changed: Default::default(), worst: Default::default(), t: None };
        let (stop, play, changed, worst) = (a.stop.clone(), a.play.clone(), a.changed.clone(), a.worst.clone());
        struct Move<T>(T);
        unsafe impl<T> Send for Move<T> {}
        let p = Move(c.cast::<IAudioProcessor>().unwrap());
        unsafe {
            let mut s = ProcessSetup { processMode: 0, symbolicSampleSize: 0, maxSamplesPerBlock: 512, sampleRate: rate };
            assert_eq!(p.0.setupProcessing(&mut s), kResultOk);
            assert_eq!(c.setActive(1), kResultOk);
            p.0.setProcessing(1);
        }
        let t = std::thread::spawn(move || {
            let p = p;
            let p = &p.0;
            let _ = notes;
            const N: usize = 512;
            let (t0, mut done, mut pos) = (Instant::now(), 0u64, 0usize);
            while !stop.load(Relaxed) {
                let (mut il, mut ir, mut ol, mut or) = ([0f32; N], [0f32; N], [9f32; N], [9f32; N]);
                let on = play.load(Relaxed);
                if on { for i in 0..N { let k = (pos + i) % l.len(); il[i] = l[k]; ir[i] = r[k] } }
                let (mut ip, mut op) = ([il.as_mut_ptr(), ir.as_mut_ptr()], [ol.as_mut_ptr(), or.as_mut_ptr()]);
                let ppq = pos as f64 / rate * 140.0 / 60.0;
                BEAT.store(ppq.to_bits(), Relaxed);
                unsafe {
                    let bus = |p: *mut *mut f32| AudioBusBuffers { numChannels: 2, silenceFlags: 0, __field0: AudioBusBuffers__type0 { channelBuffers32: p } };
                    let (mut ib, mut ob) = (bus(ip.as_mut_ptr()), bus(op.as_mut_ptr()));
                    let mut c: ProcessContext = std::mem::zeroed();
                    c.state = (ProcessContext_::StatesAndFlags_::kTempoValid | ProcessContext_::StatesAndFlags_::kProjectTimeMusicValid) as u32 | if on { ProcessContext_::StatesAndFlags_::kPlaying as u32 } else { 0 };
                    (c.sampleRate, c.tempo, c.projectTimeMusic) = (rate, 140.0, ppq);
                    let mut d: ProcessData = std::mem::zeroed();
                    (d.numSamples, d.numInputs, d.numOutputs, d.inputs, d.outputs, d.processContext) = (N as i32, 1, 1, &mut ib, &mut ob, &mut c);
                    let t = Instant::now();
                    assert_eq!(p.process(&mut d), kResultOk);
                    worst.fetch_max(t.elapsed().as_micros() as u64, Relaxed);
                }
                if ol != il || or != ir { changed.fetch_add(1, Relaxed); }
                if on { pos += N }
                done += N as u64;
                let due = Duration::from_secs_f64(done as f64 / rate);
                if let Some(d) = due.checked_sub(t0.elapsed()) { std::thread::sleep(d) }
            }
        });
        Audio { t: Some(t), ..a }
    }

    pub fn main() {
        let a: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
        let (plugin, wav, out) = (&a[0], &a[1], &a[2]);
        std::fs::create_dir_all(out).unwrap();
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let me: HINSTANCE = GetModuleHandleW(None).unwrap().into();
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(main_proc), hInstance: me, lpszClassName: w!("TFruityLoopsMainForm"), hCursor: LoadCursorW(None, IDC_ARROW).unwrap(), ..Default::default() });
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(DefWindowProcW_), hInstance: me, lpszClassName: w!("Wrapper"), ..Default::default() });
            let (sw, sh) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
            println!("screen {sw}x{sh}");
            // FL Studio is a Delphi program, where the main window can belong to a hidden one
            let app = CreateWindowExW(Default::default(), w!("Wrapper"), w!("FL Studio"), WS_POPUP, 0, 0, 0, 0, None, None, Some(me), None).unwrap();
            let daw = CreateWindowExW(Default::default(), w!("TFruityLoopsMainForm"), w!("Midnight v7.flp - FL Studio 2026"), WS_OVERLAPPEDWINDOW | WS_VISIBLE | WS_CLIPCHILDREN, 20, 10, (sw - 40).min(1880), sh - 60, Some(app), None, Some(me), None).unwrap();
            SetTimer(Some(daw), 1, 40, None);
            let _ = SetForegroundWindow(daw);
            pump(Duration::from_millis(400));

            let m = Module::open(plugin);
            let c = m.make("ONDA");
            assert_eq!(c.initialize(std::ptr::null_mut()), kResultOk);
            let e = c.cast::<IEditController>().expect("controller");
            let handler = ComWrapper::new(Handler { edits: Mutex::new(vec![]), open: Mutex::new(0) });
            e.setComponentHandler(handler.to_com_ptr::<IComponentHandler>().unwrap().as_ptr());
            println!("parameters: {}", e.getParameterCount());
            let snd = audio(&c, wav, false);

            let v = ComPtr::from_raw(e.createView(c"editor".as_ptr())).expect("view");
            let mut r: ViewRect = std::mem::zeroed();
            v.getSize(&mut r);
            println!("editor {}x{}", r.right, r.bottom);
            let k = r.right as f32 / 1240.0;
            let holder = CreateWindowExW(Default::default(), w!("Wrapper"), w!(""), WS_CHILD | WS_VISIBLE | WS_CLIPCHILDREN | WS_BORDER, 90, 70, r.right + 2, r.bottom + 2, Some(daw), None, Some(me), None).unwrap();
            assert_eq!(v.attached(holder.0, c"HWND".as_ptr()), kResultOk);
            let view = GetWindow(holder, GW_CHILD).unwrap();
            let to = |x: f32, y: f32| LPARAM(((y * k) as isize) << 16 | (x * k) as isize);
            let click = |x: f32, y: f32| {
                let _ = PostMessageW(Some(view), WM_MOUSEMOVE, WPARAM(0), to(x, y));
                pump(Duration::from_millis(120));
                let _ = PostMessageW(Some(view), WM_LBUTTONDOWN, WPARAM(1), to(x, y));
                let _ = PostMessageW(Some(view), WM_LBUTTONUP, WPARAM(0), to(x, y));
                pump(Duration::from_millis(250));
            };
            let slow = std::env::var("ONDA_SLOW").map_or(1.0, |v| v.parse().unwrap());
            let wait = |s: f32| pump(Duration::from_secs_f32(s * slow));

            wait(9.0);
            shoot(&out.join("1-editor.png"));
            click(130.0, 690.0); // Mercury
            click(209.0, 21.0); // Cinema... whatever is there; the shot shows it
            wait(1.5);
            shoot(&out.join("2-click.png"));
            println!("state after clicks:\n{}", state(&c));

            // stand on the DAW, close the editor, and look
            click(1132.0, 675.0);
            wait(2.0);
            assert!(state(&c).contains("on_daw=true"), "the button did not take");
            let t = Instant::now();
            v.removed();
            let gone = t.elapsed().as_millis();
            println!("closing the window took {gone} ms");
            assert!(gone < 200, "closing the window must not wait for a frame");
            let _ = DestroyWindow(holder);
            drop(v);
            let mut last = vec![];
            for i in 0..4 { wait(0.8); last = shoot(&out.join(format!("3-desk-{i}.png"))); }
            // Windows marks captured windows with a yellow frame; nobody wants that in a recording
            let mut edge = RECT::default();
            let _ = GetWindowRect(daw, &mut edge);
            let row = (edge.top + edge.bottom) / 2;
            let yellow = (edge.left - 4..edge.left + 24).filter(|x| { let o = ((row * sw + x.max(&0)) * 4) as usize; last[o] > 150 && last[o + 1] > 130 && last[o + 2] < 110 }).count();
            println!("yellow pixels at the edge: {yellow}");
            assert_eq!(yellow, 0, "a capture border is showing");

            // hold Alt and carry her
            let s = state(&c);
            let get = |s: &str, k: &str| s.lines().find_map(|l| l.strip_prefix(k)?.strip_prefix('=')).unwrap().parse::<f32>().unwrap();
            let mut f = RECT::default();
            let _ = GetWindowRect(daw, &mut f);
            let (x, y) = (f.left as f32 + get(&s, "x") * (f.right - f.left) as f32, f.top as f32 + (get(&s, "y") - get(&s, "tall") * 0.5) * (f.bottom - f.top) as f32);
            let key = |up: bool| keybd_event(VK_MENU.0 as u8, 0, if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) }, 0);
            let _ = SetCursorPos(x as i32, y as i32);
            wait(0.3);
            let under = |x: f32, y: f32| { let h = WindowFromPoint(POINT { x: x as i32, y: y as i32 }); let mut n = [0u16; 64]; let l = GetClassNameW(h, &mut n) as usize; String::from_utf16_lossy(&n[..l]) };
            println!("under the mouse without Alt: {}", under(x, y));
            key(false);
            wait(0.5);
            println!("under the mouse with Alt: {}", under(x, y));
            mouse_event(MOUSEEVENTF_LEFTDOWN, 0, 0, 0, 0);
            for i in 1..=12 { let _ = SetCursorPos(x as i32 - i * 40, y as i32 - i * 8); wait(0.05); }
            shoot(&out.join("4-carried.png"));
            mouse_event(MOUSEEVENTF_LEFTUP, 0, 0, 0, 0);
            key(true);
            wait(0.5);
            println!("moved from x={} to x={}", get(&s, "x"), get(&state(&c), "x"));
            let carried = get(&s, "x") - get(&state(&c), "x");
            assert!(carried > 0.15, "Alt and drag did not move her");
            assert_eq!(under(x, y), "TFruityLoopsMainForm", "clicks have to reach the DAW again");

            // move the DAW; she has to follow
            let _ = SetWindowPos(daw, None, 160, 90, 1200, 700, SWP_NOZORDER);
            wait(1.2);
            shoot(&out.join("5-moved.png"));
            let _ = SetWindowPos(daw, None, 20, 10, (sw - 40).min(1880), sh - 60, SWP_NOZORDER);

            // film: again with the window open
            let v = ComPtr::from_raw(e.createView(c"editor".as_ptr())).expect("view");
            let holder = CreateWindowExW(Default::default(), w!("Wrapper"), w!(""), WS_CHILD | WS_VISIBLE | WS_CLIPCHILDREN | WS_BORDER, 90, 70, r.right + 2, r.bottom + 2, Some(daw), None, Some(me), None).unwrap();
            assert_eq!(v.attached(holder.0, c"HWND".as_ptr()), kResultOk);
            let view = GetWindow(holder, GW_CHILD).unwrap();
            let click = |x: f32, y: f32| {
                let _ = PostMessageW(Some(view), WM_LBUTTONDOWN, WPARAM(1), to(x, y));
                let _ = PostMessageW(Some(view), WM_LBUTTONUP, WPARAM(0), to(x, y));
                pump(Duration::from_millis(250));
            };
            wait(1.0);
            snd.play.store(false, Relaxed);
            wait(0.6);
            click(1132.0, 725.0);
            wait(0.4);
            shoot(&out.join("6-armed.png"));
            snd.play.store(true, Relaxed);
            wait(3.0);
            let mut vr = RECT::default();
            let _ = GetWindowRect(view, &mut vr);
            let _ = SetCursorPos((vr.left + vr.right) / 2, (vr.top + vr.bottom) / 2);
            wait(3.0);
            shoot(&out.join("7-rolling.png"));
            snd.play.store(false, Relaxed);
            wait(5.0);
            shoot(&out.join("8-saved.png"));

            // projects have to come back the way they were
            let s = state(&c);
            let c2 = m.make("ONDA");
            c2.initialize(std::ptr::null_mut());
            restore(&c2, &s.replace("on_daw=true", "on_daw=false"));
            assert_eq!(state(&c2), s.replace("on_daw=true", "on_daw=false"));
            c2.terminate();
            drop(c2);
            let keys = m.make("ONDA Keys");
            keys.initialize(std::ptr::null_mut());
            assert_eq!(keys.getBusCount(MediaTypes_::kEvent as i32, BusDirections_::kInput as i32), 1);
            keys.terminate();
            drop(keys);

            v.removed();
            let _ = DestroyWindow(holder);
            drop(v);
            snd.stop.store(true, Relaxed);
            snd.t.unwrap().join().unwrap();
            println!("blocks changed: {}  slowest process(): {} us", snd.changed.load(Relaxed), snd.worst.load(Relaxed));
            println!("edits reported: {}  gestures left open: {}", handler.edits.lock().unwrap().len(), handler.open.lock().unwrap());
            assert_eq!(snd.changed.load(Relaxed), 0, "sound must pass through untouched");
            assert_eq!(*handler.open.lock().unwrap(), 0);
            c.setActive(0);
            e.setComponentHandler(std::ptr::null_mut());
            let t = Instant::now();
            c.terminate();
            println!("terminate took {} ms", t.elapsed().as_millis());
            assert!(t.elapsed().as_secs_f32() < 9.5);
            drop(e);
            drop(c);
            m.close();
            pump(Duration::from_millis(300));
            // a second life in the same process
            let m = Module::open(plugin);
            let c = m.make("ONDA");
            c.initialize(std::ptr::null_mut());
            c.terminate();
            drop(c);
            m.close();
            shoot(&out.join("9-after.png"));
            println!("PASS");
        }
    }

    #[allow(non_snake_case)]
    unsafe extern "system" fn DefWindowProcW_(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT { DefWindowProcW(h, m, w, l) }
}
