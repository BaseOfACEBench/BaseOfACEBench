//! Nintendo 64 emulation: BizHawk's Ares64 core, with a patch that reports what the CPU does.
//!
//! It runs inside BizHawk's Waterbox: see waterbox.rs. BizHawk also has a version of this core that recompiles the
//! game's code. This is the one that doesn't, because only it emulates what the CPU's caches hold.

use std::{ffi::{CStr, c_char, c_void}, ptr::{null, null_mut}, sync::OnceLock};

use anyhow::{Context, Result, ensure};

use super::{
    AUDIO_RATE, Current, Emulator, MAX_REGISTERS, Observer, Specs, State, library, psx::{Area, START_TIME}, setting,
    waterbox::{Host, Layout, Waterbox, active, call, load_host, quietly, read_from, write_to},
};

const RAM: u32 = 0x8000_0000;
/// With the Expansion Pak.
const RAM_SIZE: u32 = 0x80_0000;
const RESET: u64 = 1 << 6;
/// The most sound that the core keeps of a frame.
const MAX_SAMPLES: usize = 1023;
/// The core's names for what is in a controller port: a pad with a Controller Pak, and one with nothing in it.
const PORTS: [u32; 4] = [2, 1, 0, 0];
/// The core's bit for each of our lowest 16 bits. The second pad has the same buttons without a gap.
const CORE_BITS: [u32; 16] = [9, 8, 7, 6, 11, 10, NONE, NONE, 3, 2, 1, 0, 13, 12, 4, 5];
const NONE: u32 = 31;

/// What the core's Init takes: pairs of an address and a length.
#[repr(C)]
struct Files {
    pif: (*const u8, u64),
    disk_bios: (*const u8, u64),
    rom: (*const u8, u64),
    others: [(*const u8, u64); 7],
}
#[repr(C)]
struct Frame {
    video: *mut u32,
    sound: *mut i16,
    cycles: i64,
    width: i32,
    height: i32,
    samples: i32,
    lagged: i32,
    time: i64,
    buttons: [u32; 4],
    sticks: [[i16; 2]; 4],
    reset: bool,
    power: bool,
    bob: bool,
    fast_video: bool,
    skip_draw: bool,
}

library!(Core, "", {
    Init: unsafe extern "C" fn(*const Files, *const u32, bool, i64) -> bool,
    GetMemoryAreas: unsafe extern "C" fn(*mut Area),
    FrameAdvance: unsafe extern "C" fn(*mut Frame),
    GetRegisters: unsafe extern "C" fn(*mut u64),
    ace_set_hooks: unsafe extern "C" fn(*mut c_void, *mut c_void),
    ace_clock: unsafe extern "C" fn() -> u64,
    ace_translate: unsafe extern "C" fn(u64) -> i64,
    ace_peek: unsafe extern "C" fn(u64, bool) -> i32,
    ace_poke: unsafe extern "C" fn(u32, u8),
});
type Bus = unsafe extern "C" fn(*mut u8, u64, u64, bool);

/// The host library, and the core that it runs.
static WATERBOX: OnceLock<(Waterbox, Vec<u8>)> = OnceLock::new();

/// Without interlacing. With it, a console is 0.2% slower.
const NTSC: Specs = Specs {
    width: 640, height: 480, clock: 187_500_000, fps: (187_500_000, 262 * 11_927), keys: 0xFFFF_FFFF_3FFF_FF7F, power: 1 << 7,
};
static NTSC_SPECS: Specs = NTSC;
static PAL_SPECS: Specs = Specs { height: 576, fps: (187_500_000, 312 * 12_019), ..NTSC };

/// Registers are the lower halves of r1-r31, pc, hi and lo.
pub struct Nintendo64 {
    wbx: &'static Waterbox,
    game: Game,
    specs: &'static Specs,
    /// Taken only while the console is rebuilt.
    inner: Option<Box<Inner>>,
    /// What the child of a fork starts from.
    saved: Vec<u8>,
    cycles: u64,
    pixels: Vec<u32>,
    audio: Vec<i16>,
}

struct Game {
    rom: Vec<u8>,
    pif: Vec<u8>,
    pal: bool,
}

struct Inner {
    host: Host,
    core: Core,
    exec: *mut c_void,
    write: *mut c_void,
    bus: Bus,
    /// The core's clock after it started.
    start: u64,
    seen: Observer,
}

thread_local! {
    static CURRENT: Current<Inner> = const { Current::none() };
}

/// A 32-bit address as the CPU has it.
fn wide(addr: u32) -> u64 {
    addr as i32 as u64
}

/// Name RAM as 0x80000000-0x807FFFFF, wherever the CPU sees it. The host must be active.
fn canonical(core: &Core, addr: u64) -> u32 {
    let physical = match addr as u32 >> 30 {
        // Two views of the same memory, with and without the caches.
        2 if addr == wide(addr as u32) => i64::from(addr as u32 & 0x1FFF_FFFF),
        // SAFETY: the host is active.
        _ => unsafe { (core.ace_translate)(addr) },
    };
    if (0..RAM_SIZE.into()).contains(&physical) { RAM | physical as u32 } else { addr as u32 }
}

fn registers(core: &Core) -> [u32; MAX_REGISTERS] {
    let mut raw = [0; 35]; // r0-r31, lo, hi, pc.
    // SAFETY: the host is active, and the core writes this many.
    unsafe { (core.GetRegisters)(raw.as_mut_ptr()) };
    let mut out = [0; MAX_REGISTERS];
    out.iter_mut().zip(&raw[1..32]).for_each(|(to, from)| *to = *from as u32);
    (out[31], out[32], out[33]) = (raw[34] as u32, raw[33] as u32, raw[32] as u32);
    out
}

/// Before each instruction. What the CPU runs can be old: its instruction cache doesn't notice when memory changes.
/// So a payload is compared with what the CPU would fetch, and not with memory.
extern "C" fn on_exec(pc: u64, _instruction: u32) {
    // SAFETY: `frame` set this to a live console, and nothing else uses its `seen` meanwhile.
    if let Some(Inner { core, seen, .. }) = CURRENT.with(|c| unsafe { c.0.get().as_mut() }) {
        let addr = canonical(core, pc);
        let read = |a: u32| u8::try_from(unsafe { (core.ace_peek)(pc.wrapping_add(a.wrapping_sub(addr).into()), true) }).ok();
        seen.on_exec(addr, || registers(core), read, || true);
    }
}

/// Before each write by the CPU, with the physical address.
extern "C" fn on_write(addr: u32, size: u32) {
    // SAFETY: as above.
    if let Some(Inner { core, seen, .. }) = CURRENT.with(|c| unsafe { c.0.get().as_mut() }) {
        let addr = if addr < 0x2000_0000 { RAM | addr } else { addr };
        if seen.write_watches.iter().any(|w| w.wrapping_sub(addr) < size) {
            seen.record(addr, true, registers(core));
        }
    }
}

impl Inner {
    /// Following every instruction is slow, so do it only when something needs it.
    fn set_callbacks(&self) {
        let write = if self.seen.write_watches.is_empty() { null_mut() } else { self.write };
        let exec = if self.seen.follows() { self.exec } else { null_mut() };
        // SAFETY: the host is active, and both are addresses that it gave us.
        unsafe { (self.core.ace_set_hooks)(exec, write) };
    }

    /// Start the core as BizHawk does.
    fn start(wbx: &'static Waterbox, file: &[u8], game: &Game, seen: Observer) -> Result<Box<Self>> {
        let layout = Layout { sbrk: 2 << 20, sealed: 4 << 10, invisible: 22 << 20, plain: 4 << 10, mmap: 512 << 20 };
        let mut rest = file;
        // SAFETY: `rest` outlives the call, which reads the whole file.
        let host = call(|r| unsafe {
            (wbx.create_host)(&layout, c"ares64_interpreter.wbx".as_ptr(), read_from, (&raw mut rest).cast(), r)
        })? as Host;
        let started = active(wbx, host, || Self::start_core(wbx, host, game, seen));
        if started.is_err() {
            let _ = call(|r| unsafe { (wbx.destroy_host)(host, r) });
        }
        started
    }

    fn start_core(wbx: &'static Waterbox, host: Host, game: &Game, seen: Observer) -> Result<Box<Self>> {
        // SAFETY: the host is active. The types match the core's interface.
        unsafe {
            let find = |name: &CStr| call(|r| (wbx.get_proc_addr)(host, name.as_ptr(), r)).unwrap_or(0) as *mut c_void;
            let core = Core::load(find)?;
            let mut thunks = [null_mut(); 2];
            for (i, function) in [on_exec as *mut c_void, on_write as *mut c_void].into_iter().enumerate() {
                thunks[i] = call(|r| (wbx.get_callback_addr)(host, function, i, r))? as *mut c_void;
            }
            let [exec, write] = thunks;
            let file = |data: &[u8]| (data.as_ptr(), data.len() as u64);
            let none = (null(), 0);
            let files = Files { pif: file(&game.pif), disk_bios: none, rom: file(&game.rom), others: [none; 7] };
            // The core copies the files. It also runs one frame, before the first of the movie.
            ensure!((core.Init)(&files, PORTS.as_ptr(), game.pal, START_TIME), "the core did not start");

            let mut areas = [Area { data: null_mut(), name: null::<c_char>(), size: 0, flags: 0 }; 64];
            (core.GetMemoryAreas)(areas.as_mut_ptr());
            let area = |name: &CStr| areas.iter().find(|a| !a.name.is_null() && CStr::from_ptr(a.name) == name)
                .with_context(|| format!("the core has no {name:?}"));
            ensure!(area(c"RDRAM")?.size == i64::from(RAM_SIZE), "unexpected memory size");
            let bus = area(c"System Bus")?.data;
            let bus = call(|r| (wbx.get_callin_addr)(host, bus, r))?;
            call(|r| (wbx.seal)(host, r))?;
            let start = (core.ace_clock)();
            let inner = Box::new(Self { host, core, exec, write, start, seen, bus: std::mem::transmute::<usize, Bus>(bus) });
            inner.set_callbacks();
            Ok(inner)
        }
    }

    fn load(&self, wbx: &Waterbox, state: &[u8]) -> Result<()> {
        let mut rest = state;
        // SAFETY: `host` is live, and `rest` outlives the call.
        call(|r| unsafe { (wbx.load_state)(self.host, read_from, (&raw mut rest).cast(), r) })?;
        active(wbx, self.host, || self.set_callbacks()); // The state has those of its time.
        Ok(())
    }
}

/// The buttons of a pad as the core takes them. They are in our order for the first pad.
fn core_buttons(ours: u32) -> u32 {
    CORE_BITS.iter().enumerate().filter(|(i, bit)| **bit != NONE && ours >> i & 1 != 0).fold(0, |all, (_, bit)| all | 1 << bit)
}

impl Nintendo64 {
    /// `console` is "N64_US", "N64_JP" or "N64_EU". The core doesn't tell the first two apart.
    pub fn new(rom: &[u8], console: &str) -> Result<Self> {
        ensure!(rom.len() >= 0x1000, "a Nintendo 64 ROM has at least 4 KiB");
        // BizHawk puts the bytes in order before it hashes the game.
        ensure!(!matches!(rom[..4], [0x37, 0x80, ..] | [0x40, 0x12, ..]),
            "the bytes of this ROM are in another order (.v64 or .n64): convert it to .z64, which starts with 80 37");
        // As BizHawk does, from the letter of the game's region.
        let pal = matches!(rom[0x3E], b'D' | b'F' | b'I' | b'P' | b'S' | b'U' | b'X' | b'Y');
        ensure!(pal == (console == "N64_EU"), "this game is for a {} console", if pal { "N64_EU" } else { "N64_US or N64_JP" });
        let folder = setting("ACEKIT_ARES64")?;
        if WATERBOX.get().is_none() {
            let _ = WATERBOX.set((load_host(&folder)?, std::fs::read(format!("{folder}/ares64_interpreter.wbx"))?));
        }
        let (wbx, file) = WATERBOX.get().context("not loaded")?;
        let pif = std::fs::read(format!("{folder}/pif.{}.rom", if pal { "pal" } else { "ntsc" }))?;
        let game = Game { rom: rom.to_vec(), pif, pal };
        let inner = quietly(|| Inner::start(wbx, file, &game, Observer::default())).context("the emulator rejected this ROM")?;
        let specs = if pal { &PAL_SPECS } else { &NTSC_SPECS };
        Ok(Self {
            wbx, game, specs, inner: Some(inner), saved: vec![], cycles: 0, pixels: vec![0; specs.width * specs.height],
            audio: vec![0; MAX_SAMPLES * 2],
        })
    }

    fn inner(&self) -> &Inner {
        self.inner.as_ref().expect("the console is gone")
    }
}

// SAFETY, for all of the below: `host` is live, and active while the core is called.
impl Emulator for Nintendo64 {
    fn specs(&self) -> &'static Specs {
        self.specs
    }
    fn frame(&mut self, buttons: u64) {
        let inner: *mut Inner = &mut **self.inner.as_mut().expect("the console is gone");
        // The second pad has no room for the two bits that aren't buttons.
        let second = (buttons >> 16 & 0x3F | (buttons >> 22 & 0xFF) << 8) as u32;
        let [_, _, _, _, x1, y1, x2, y2] = buttons.to_le_bytes().map(|b| i16::from(b as i8));
        // BizHawk's clock goes by its own idea of the frame rate.
        let rate = if self.game.pal { 50 } else { 60 };
        self.audio.resize(MAX_SAMPLES * 2, 0);
        let mut frame = Frame {
            video: self.pixels.as_mut_ptr(), sound: self.audio.as_mut_ptr(), cycles: 0, width: 0, height: 0, samples: 0,
            lagged: 0, time: START_TIME + i64::from(self.seen().frame / rate),
            buttons: [core_buttons(buttons as u32 & 0xFFFF), core_buttons(second), 0, 0],
            sticks: [[x1, y1], [x2, y2], [0; 2], [0; 2]], reset: buttons & RESET != 0, power: buttons & NTSC.power != 0,
            bob: false, fast_video: false, skip_draw: false,
        };
        CURRENT.with(|c| c.0.set(inner));
        let clock = active(self.wbx, unsafe { (*inner).host }, || unsafe {
            let (advance, clock) = ((*inner).core.FrameAdvance, (*inner).core.ace_clock);
            advance(&mut frame);
            clock() - (*inner).start
        });
        CURRENT.with(|c| c.0.set(null_mut()));
        // Copying a lot from the cartridge can make one frame as long as ten. The core then drops some sound, so put
        // silence there to stay in time.
        let full = ((clock - self.cycles.min(clock)) * u64::from(AUDIO_RATE) / NTSC.clock) as usize;
        let samples = frame.samples.max(0) as usize;
        self.audio.truncate(samples * 2);
        if samples == MAX_SAMPLES {
            self.audio.resize(full.max(samples) * 2, 0);
        }
        debug_assert_eq!((frame.width as usize, frame.height as usize), (self.specs.width, self.specs.height));
        self.cycles = clock;
        self.seen().frame += 1;
    }
    /// The CPU's clock, twice over.
    fn cycles(&self) -> u64 {
        self.cycles
    }
    fn seen(&mut self) -> &mut Observer {
        &mut self.inner.as_mut().expect("the console is gone").seen
    }
    fn update(&mut self) {
        active(self.wbx, self.inner().host, || self.inner().set_callbacks());
    }
    fn canonical(&self, addr: u32) -> u32 {
        active(self.wbx, self.inner().host, || canonical(&self.inner().core, wide(addr)))
    }
    /// As the CPU would load it, so with what its data cache holds.
    fn read(&mut self, addr: u32, out: &mut [u8]) {
        let Inner { host, core, bus, .. } = self.inner();
        let rom = &self.game.rom;
        active(self.wbx, *host, || unsafe {
            for (byte, i) in out.iter_mut().zip(0..) {
                let addr = wide(addr.wrapping_add(i));
                *byte = u8::try_from((core.ace_peek)(addr, false)).unwrap_or_else(|_| {
                    let (physical, mut byte) = ((core.ace_translate)(addr), 0);
                    // The cartridge gives other bytes when the CPU loads only one, so show what whole words have.
                    if let Some(at) = usize::try_from(physical - 0x1000_0000).ok().filter(|at| *at < rom.len()) {
                        byte = rom[at];
                    } else if physical >= 0 {
                        bus(&mut byte, physical as u64, 1, false);
                    }
                    byte
                });
            }
        });
    }
    /// Only changes RAM, and what the data cache holds of it.
    fn write(&mut self, addr: u32, data: &[u8]) {
        let Inner { host, core, .. } = self.inner();
        active(self.wbx, *host, || unsafe {
            for (&byte, i) in data.iter().zip(0..) {
                if let Ok(physical) = u32::try_from((core.ace_translate)(wide(addr.wrapping_add(i)))) {
                    (core.ace_poke)(physical, byte);
                }
            }
        });
    }
    fn registers(&mut self) -> [u32; MAX_REGISTERS] {
        active(self.wbx, self.inner().host, || registers(&self.inner().core))
    }
    fn save_state(&mut self) -> Result<Vec<u8>> {
        let mut state: Vec<u8> = vec![];
        call(|r| unsafe { (self.wbx.save_state)(self.inner().host, write_to, (&raw mut state).cast(), r) })?;
        Ok(state)
    }
    fn load_state(&mut self, state: &State) -> Result<()> {
        self.inner().load(self.wbx, &state.data).context("could not load state")?;
        self.cycles = state.cycles;
        self.seen().frame = state.frames;
        Ok(())
    }
    fn pixels(&self) -> &[u32] {
        &self.pixels
    }
    fn audio(&self) -> &[i16] {
        &self.audio
    }

    // As for the Genesis: a fork shares the console's memory, so the child rebuilds its own.
    fn before_fork(&mut self) -> Result<()> {
        self.saved = self.save_state().context("could not save the console before a fork")?;
        Ok(())
    }
    fn in_child(&mut self) -> Result<()> {
        let old = self.inner.take().context("the console is gone")?;
        call(|r| unsafe { (self.wbx.destroy_host)(old.host, r) })?;
        let (_, file) = WATERBOX.get().context("not loaded")?;
        let inner = quietly(|| Inner::start(self.wbx, file, &self.game, old.seen))?;
        inner.load(self.wbx, &self.saved)?;
        self.inner = Some(inner);
        Ok(())
    }
}

// SAFETY: a console may move between threads, as long as one at a time uses it.
unsafe impl Send for Nintendo64 {}

impl Drop for Nintendo64 {
    fn drop(&mut self) {
        if let Some(inner) = self.inner.take() {
            let _ = call(|r| unsafe { (self.wbx.destroy_host)(inner.host, r) });
        }
    }
}
