//! The VST3 side: what the host sees.
use crate::bus::{lock, Bus, CUES};
use crate::win::{self, Shell, STEPS};
use onda_core::console::{Settings, MIN_SIZE, PARAMS, SIZE};
use std::cell::Cell;
use std::ffi::{c_char, c_void, CStr};
use std::sync::atomic::Ordering::*;
use std::sync::Arc;
use vst3::{uid, Class, ComPtr, ComRef, ComWrapper, Steinberg::Vst::*, Steinberg::*};

fn cstr(src: &str, dst: &mut [c_char]) {
    let n = src.len().min(dst.len() - 1);
    for (s, d) in src.bytes().take(n).zip(dst.iter_mut()) { *d = s as c_char }
    dst[n] = 0;
}
fn wstr(src: &str, dst: &mut [TChar]) {
    let n = dst.len() - 1;
    let mut i = 0;
    for c in src.encode_utf16().take(n) { dst[i] = c as TChar; i += 1 }
    dst[i] = 0;
}

/// Component and controller in one object; hosts accept this and nothing has to be kept in step.
struct Onda { keys: bool, shell: Arc<Shell> }

impl Class for Onda { type Interfaces = (IComponent, IAudioProcessor, IProcessContextRequirements, IEditController); }

const ONDA: TUID = uid(0x4F4E4441, 0x5C1E4B27, 0x9A3D6E10, 0x7B42C9F1);
const KEYS: TUID = uid(0x4F4E4441, 0x4B455953, 0xA1D24C7E, 0x18F06B3D);

impl Onda {
    fn new(keys: bool) -> Onda {
        let s = Settings { by: crate::remembered(), ..Default::default() };
        Onda { keys, shell: Arc::new(Shell::new(Arc::new(Bus::new(s)))) }
    }
    fn bus(&self) -> &Bus { &self.shell.bus }
}

impl IPluginBaseTrait for Onda {
    unsafe fn initialize(&self, _: *mut FUnknown) -> tresult { self.shell.start(); kResultOk }
    unsafe fn terminate(&self) -> tresult { self.shell.stop(); kResultOk }
}

impl IComponentTrait for Onda {
    unsafe fn getControllerClassId(&self, _: *mut TUID) -> tresult { kNotImplemented }
    unsafe fn setIoMode(&self, _: IoMode) -> tresult { kNotImplemented }
    unsafe fn getBusCount(&self, kind: MediaType, dir: BusDirection) -> i32 {
        let input = dir == BusDirections_::kInput as BusDirection;
        match kind as MediaTypes {
            MediaTypes_::kAudio => !(self.keys && input) as i32,
            MediaTypes_::kEvent => (self.keys && input) as i32,
            _ => 0,
        }
    }
    unsafe fn getBusInfo(&self, kind: MediaType, dir: BusDirection, i: i32, out: *mut BusInfo) -> tresult {
        if out.is_null() || i != 0 || self.getBusCount(kind, dir) == 0 { return kInvalidArgument }
        let b = &mut *out;
        b.mediaType = kind;
        b.direction = dir;
        b.channelCount = if kind == MediaTypes_::kAudio as MediaType { 2 } else { 1 };
        wstr(if kind == MediaTypes_::kEvent as MediaType { "Notes" } else if dir == BusDirections_::kInput as BusDirection { "In" } else { "Out" }, &mut b.name);
        b.busType = BusTypes_::kMain as BusType;
        b.flags = BusInfo_::BusFlags_::kDefaultActive as u32;
        kResultOk
    }
    unsafe fn getRoutingInfo(&self, _: *mut RoutingInfo, _: *mut RoutingInfo) -> tresult { kNotImplemented }
    unsafe fn activateBus(&self, kind: MediaType, dir: BusDirection, i: i32, _: TBool) -> tresult {
        if i == 0 && self.getBusCount(kind, dir) > 0 { kResultOk } else { kInvalidArgument }
    }
    unsafe fn setActive(&self, _: TBool) -> tresult { kResultOk }

    unsafe fn setState(&self, st: *mut IBStream) -> tresult {
        let Some(st) = ComRef::from_raw(st) else { return kInvalidArgument };
        let (mut all, mut buf) = (vec![], [0u8; 1024]);
        while all.len() < 65536 {
            let mut n = 0;
            if st.read(buf.as_mut_ptr() as *mut c_void, buf.len() as i32, &mut n) != kResultOk || n <= 0 { break }
            all.extend_from_slice(&buf[..(n as usize).min(buf.len())]);
        }
        let Some(mut s) = Settings::load(&String::from_utf8_lossy(&all)) else { return kResultFalse };
        if s.by.is_empty() { s.by = crate::remembered() }
        *lock(&self.bus().settings) = s;
        kResultOk
    }
    unsafe fn getState(&self, st: *mut IBStream) -> tresult {
        let Some(st) = ComRef::from_raw(st) else { return kInvalidArgument };
        let t = lock(&self.bus().settings).save();
        let mut n = 0;
        let r = st.write(t.as_ptr() as *mut c_void, t.len() as i32, &mut n);
        if r == kResultOk && (n == t.len() as i32 || n == 0) { kResultOk } else { kResultFalse }
    }
}

impl IAudioProcessorTrait for Onda {
    unsafe fn setBusArrangements(&self, ins: *mut SpeakerArrangement, ni: i32, outs: *mut SpeakerArrangement, no: i32) -> tresult {
        let ok = |p: *mut SpeakerArrangement, n: i32, want: i32| n == want && (0..n).all(|i| *p.offset(i as isize) == SpeakerArr::kStereo);
        if ok(ins, ni, !self.keys as i32) && ok(outs, no, 1) { kResultTrue } else { kResultFalse }
    }
    unsafe fn getBusArrangement(&self, dir: BusDirection, i: i32, out: *mut SpeakerArrangement) -> tresult {
        if i != 0 || self.getBusCount(MediaTypes_::kAudio as MediaType, dir) == 0 { return kInvalidArgument }
        *out = SpeakerArr::kStereo;
        kResultOk
    }
    unsafe fn canProcessSampleSize(&self, s: i32) -> tresult {
        if s == SymbolicSampleSizes_::kSample32 as i32 { kResultOk } else { kResultFalse }
    }
    unsafe fn getLatencySamples(&self) -> u32 { 0 }
    unsafe fn setupProcessing(&self, s: *mut ProcessSetup) -> tresult {
        let r = (*s).sampleRate;
        if r.is_finite() && r > 1000.0 { self.bus().rate.store(r.round() as u32, Release) }
        kResultOk
    }
    unsafe fn setProcessing(&self, _: TBool) -> tresult { kResultOk }

    unsafe fn process(&self, data: *mut ProcessData) -> tresult {
        let d = &*data;
        let bus = self.bus();
        if let Some(c) = ComRef::from_raw(d.inputParameterChanges) {
            for i in 0..c.getParameterCount() {
                let Some(q) = ComRef::from_raw(c.getParameterData(i)) else { continue };
                let (n, mut at, mut v) = (q.getPointCount(), 0, 0.0);
                if n > 0 && q.getPoint(n - 1, &mut at, &mut v) == kResultTrue { bus.automate(q.getParameterId() as usize, v) }
            }
        }
        if let (true, Some(l)) = (self.keys, ComRef::from_raw(d.inputEvents)) {
            for i in 0..l.getEventCount() {
                let mut e: Event = std::mem::zeroed();
                if l.getEvent(i, &mut e) != kResultOk { continue }
                match e.r#type as u32 {
                    0 => { let n = e.__field0.noteOn; if n.velocity > 0.0 { CUES.note_on(n.pitch as i32, STEPS) } else { CUES.note_off(n.pitch as i32) } }
                    1 => CUES.note_off(e.__field0.noteOff.pitch as i32),
                    _ => {}
                }
            }
        }
        if let Some(c) = d.processContext.as_ref() {
            let has = |f: u32| c.state & f != 0;
            use ProcessContext_::StatesAndFlags_ as F;
            let bpm = if has(F::kTempoValid as u32) { c.tempo } else { 120.0 };
            let ppq = if has(F::kProjectTimeMusicValid as u32) { c.projectTimeMusic } else if c.sampleRate > 0.0 { c.projectTimeSamples as f64 / c.sampleRate * bpm / 60.0 } else { 0.0 };
            bus.transport.publish(ppq, bpm, has(F::kPlaying as u32));
        }

        // sound goes through bit for bit
        let n = d.numSamples.max(0) as usize;
        if n == 0 || d.numOutputs < 1 || d.outputs.is_null() { return kResultOk }
        let out = &mut *d.outputs;
        let ptrs = |b: &AudioBusBuffers| {
            let p = b.__field0.channelBuffers32;
            if p.is_null() || b.numChannels < 1 { return None }
            Some((*p, if b.numChannels > 1 { *p.add(1) } else { *p }))
        };
        let from = if self.keys || d.numInputs < 1 || d.inputs.is_null() { None } else { ptrs(&*d.inputs) };
        let to = &mut *out;
        let channels = if to.__field0.channelBuffers32.is_null() { 0 } else { to.numChannels.max(0) as usize };
        match from {
            Some((l, r)) if !l.is_null() && !r.is_null() => {
                bus.ring.write(n, |i| (*l.add(i), *r.add(i)));
                for c in 0..channels {
                    let o = *to.__field0.channelBuffers32.add(c);
                    let i = if c == 0 { l } else { r };
                    if !o.is_null() && o != i { std::ptr::copy(i, o, n) }
                }
                to.silenceFlags = (*d.inputs).silenceFlags;
            }
            _ => {
                for c in 0..channels {
                    let o = *to.__field0.channelBuffers32.add(c);
                    if !o.is_null() { std::ptr::write_bytes(o, 0, n) }
                }
                to.silenceFlags = (1u64 << channels.min(63)) - 1;
            }
        }
        kResultOk
    }
    unsafe fn getTailSamples(&self) -> u32 { 0 }
}

impl IProcessContextRequirementsTrait for Onda {
    unsafe fn getProcessContextRequirements(&self) -> u32 {
        use IProcessContextRequirements_::Flags_ as F;
        (F::kNeedProjectTimeMusic | F::kNeedTempo | F::kNeedTransportState) as u32
    }
}

impl IEditControllerTrait for Onda {
    unsafe fn setComponentState(&self, _: *mut IBStream) -> tresult { kResultOk }
    unsafe fn setState(&self, _: *mut IBStream) -> tresult { kResultOk }
    unsafe fn getState(&self, _: *mut IBStream) -> tresult { kResultOk }
    unsafe fn getParameterCount(&self) -> i32 { PARAMS.len() as i32 }
    unsafe fn getParameterInfo(&self, i: i32, out: *mut ParameterInfo) -> tresult {
        let Some(p) = PARAMS.get(i as usize) else { return kInvalidArgument };
        let o = &mut *out;
        o.id = i as u32;
        wstr(p.name, &mut o.title);
        wstr(p.name, &mut o.shortTitle);
        wstr("", &mut o.units);
        o.stepCount = p.steps;
        o.defaultNormalizedValue = Settings::default().get(i as usize);
        o.unitId = 0;
        o.flags = ParameterInfo_::ParameterFlags_::kCanAutomate as i32;
        kResultOk
    }
    unsafe fn getParamStringByValue(&self, i: u32, v: f64, out: *mut String128) -> tresult {
        if i as usize >= PARAMS.len() { return kInvalidArgument }
        let mut s = Settings::default();
        if i as usize >= 15 { wstr(if v >= 0.5 { "On" } else { "Off" }, &mut *out); return kResultOk }
        s.set(i as usize, v);
        wstr(&s.show_value(i as usize), &mut *out);
        kResultOk
    }
    unsafe fn getParamValueByString(&self, i: u32, s: *mut TChar, out: *mut f64) -> tresult {
        if i as usize >= PARAMS.len() || s.is_null() { return kInvalidArgument }
        let mut n = 0;
        while n < 127 && *s.add(n) != 0 { n += 1 }
        let t = String::from_utf16_lossy(std::slice::from_raw_parts(s as *const u16, n));
        let t = t.trim();
        // try every value the parameter can show, then a plain percentage
        let steps = PARAMS[i as usize].steps;
        let many = if steps > 0 { steps } else { 200 };
        let hit = (0..=many).map(|k| k as f64 / many as f64).find(|v| {
            let mut s = Settings::default();
            s.set(i as usize, *v);
            s.show_value(i as usize).eq_ignore_ascii_case(t)
        });
        match hit.or_else(|| t.trim_end_matches('%').trim().parse::<f64>().ok().filter(|v| (0.0..=100.0).contains(v)).map(|v| v / 100.0)) {
            Some(v) => { *out = v; kResultOk }
            None => kResultFalse,
        }
    }
    unsafe fn normalizedParamToPlain(&self, i: u32, v: f64) -> f64 {
        match PARAMS.get(i as usize) { Some(p) if p.steps > 0 => (v * p.steps as f64).round(), _ => v }
    }
    unsafe fn plainParamToNormalized(&self, i: u32, v: f64) -> f64 {
        match PARAMS.get(i as usize) { Some(p) if p.steps > 0 => v / p.steps as f64, _ => v }
    }
    unsafe fn getParamNormalized(&self, i: u32) -> f64 {
        if (i as usize) < PARAMS.len() { lock(&self.bus().settings).get(i as usize) } else { 0.0 }
    }
    unsafe fn setParamNormalized(&self, i: u32, v: f64) -> tresult {
        if i as usize >= PARAMS.len() || !v.is_finite() { return kInvalidArgument }
        lock(&self.bus().settings).set(i as usize, v);
        kResultOk
    }
    unsafe fn setComponentHandler(&self, h: *mut IComponentHandler) -> tresult {
        *self.shell.handler.borrow_mut() = ComRef::from_raw(h).map(|h| h.to_com_ptr());
        kResultOk
    }
    unsafe fn createView(&self, name: *const c_char) -> *mut IPlugView {
        if name.is_null() || CStr::from_ptr(name).to_bytes() != b"editor" { return std::ptr::null_mut() }
        let k = win::system_scale();
        let v = View { shell: self.shell.clone(), window: Cell::new(0), scale: Cell::new(k), size: Cell::new(((SIZE.0 * k) as i32, (SIZE.1 * k) as i32)), frame: Cell::new(std::ptr::null_mut()) };
        v.shell.bus.scale.store(k.to_bits(), Release);
        ComWrapper::new(v).to_com_ptr::<IPlugView>().map_or(std::ptr::null_mut(), ComPtr::into_raw)
    }
}

struct View { shell: Arc<Shell>, window: Cell<isize>, scale: Cell<f32>, size: Cell<(i32, i32)>, frame: Cell<*mut IPlugFrame> }

impl Class for View { type Interfaces = (IPlugView, IPlugViewContentScaleSupport); }

impl View {
    fn close(&self) {
        let w = self.window.replace(0);
        if w != 0 { self.shell.close_view(w) }
    }
}
impl Drop for View { fn drop(&mut self) { self.close() } }

impl IPlugViewTrait for View {
    unsafe fn isPlatformTypeSupported(&self, t: FIDString) -> tresult {
        if !t.is_null() && CStr::from_ptr(t).to_bytes() == b"HWND" { kResultTrue } else { kResultFalse }
    }
    unsafe fn attached(&self, parent: *mut c_void, t: FIDString) -> tresult {
        if parent.is_null() || self.isPlatformTypeSupported(t) != kResultTrue { return kInvalidArgument }
        self.close();
        let (w, h) = self.size.get();
        match self.shell.open_view(parent as isize, w, h) {
            Some(v) => { self.window.set(v); kResultOk }
            None => kResultFalse,
        }
    }
    unsafe fn removed(&self) -> tresult { self.close(); kResultOk }
    unsafe fn onWheel(&self, _: f32) -> tresult { kResultFalse }
    unsafe fn onKeyDown(&self, _: char16, _: i16, _: i16) -> tresult { if self.shell.bus.typing.load(Relaxed) { kResultTrue } else { kResultFalse } }
    unsafe fn onKeyUp(&self, _: char16, _: i16, _: i16) -> tresult { if self.shell.bus.typing.load(Relaxed) { kResultTrue } else { kResultFalse } }
    unsafe fn getSize(&self, r: *mut ViewRect) -> tresult {
        if r.is_null() { return kInvalidArgument }
        let (w, h) = self.size.get();
        *r = ViewRect { left: 0, top: 0, right: w, bottom: h };
        kResultOk
    }
    unsafe fn onSize(&self, r: *mut ViewRect) -> tresult {
        let Some(r) = r.as_ref() else { return kInvalidArgument };
        let s = ((r.right - r.left).max(1), (r.bottom - r.top).max(1));
        self.size.set(s);
        if self.window.get() != 0 { self.shell.size_view(self.window.get(), s.0, s.1) }
        kResultOk
    }
    unsafe fn onFocus(&self, _: TBool) -> tresult { kResultOk }
    unsafe fn setFrame(&self, f: *mut IPlugFrame) -> tresult { self.frame.set(f); kResultOk }
    unsafe fn canResize(&self) -> tresult { kResultTrue }
    unsafe fn checkSizeConstraint(&self, r: *mut ViewRect) -> tresult {
        let Some(r) = r.as_mut() else { return kInvalidArgument };
        let k = self.scale.get();
        r.right = r.left + (r.right - r.left).max((MIN_SIZE.0 * k).ceil() as i32);
        r.bottom = r.top + (r.bottom - r.top).max((MIN_SIZE.1 * k).ceil() as i32);
        kResultTrue
    }
}

impl IPlugViewContentScaleSupportTrait for View {
    unsafe fn setContentScaleFactor(&self, k: f32) -> tresult {
        if !(0.5..=4.0).contains(&k) { return kInvalidArgument }
        let was = self.scale.replace(k);
        if (was - k).abs() < 0.01 { return kResultOk }
        self.shell.bus.scale.store(k.to_bits(), Release);
        let (w, h) = self.size.get();
        self.size.set(((w as f32 * k / was).round() as i32, (h as f32 * k / was).round() as i32));
        // already on screen: ask the host for the new size
        if let (true, Some(f)) = (self.window.get() != 0, ComRef::from_raw(self.frame.get())) {
            let (w, h) = self.size.get();
            let mut r = ViewRect { left: 0, top: 0, right: w, bottom: h };
            let me: *mut IPlugView = std::ptr::null_mut();
            f.resizeView(me, &mut r);
        }
        kResultOk
    }
}

struct Factory;
impl Class for Factory { type Interfaces = (IPluginFactory2,); }

const PLUGINS: [(TUID, &str, &str); 2] = [(ONDA, "ONDA", "Fx|Analyzer"), (KEYS, "ONDA Keys", "Instrument")];
const VENDOR: &str = "ONDA";

impl IPluginFactoryTrait for Factory {
    unsafe fn getFactoryInfo(&self, i: *mut PFactoryInfo) -> tresult {
        let i = &mut *i;
        cstr(VENDOR, &mut i.vendor);
        cstr("", &mut i.url);
        cstr("", &mut i.email);
        i.flags = PFactoryInfo_::FactoryFlags_::kUnicode as i32;
        kResultOk
    }
    unsafe fn countClasses(&self) -> i32 { PLUGINS.len() as i32 }
    unsafe fn getClassInfo(&self, i: i32, out: *mut PClassInfo) -> tresult {
        let Some(p) = PLUGINS.get(i as usize) else { return kInvalidArgument };
        let o = &mut *out;
        o.cid = p.0;
        o.cardinality = PClassInfo_::ClassCardinality_::kManyInstances as i32;
        cstr("Audio Module Class", &mut o.category);
        cstr(p.1, &mut o.name);
        kResultOk
    }
    unsafe fn createInstance(&self, cid: FIDString, iid: FIDString, obj: *mut *mut c_void) -> tresult {
        if cid.is_null() || iid.is_null() || obj.is_null() { return kInvalidArgument }
        let Some(p) = PLUGINS.iter().find(|p| p.0 == *(cid as *const TUID)) else { return kInvalidArgument };
        let Some(o) = ComWrapper::new(Onda::new(p.0 == KEYS)).to_com_ptr::<FUnknown>() else { return kResultFalse };
        let o = o.as_ptr();
        ((*(*o).vtbl).queryInterface)(o, iid as *mut TUID, obj)
    }
}
impl IPluginFactory2Trait for Factory {
    unsafe fn getClassInfo2(&self, i: i32, out: *mut PClassInfo2) -> tresult {
        let Some(p) = PLUGINS.get(i as usize) else { return kInvalidArgument };
        let o = &mut *out;
        o.cid = p.0;
        o.cardinality = PClassInfo_::ClassCardinality_::kManyInstances as i32;
        cstr("Audio Module Class", &mut o.category);
        cstr(p.1, &mut o.name);
        o.classFlags = 0;
        cstr(p.2, &mut o.subCategories);
        cstr(VENDOR, &mut o.vendor);
        cstr(env!("CARGO_PKG_VERSION"), &mut o.version);
        cstr("VST 3.8.0", &mut o.sdkVersion);
        kResultOk
    }
}

#[no_mangle]
extern "system" fn InitDll() -> bool { true }
#[no_mangle]
extern "system" fn ExitDll() -> bool { win::unregister(); true }
#[no_mangle]
extern "system" fn GetPluginFactory() -> *mut IPluginFactory {
    ComWrapper::new(Factory).to_com_ptr::<IPluginFactory>().map_or(std::ptr::null_mut(), ComPtr::into_raw)
}
