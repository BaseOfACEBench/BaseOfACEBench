//! PC Engine, TurboGrafx-16 and SuperGrafx: BizHawk's TurboNyma core, which is Mednafen, with our patch that
//! reports what the CPU does.
//!
//! It runs inside BizHawk's Waterbox: see waterbox.rs. The core's interface is in BizHawk's NymaCore.cs,
//! LibNymaCore.cs and TurboNyma.cs, and in nix/turbonyma-hooks.patch.
//!
//! Addresses are the CPU's own, with 16 bits. What is there depends on its 8 page registers.

use std::{
    cell::Cell,
    ffi::{CStr, c_char, c_void},
    ptr::{null, null_mut},
    sync::OnceLock,
};

use anyhow::{Context, Result, ensure};
use md5::{Digest, Md5};

use super::{Current, Emulator, MAX_REGISTERS, Observer, Specs, State, library, setting};
use super::psx::{Area, COMMAND_POWER, Frame, MAX_SAMPLES, START_TIME};
use super::waterbox::{Host, Layout, Waterbox, active, call, load_host, quietly, read_from, write_to};

/// Buttons of one pad, and how many there are.
const PAD: u32 = 8;
const PADS: u32 = 5;
const POWER: u64 = 1 << (PAD * PADS);
/// Makes the core stretch every line to the same width.
const FLAG_CONSTANT_SIZE: i32 = 4;
/// What the core then draws, of which this keeps every second pixel, and shows every line twice.
const RAW_WIDTH: usize = 1024;
const RAW_HEIGHT: usize = 232;

/// The settings that the core asks for, with BizHawk's defaults, except for save memory: see `on_setting`.
/// See also TurboNyma.cs and Mednafen's pce.cpp.
const SETTINGS: &[(&CStr, &CStr)] = &[
    (c"pce.input.multitap", c"1"),
    (c"pce.slstart", c"4"),
    (c"pce.slend", c"235"),
    (c"pce.h_overscan", c"0"),
    (c"pce.mouse_sensitivity", c"0.50"),
    (c"pce.disable_softreset", c"0"),
    (c"pce.disable_bram_cd", c"0"),
    (c"pce.forcesgx", c"0"),
    (c"pce.arcadecard", c"1"),
    (c"pce.nospritelimit", c"0"),
    (c"pce.psgrevision", c"match"),
    (c"pce.cdpsgvolume", c"100"),
    (c"pce.cddavolume", c"100"),
    (c"pce.adpcmvolume", c"100"),
    (c"pce.adpcmextraprec", c"0"),
    (c"pce.resamp_quality", c"3"),
    (c"pce.resamp_rate_error", c"0.0000009"),
    (c"pce.vramsize", c"32768"),
];

#[repr(C)]
struct Game {
    base: *const c_char,
    extension: *const c_char,
    full: *const c_char,
}

library!(Core, "", {
    PreInit: unsafe extern "C" fn(),
    SetInitialTime: unsafe extern "C" fn(i64),
    SetFrontendSettingQuery: unsafe extern "C" fn(*mut c_void),
    InitRom: unsafe extern "C" fn(*const Game) -> bool,
    SetInputDevices: unsafe extern "C" fn(*const *const c_char),
    GetSystemInfo: unsafe extern "C" fn() -> *const i32,
    GetMemoryAreas: unsafe extern "C" fn(*mut Area),
    FrameAdvance: unsafe extern "C" fn(*mut Frame),
    ace_set_hooks: unsafe extern "C" fn(*mut c_void, *mut c_void),
    ace_registers: unsafe extern "C" fn(*mut u32),
    ace_peek: unsafe extern "C" fn(u32) -> u32,
});
type Bus = unsafe extern "C" fn(*mut u8, i64, i64, bool);

/// The host library, and the core that it runs.
static WATERBOX: OnceLock<(Waterbox, Vec<u8>)> = OnceLock::new();

static SPECS: Specs = Specs {
    width: RAW_WIDTH / 2, height: RAW_HEIGHT * 2, clock: 21_477_273, fps: (1_003_715_493, 1 << 24), keys: POWER - 1, power: POWER,
};

/// Registers are pc, a, x, y, s, p, and the 8 pages.
pub struct PcEngine {
    wbx: &'static Waterbox,
    game: Box<Rom>,
    /// Taken only while the console is rebuilt.
    inner: Option<Box<Inner>>,
    /// What the child of a fork starts from.
    saved: Vec<u8>,
    cycles: u64,
    raw: Vec<u32>,
    pixels: Vec<u32>,
    audio: Vec<i16>,
}

struct Rom {
    data: Vec<u8>,
    supergrafx: bool,
    save_memory: bool,
    /// Why the console can't start.
    problem: Cell<Option<String>>,
}

struct Inner {
    host: Host,
    core: Core,
    exec: *mut c_void,
    write: *mut c_void,
    bus: Bus,
    seen: Observer,
}

thread_local! {
    static CURRENT: Current<Inner> = const { Current::none() };
    static GAME: Current<Rom> = const { Current::none() };
}

fn registers(core: &Core) -> [u32; MAX_REGISTERS] {
    let mut out = [0; MAX_REGISTERS];
    // SAFETY: the host is active, and the core writes 14.
    unsafe { (core.ace_registers)(out.as_mut_ptr()) };
    out
}

/// Before each instruction.
extern "C" fn on_exec(pc: u32) {
    // SAFETY: `frame` set this to a live console, and nothing else uses its `seen` meanwhile.
    if let Some(Inner { core, seen, .. }) = CURRENT.with(|c| unsafe { c.0.get().as_mut() }) {
        let read = |a: u32| (a < 0x1_0000).then(|| unsafe { (core.ace_peek)(a) as u8 });
        seen.on_exec(pc, || registers(core), read, || true);
    }
}

/// Before each write by the CPU.
extern "C" fn on_write(addr: u32) {
    // SAFETY: as above.
    if let Some(Inner { core, seen, .. }) = CURRENT.with(|c| unsafe { c.0.get().as_mut() })
        && seen.write_watches.contains(&addr) {
        let mut registers = registers(core);
        registers[0] = seen.last_executed(); // The core has already moved on.
        seen.record(addr, true, registers);
    }
}

extern "C" fn on_setting(name: *const c_char, out: *mut u8) {
    // SAFETY: the core gives a name that ends with a zero, and a buffer of 256 bytes. Whoever calls the core
    // sets GAME to a live one.
    unsafe {
        out.write_bytes(0, 256);
        let name = CStr::from_ptr(name);
        let Some(game) = GAME.with(|g| g.0.get().as_ref()) else { return };
        let value = match SETTINGS.iter().find(|(n, _)| *n == name) {
            Some((_, value)) => *value,
            None if name == c"pce.disable_bram_hucard" => if game.save_memory { c"0" } else { c"1" },
            None => return game.problem.set(Some(format!("the core asked for an unknown setting: {name:?}"))),
        };
        out.copy_from_nonoverlapping(value.as_ptr().cast(), value.count_bytes());
    }
}

impl Inner {
    /// Following every instruction is slow, so do it only when something needs it. A write's hit names the
    /// last instruction.
    fn set_callbacks(&self) {
        let write = if self.seen.write_watches.is_empty() { null_mut() } else { self.write };
        let exec = if self.seen.follows() || !write.is_null() { self.exec } else { null_mut() };
        // SAFETY: the host is active, and both are addresses that it gave us.
        unsafe { (self.core.ace_set_hooks)(exec, write) };
    }

    /// Start the core as BizHawk does.
    fn start(wbx: &'static Waterbox, file: &[u8], game: &mut Rom, seen: Observer) -> Result<Box<Self>> {
        let layout = Layout { sbrk: 16 << 20, sealed: 48 << 20, invisible: 48 << 20, plain: 48 << 20, mmap: 48 << 20 };
        let mut rest = file;
        // SAFETY: `rest` outlives the call, which reads the whole file.
        let host = call(|r| unsafe {
            (wbx.create_host)(&layout, c"turbo.wbx".as_ptr(), read_from, (&raw mut rest).cast(), r)
        })? as Host;
        GAME.with(|g| g.0.set(game));
        let started = active(wbx, host, || Self::start_core(wbx, host, game, seen));
        GAME.with(|g| g.0.set(null_mut()));
        if started.is_err() {
            let _ = call(|r| unsafe { (wbx.destroy_host)(host, r) });
        }
        started
    }

    fn start_core(wbx: &'static Waterbox, host: Host, game: &Rom, seen: Observer) -> Result<Box<Self>> {
        // SAFETY: the host is active. The types match the core's interface.
        unsafe {
            let find = |name: &CStr| call(|r| (wbx.get_proc_addr)(host, name.as_ptr(), r)).unwrap_or(0) as *mut c_void;
            let core = Core::load(find)?;
            let mut thunks = [null_mut(); 3];
            for (i, function) in [on_setting as *mut c_void, on_exec as *mut c_void, on_write as *mut c_void].into_iter().enumerate() {
                thunks[i] = call(|r| (wbx.get_callback_addr)(host, function, i, r))? as *mut c_void;
            }
            let [setting, exec, write] = thunks;
            (core.PreInit)();
            (core.SetFrontendSettingQuery)(setting);
            (core.SetInitialTime)(START_TIME);
            // The file name's extension decides whether the console is a SuperGrafx.
            let (extension, name) = if game.supergrafx { (c"sgx", c"game.sgx") } else { (c"pce", c"game.pce") };
            let mut rest = &game.data[..];
            call(|r| (wbx.mount_file)(host, name.as_ptr(), read_from, (&raw mut rest).cast(), 0, r))?;
            let ok = (core.InitRom)(&Game { base: c"game".as_ptr(), extension: extension.as_ptr(), full: name.as_ptr() });
            if let Some(problem) = game.problem.take() {
                anyhow::bail!(problem);
            }
            ensure!(ok, "the core did not start");
            call(|r| (wbx.unmount_file)(host, name.as_ptr(), None, null_mut(), r))?;

            let pad = c"gamepad".as_ptr();
            (core.SetInputDevices)([pad, pad, pad, pad, pad, null()].as_ptr());
            let rate = *(core.GetSystemInfo)().add(6); // Its seventh number.
            ensure!(rate as u32 == SPECS.fps.0, "unexpected frame rate: {rate}");
            let mut areas = [Area { data: null_mut(), name: null(), size: 0, flags: 0 }; 64];
            (core.GetMemoryAreas)(areas.as_mut_ptr());
            let area = |name: &CStr| areas.iter().find(|a| !a.name.is_null() && CStr::from_ptr(a.name) == name)
                .with_context(|| format!("the core has no {name:?}"));
            // The core knows some SuperGrafx games by their checksum.
            let supergrafx = area(c"Main Memory")?.size == 0x8000;
            ensure!(supergrafx == game.supergrafx, "this game is for a SuperGrafx (SGX)");
            let bus = call(|r| (wbx.get_callin_addr)(host, area(c"System Bus").map_or(null_mut(), |a| a.data), r))?;
            call(|r| (wbx.seal)(host, r))?;
            let inner = Box::new(Self { host, core, exec, write, seen, bus: std::mem::transmute::<usize, Bus>(bus) });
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

impl PcEngine {
    /// `console` is "PCE" or "TG16", which the core doesn't tell apart, or "SGX".
    pub fn new(rom: &[u8], console: &str) -> Result<Self> {
        ensure!(rom.len() >= 0x2000, "a HuCard has at least 8 KiB");
        // BizHawk removes it before it hashes the game.
        ensure!(rom.len() % 1024 != 512, "this ROM has an extra 512 bytes at the start, from the device that copied it: remove them");
        let folder = setting("ACEKIT_TURBONYMA")?;
        if WATERBOX.get().is_none() {
            let _ = WATERBOX.set((load_host(&folder)?, std::fs::read(format!("{folder}/turbo.wbx"))?));
        }
        let (wbx, file) = WATERBOX.get().context("not loaded")?;
        let hash = format!("{:X}", Md5::digest(rom));
        let save_memory = std::fs::read_to_string(format!("{folder}/save-memory.txt"))?.lines().any(|known| known == hash);
        let mut game = Box::new(Rom { data: rom.to_vec(), supergrafx: console == "SGX", save_memory, problem: Cell::new(None) });
        let inner = quietly(|| Inner::start(wbx, file, &mut game, Observer::default())).context("the emulator rejected this ROM")?;
        Ok(Self {
            wbx, game, inner: Some(inner), saved: vec![], cycles: 0, raw: vec![0; RAW_WIDTH * RAW_HEIGHT],
            pixels: vec![0; SPECS.width * SPECS.height], audio: vec![0; MAX_SAMPLES * 2],
        })
    }

    fn inner(&self) -> &Inner {
        self.inner.as_ref().expect("the console is gone")
    }
}

// SAFETY, for all of the below: `host` is live, and active while the core is called.
impl Emulator for PcEngine {
    fn specs(&self) -> &'static Specs {
        &SPECS
    }
    fn frame(&mut self, buttons: u64) {
        let inner: *mut Inner = &mut **self.inner.as_mut().expect("the console is gone");
        let mut input = [0u8; 256];
        // Our bits are in the core's own order. Its second byte is for pads with more buttons.
        for (port, &pad) in buttons.to_le_bytes()[..PADS as usize].iter().enumerate() {
            input[port * 2] = pad;
        }
        self.audio.resize(MAX_SAMPLES * 2, 0);
        let mut frame = Frame {
            video: self.raw.as_mut_ptr(), sound: self.audio.as_mut_ptr(), cycles: 0, width: 0, height: 0, samples: 0,
            lagged: 0, flags: FLAG_CONSTANT_SIZE, command: if buttons & POWER != 0 { COMMAND_POWER } else { 0 },
            input: input.as_mut_ptr(), time: START_TIME, disc: 0,
        };
        CURRENT.with(|c| c.0.set(inner));
        GAME.with(|g| g.0.set(&mut *self.game));
        active(self.wbx, unsafe { (*inner).host }, || unsafe {
            let advance = (*inner).core.FrameAdvance;
            advance(&mut frame);
        });
        GAME.with(|g| g.0.set(null_mut()));
        CURRENT.with(|c| c.0.set(null_mut()));
        self.audio.truncate(frame.samples.max(0) as usize * 2);
        debug_assert_eq!((frame.width as usize, frame.height as usize), (RAW_WIDTH, RAW_HEIGHT));
        for (two, line) in self.pixels.chunks_exact_mut(SPECS.width * 2).zip(self.raw.as_chunks::<RAW_WIDTH>().0) {
            let (first, second) = two.split_at_mut(SPECS.width);
            first.iter_mut().zip(line.iter().step_by(2)).for_each(|(to, from)| *to = *from);
            second.copy_from_slice(first);
        }
        self.cycles += frame.cycles.max(0) as u64;
        self.seen().frame += 1;
    }
    /// In master clocks, of which the CPU gets a third when it is fast.
    fn cycles(&self) -> u64 {
        self.cycles
    }
    fn seen(&mut self) -> &mut Observer {
        &mut self.inner.as_mut().expect("the console is gone").seen
    }
    fn update(&mut self) {
        active(self.wbx, self.inner().host, || self.inner().set_callbacks());
    }
    fn read(&mut self, addr: u32, out: &mut [u8]) {
        active(self.wbx, self.inner().host, || {
            for (byte, i) in out.iter_mut().zip(0..) {
                *byte = unsafe { (self.inner().core.ace_peek)(addr.wrapping_add(i) & 0xFFFF) } as u8;
            }
        });
    }
    fn write(&mut self, addr: u32, data: &[u8]) {
        active(self.wbx, self.inner().host, || {
            for (&byte, i) in data.iter().zip(0..) {
                unsafe { (self.inner().bus)(&mut { byte }, (addr.wrapping_add(i) & 0xFFFF).into(), 1, true) };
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
        let inner = quietly(|| Inner::start(self.wbx, file, &mut self.game, old.seen))?;
        inner.load(self.wbx, &self.saved)?;
        self.inner = Some(inner);
        Ok(())
    }
}

// SAFETY: a console may move between threads, as long as one at a time uses it.
unsafe impl Send for PcEngine {}

impl Drop for PcEngine {
    fn drop(&mut self) {
        if let Some(inner) = self.inner.take() {
            let _ = call(|r| unsafe { (self.wbx.destroy_host)(inner.host, r) });
        }
    }
}
