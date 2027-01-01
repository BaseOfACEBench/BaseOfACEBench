//! SNES: BizHawk's bsnes v115+ core, built from BizHawk's source with a patch that only observes.
//!
//! The patch (nix/bsnes-sa1.patch) reports what the SA-1 does. That is a second, faster processor in
//! some cartridges, and BizHawk's own hooks only cover the main one. The core runs inside BizHawk's
//! Waterbox: see waterbox.rs. Its interface is in BizHawk's BsnesApi.cs and BsnesCore.cs.
//!
//! Each byte of memory has one name here, whichever processor uses it and through whichever window:
//! $7E0000-$7FFFFF is work RAM, $003000-$0037FF the SA-1's internal RAM, and $400000 up cartridge RAM.

use std::{ffi::{CStr, c_char, c_void}, ptr::{null, null_mut}, sync::OnceLock};

use anyhow::{Context, Result, ensure};

use super::{Current, Emulator, MAX_REGISTERS, Observer, Specs, State, library, setting};
use super::waterbox::{Host, Layout, Waterbox, active, call, load_host, quietly, read_from, write_to};

/// Set in addresses that the SA-1 used, and in the trace.
const SA1: u32 = 1 << 24;
/// Set as well if its DMA did.
const SA1_DMA: u32 = 1 << 25;
const RESET: u32 = 1 << 24;

// A frame's length is in master clocks. BizHawk counts whole frames too.
static NTSC: Specs = Specs {
    width: 256, height: 224, clock: 21_477_272, fps: (21_477_272, 357366), keys: 0xFF_FFFF, power: 1 << 25,
};
static PAL: Specs = Specs { clock: 21_281_370, fps: (21_281_370, 4 * 341 * 312), ..NTSC };

#[repr(C)]
struct Init {
    entropy: i32,
    left_port: u32,
    right_port: u32,
    hotfixes: bool,
    fast_ppu: bool,
    fast_dsp: bool,
    fast_coprocessors: bool,
    region_override: i32,
}
/// Every setting here must match bk2.rs. The fast coprocessors would skip the waits when both
/// processors want the same memory.
fn settings(pal: bool) -> Init {
    Init {
        entropy: 0, left_port: 1, right_port: 1, hotfixes: true, fast_ppu: true, fast_dsp: false, fast_coprocessors: false,
        region_override: if pal { 2 } else { 1 },
    }
}

#[repr(C)]
#[derive(Default)]
struct Registers {
    pc: u32,
    a: u16,
    x: u16,
    y: u16,
    z: u16,
    s: u16,
    d: u16,
    b: u8,
    p: u8,
    mdr: u8,
    e: bool,
    v: u16,
    h: u16,
}

library!(Core, "snes_", {
    init: unsafe extern "C" fn(*const Init),
    set_callbacks: unsafe extern "C" fn(*const [*mut c_void; CALLBACKS]),
    load_cartridge_normal: unsafe extern "C" fn(*const u8, i32),
    set_layer_enables: unsafe extern "C" fn(*const [bool; 12]),
    set_ppu_sprite_limit_enabled: unsafe extern "C" fn(bool),
    set_overscan_enabled: unsafe extern "C" fn(bool),
    set_cursor_enabled: unsafe extern "C" fn(bool),
    set_hooks_enabled: unsafe extern "C" fn(bool, bool, bool),
    set_trace_enabled: unsafe extern "C" fn(bool),
    set_video_enabled: unsafe extern "C" fn(bool),
    set_audio_enabled: unsafe extern "C" fn(bool),
    get_region: unsafe extern "C" fn() -> u32,
    reset: unsafe extern "C" fn(),
    power: unsafe extern "C" fn(),
    run: unsafe extern "C" fn(bool) -> bool,
    get_audiobuffer_and_size: unsafe extern "C" fn(*mut i32) -> *const i16,
    get_cpu_registers: unsafe extern "C" fn(*mut Registers),
    bus_write: unsafe extern "C" fn(u32, u8),
    msu_sync: unsafe extern "C" fn() -> bool,
});
// What our patch adds.
library!(Patch, "ace_", {
    sa1_registers: unsafe extern "C" fn(*mut Registers),
    canonical: unsafe extern "C" fn(u32) -> u32,
    peek: unsafe extern "C" fn(u32) -> u8,
});

static WATERBOX: OnceLock<(Waterbox, Vec<u8>)> = OnceLock::new();

pub struct Snes {
    wbx: &'static Waterbox,
    rom: Vec<u8>,
    pal: bool,
    /// Taken only while the console is rebuilt.
    inner: Option<Box<Inner>>,
    /// What the child of a fork starts from.
    saved: Vec<u8>,
    frames: u64,
}

struct Inner {
    host: Host,
    core: Core,
    patch: Patch,
    thunks: [*mut c_void; CALLBACKS],
    buttons: u32,
    seen: Observer,
    pixels: Vec<u32>,
    audio: Vec<i16>,
}

thread_local! {
    static CURRENT: Current<Inner> = const { Current::none() };
}
fn current<'a>() -> Option<&'a mut Inner> {
    // SAFETY: `frame` set this to a live console, and nothing else uses it while a callback runs.
    CURRENT.with(|c| unsafe { c.0.get().as_mut() })
}

impl Inner {
    /// The one name of a byte. Only cartridge RAM needs to ask, because its windows can move.
    fn canonical(&self, addr: u32) -> u32 {
        let (bank, offset) = (addr >> 16 & 0xFF, addr & 0xFFFF);
        let low_bank = bank & 0x40 == 0;
        if (low_bank && offset >= 0x8000) || bank >= 0xC0 {
            return addr & 0xFF_FFFF;
        }
        if addr & SA1 != 0 && bank >> 1 == 0x3F {
            return addr; // The SA-1 can't reach work RAM, so this must not look like it.
        }
        // SAFETY: the host is active.
        unsafe { (self.patch.canonical)(addr & (0xFF_FFFF | SA1)) }
    }

    /// pc, a, x, y, s, d, db, p and e of the main processor, the same for the SA-1, and which one
    /// this is about.
    fn registers(&self, sa1: bool) -> [u32; MAX_REGISTERS] {
        let (mut both, mut out) = ([Registers::default(), Registers::default()], [0; MAX_REGISTERS]);
        // SAFETY: the host is active.
        unsafe {
            (self.core.get_cpu_registers)(&mut both[0]);
            (self.patch.sa1_registers)(&mut both[1]);
        }
        for (r, out) in both.iter().zip(out.as_chunks_mut::<9>().0) {
            *out = [r.pc, r.a.into(), r.x.into(), r.y.into(), r.s.into(), r.d.into(), r.b.into(), r.p.into(), r.e.into()];
        }
        out[18] = sa1.into();
        out
    }
}

extern "C" fn on_exec(raw: u32) {
    let Some(inner) = current() else { return };
    let addr = inner.canonical(raw);
    let seen: *mut Observer = &mut inner.seen;
    // SAFETY: the closures use everything but `seen`. The host is active.
    let seen = unsafe { &mut *seen };
    seen.trace_mark = raw & SA1;
    seen.on_exec(addr, || inner.registers(raw & SA1 != 0), |a| Some(unsafe { (inner.patch.peek)(a) }), || true);
}
extern "C" fn on_write(raw: u32, _: *mut u8) {
    let Some(inner) = current() else { return };
    let addr = if raw & SA1_DMA != 0 { raw & 0xFF_FFFF } else { inner.canonical(raw) };
    for _ in 0..inner.seen.write_watches.iter().filter(|w| **w == addr).count() {
        let registers = inner.registers(raw & SA1 != 0);
        inner.seen.record(addr, true, registers);
    }
}
extern "C" fn on_video(data: *const u16, width: i32, height: i32, pitch: i32) {
    let Some(inner) = current() else { return };
    // High-resolution modes have twice the columns, and interlaced ones twice the rows. A television
    // blurs neighbouring columns together, and games use that to mix colors.
    let (across, down) = (width as usize / NTSC.width, height as usize / NTSC.height);
    if across == 0 || down == 0 {
        return;
    }
    let channel = |c: u32, shift: u32| c >> shift & 31;
    for y in 0..NTSC.height {
        for x in 0..NTSC.width {
            // SAFETY: the core gives a picture of this size.
            let color = |i: usize| u32::from(unsafe { *data.add(y * down * pitch as usize + x * across + i) });
            let (first, last) = (color(0), color(across - 1));
            inner.pixels[y * NTSC.width + x] = [10, 5, 0].into_iter().fold(0xFF, |out, shift| {
                let c = channel(first, shift) + channel(last, shift); // Red, green, blue; 0 to 62.
                out << 8 | (c << 2 | c >> 4)
            });
        }
    }
}
extern "C" fn on_input(port: i32, _: i32, id: i32) -> i16 {
    // The core's order: up, down, left, right, b, a, y, x, l, r, select, start.
    const BITS: [u32; 12] = [4, 5, 6, 7, 0, 8, 1, 9, 10, 11, 2, 3];
    let (Some(inner), Some(bit)) = (current(), BITS.get(id as usize)) else { return 0 };
    (inner.buttons >> (bit + 12 * port as u32) & 1) as i16
}
extern "C" fn on_file(_: i32, _: *const c_char, _: bool) -> *const c_char {
    null()
}
extern "C" fn nothing() {}
extern "C" fn no_lag(_: bool) {}
extern "C" fn on_trace(_: *const c_char, _: *const c_char) {}
extern "C" fn time() -> i64 {
    1_262_304_000 // 2010-01-01. Only cartridges with a clock ask.
}
extern "C" fn no_music(_: u16) -> bool {
    false
}
extern "C" fn no_seek(_: i64, _: bool) {}
extern "C" fn no_byte() -> u8 {
    0
}
extern "C" fn at_end() -> bool {
    true
}

const CALLBACKS: usize = 14;
/// In the core's order.
fn callbacks() -> [*mut c_void; CALLBACKS] {
    [
        on_video as *mut c_void, on_input as *mut c_void, nothing as *mut c_void, no_lag as *mut c_void,
        on_file as *mut c_void, on_trace as *mut c_void, on_write as *mut c_void, on_write as *mut c_void,
        on_exec as *mut c_void, time as *mut c_void, no_music as *mut c_void, no_seek as *mut c_void,
        no_byte as *mut c_void, at_end as *mut c_void,
    ]
}

impl Inner {
    /// Start the core as BizHawk does.
    fn start(wbx: &'static Waterbox, file: &[u8], rom: &[u8], pal: bool, seen: Observer) -> Result<Box<Self>> {
        let layout = Layout { sbrk: 12 << 20, sealed: 0, invisible: 140 << 20, plain: 4 << 20, mmap: 33 << 20 };
        let mut rest = file;
        // SAFETY: `rest` outlives the call, which reads the whole file.
        let host = call(|r| unsafe {
            (wbx.create_host)(&layout, c"bsnes.wbx".as_ptr(), read_from, (&raw mut rest).cast(), r)
        })? as Host;
        let started = active(wbx, host, || Self::start_core(wbx, host, rom, pal, seen));
        if started.is_err() {
            let _ = call(|r| unsafe { (wbx.destroy_host)(host, r) });
        }
        started
    }

    fn start_core(wbx: &'static Waterbox, host: Host, rom: &[u8], pal: bool, seen: Observer) -> Result<Box<Self>> {
        // SAFETY: the host is active. The types match the core's interface.
        unsafe {
            let find = |name: &CStr| call(|r| (wbx.get_proc_addr)(host, name.as_ptr(), r)).unwrap_or(0) as *mut c_void;
            let (core, patch) = (Core::load(find)?, Patch::load(find)?);
            let mut thunks = [null_mut(); CALLBACKS];
            for (i, function) in callbacks().into_iter().enumerate() {
                thunks[i] = call(|r| (wbx.get_callback_addr)(host, function, i, r))? as *mut c_void;
            }
            (core.init)(&settings(pal));
            (core.set_callbacks)(&thunks);
            (core.load_cartridge_normal)(rom.as_ptr(), rom.len() as i32);
            (core.set_layer_enables)(&[true; 12]);
            (core.set_ppu_sprite_limit_enabled)(true);
            (core.set_overscan_enabled)(false);
            (core.set_cursor_enabled)(true);
            ensure!((core.get_region)() == u32::from(pal), "the core chose another region");
            call(|r| (wbx.seal)(host, r))?;
            Ok(Box::new(Self {
                host, core, patch, thunks, buttons: 0, seen, pixels: vec![0; NTSC.width * NTSC.height], audio: vec![],
            }))
        }
    }

    fn load(&self, wbx: &Waterbox, state: &[u8]) -> Result<()> {
        let mut rest = state;
        // SAFETY: `host` is live, and `rest` outlives the call.
        call(|r| unsafe { (wbx.load_state)(self.host, read_from, (&raw mut rest).cast(), r) })?;
        active(wbx, self.host, || unsafe {
            (self.core.set_callbacks)(&self.thunks);
            (self.core.msu_sync)(); // As BizHawk does after loading a state.
        });
        Ok(())
    }
}

impl Snes {
    /// `console` is "SNES_US" or "SNES_EU". Any game starts on either, but many then only say that it is the wrong one.
    pub fn new(rom: &[u8], console: &str) -> Result<Self> {
        let pal = console == "SNES_EU";
        // Copiers added 512 bytes in front. BizHawk and we want the cartridge alone.
        ensure!(rom.len() % 1024 != 512, "this ROM file has a copier header: remove its first 512 bytes");
        if WATERBOX.get().is_none() {
            let folder = setting("ACEKIT_BSNES")?;
            let _ = WATERBOX.set((load_host(&folder)?, std::fs::read(format!("{folder}/bsnes.wbx"))?));
        }
        let (wbx, file) = WATERBOX.get().context("not loaded")?;
        let inner = quietly(|| Inner::start(wbx, file, rom, pal, Observer::default())).context("the emulator rejected this ROM")?;
        Ok(Self { wbx, rom: rom.to_vec(), pal, inner: Some(inner), saved: vec![], frames: 0 })
    }

    fn inner(&self) -> &Inner {
        self.inner.as_ref().expect("the console is gone")
    }
    fn inner_mut(&mut self) -> &mut Inner {
        self.inner.as_mut().expect("the console is gone")
    }
}

// SAFETY, for all of the below: `host` is live, and active while the core is called.
impl Emulator for Snes {
    fn specs(&self) -> &'static Specs {
        if self.pal { &PAL } else { &NTSC }
    }
    fn frame(&mut self, buttons: u64) {
        let buttons = buttons as u32; // No higher bits here.
        let wbx = self.wbx;
        let inner: *mut Inner = self.inner_mut();
        CURRENT.with(|c| c.0.set(inner));
        // The callbacks change `inner` while the core runs, so this only uses copies and raw pointers.
        unsafe {
            (*inner).buttons = buttons;
            let (writes, execs) = (!(*inner).seen.write_watches.is_empty(), (*inner).seen.follows());
            let core = &raw const (*inner).core;
            let (sound, size) = active(wbx, (*inner).host, || {
                ((*core).set_hooks_enabled)(false, writes, execs);
                ((*core).set_trace_enabled)(false);
                ((*core).set_video_enabled)(true);
                ((*core).set_audio_enabled)(true);
                if buttons & RESET != 0 {
                    ((*core).reset)();
                }
                if buttons & NTSC.power as u32 != 0 {
                    ((*core).power)();
                }
                ((*core).run)(false);
                let mut size = 0;
                let sound = ((*core).get_audiobuffer_and_size)(&mut size);
                let sound = if size > 0 { std::slice::from_raw_parts(sound, size as usize).to_vec() } else { vec![] };
                (sound, size)
            });
            debug_assert_eq!(sound.len(), size.max(0) as usize);
            (*inner).audio = sound;
        }
        CURRENT.with(|c| c.0.set(null_mut()));
        self.frames += 1;
        self.seen().frame += 1;
    }
    /// In master clocks.
    fn cycles(&self) -> u64 {
        self.frames * u64::from(self.specs().fps.1)
    }
    fn seen(&mut self) -> &mut Observer {
        &mut self.inner_mut().seen
    }
    fn update(&mut self) {}
    fn canonical(&self, addr: u32) -> u32 {
        active(self.wbx, self.inner().host, || self.inner().canonical(addr & 0xFF_FFFF))
    }
    /// As the main processor sees it. Hardware registers have no safe way to be read.
    fn read(&mut self, addr: u32, out: &mut [u8]) {
        let inner = self.inner();
        active(self.wbx, inner.host, || {
            for (byte, i) in out.iter_mut().zip(0..) {
                *byte = unsafe { (inner.patch.peek)(inner.canonical(addr.wrapping_add(i) & 0xFF_FFFF)) };
            }
        });
    }
    fn write(&mut self, addr: u32, data: &[u8]) {
        let inner = self.inner();
        active(self.wbx, inner.host, || {
            for (&byte, i) in data.iter().zip(0..) {
                unsafe { (inner.core.bus_write)(addr.wrapping_add(i) & 0xFF_FFFF, byte) };
            }
        });
    }
    fn registers(&mut self) -> [u32; MAX_REGISTERS] {
        active(self.wbx, self.inner().host, || self.inner().registers(false))
    }
    fn save_state(&mut self) -> Result<Vec<u8>> {
        let mut state: Vec<u8> = vec![];
        call(|r| unsafe { (self.wbx.save_state)(self.inner().host, write_to, (&raw mut state).cast(), r) })?;
        Ok(state)
    }
    fn load_state(&mut self, state: &State) -> Result<()> {
        self.inner().load(self.wbx, &state.data).context("could not load state")?;
        self.frames = state.cycles / u64::from(self.specs().fps.1);
        self.seen().frame = state.frames;
        Ok(())
    }
    fn pixels(&self) -> &[u32] {
        &self.inner().pixels
    }
    fn audio(&self) -> &[i16] {
        &self.inner().audio
    }

    fn before_fork(&mut self) -> Result<()> {
        self.saved = self.save_state().context("could not save the console before a fork")?;
        Ok(())
    }
    /// The child rebuilds its own console: see waterbox.rs.
    fn in_child(&mut self) -> Result<()> {
        let old = *self.inner.take().context("the console is gone")?;
        call(|r| unsafe { (self.wbx.destroy_host)(old.host, r) })?;
        let (_, file) = WATERBOX.get().context("not loaded")?;
        let mut inner = quietly(|| Inner::start(self.wbx, file, &self.rom, self.pal, old.seen))?;
        inner.load(self.wbx, &self.saved)?;
        inner.pixels = old.pixels;
        self.inner = Some(inner);
        Ok(())
    }
}

// SAFETY: a console may move between threads, as long as one at a time uses it.
unsafe impl Send for Snes {}

impl Drop for Snes {
    fn drop(&mut self) {
        if let Some(inner) = self.inner.take() {
            let _ = call(|r| unsafe { (self.wbx.destroy_host)(inner.host, r) });
        }
    }
}
