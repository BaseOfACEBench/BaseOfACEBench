//! PlayStation: BizHawk's Nymashock core, which is Mednafen, with our patch that reports what the CPU does.
//!
//! It runs inside BizHawk's Waterbox: see waterbox.rs. The core's interface is in BizHawk's NymaCore.cs,
//! LibNymaCore.cs and Nymashock.cs, and in nix/nymashock-hooks.patch.
//!
//! A write watch sees what the CPU writes, but not what hardware copies to memory (DMA), such as data
//! from the disc.

use std::{
    cell::Cell,
    ffi::{CStr, c_char, c_void},
    ptr::{null, null_mut},
    sync::OnceLock,
};

use anyhow::{Context, Result, ensure};

use super::{Current, Emulator, MAX_REGISTERS, Observer, Specs, State, library, setting};
use super::waterbox::{Host, Layout, Waterbox, active, call, load_host, quietly, read_from, write_to};
use crate::disc::{self, Disc, FULL_SECTOR, Toc};

const RAM_SIZE: u32 = 0x20_0000;
/// Fast memory inside the CPU.
const SCRATCHPAD: u32 = 0x1F80_0000;
const SCRATCHPAD_SIZE: u32 = 0x400;
/// 2010-01-01, when BizHawk's clock starts.
pub(super) const START_TIME: i64 = 1_262_304_000;
const KEY_RESET: u64 = 1 << 17;
const KEY_OPEN: u64 = 1 << 19;
const KEY_CLOSE: u64 = 1 << 20;
const FLAG_OPEN: i32 = 8;
const FLAG_CLOSE: i32 = 16;
const COMMAND_RESET: i32 = 1;
pub(super) const COMMAND_POWER: i32 = 2;
/// The biggest picture that the core makes, and one frame's sound at most.
const MAX_PIXELS: usize = 2800 * 576;
pub(super) const MAX_SAMPLES: usize = 22050;

/// The settings that the core asks for, with BizHawk's defaults. See Nymashock.cs and Mednafen's psx.cpp.
const SETTINGS: &[(&CStr, &CStr)] = &[
    (c"psx.bios_jp", c"$J"),
    (c"psx.bios_na", c"$U"),
    (c"psx.bios_eu", c"$E"),
    (c"psx.bios_sanity", c"1"),
    (c"psx.cd_sanity", c"1"),
    (c"psx.correct_aspect", c"1"),
    (c"psx.dbg_exe_cdpath", c""),
    (c"psx.dbg_mask", c"none"),
    (c"psx.h_overscan", c"1"),
    (c"psx.input.analog_mode_ct", c"0"),
    (c"psx.input.analog_mode_ct.compare", c"0x0F09"),
    (c"psx.input.mouse_sensitivity", c"1.00"),
    (c"psx.input.port1.gun_chairs", c"0xFF0000"),
    (c"psx.input.port2.gun_chairs", c"0x00FF00"),
    (c"psx.input.port3.gun_chairs", c"0xFF00FF"),
    (c"psx.input.port4.gun_chairs", c"0xFF8000"),
    (c"psx.input.port5.gun_chairs", c"0xFFFF00"),
    (c"psx.input.port6.gun_chairs", c"0x00FFFF"),
    (c"psx.input.port7.gun_chairs", c"0x0080FF"),
    (c"psx.input.port8.gun_chairs", c"0x8000FF"),
    (c"psx.input.port1.memcard", c"1"),
    (c"psx.input.port2.memcard", c"0"),
    (c"psx.input.port3.memcard", c"0"),
    (c"psx.input.port4.memcard", c"0"),
    (c"psx.input.port5.memcard", c"0"),
    (c"psx.input.port6.memcard", c"0"),
    (c"psx.input.port7.memcard", c"0"),
    (c"psx.input.port8.memcard", c"0"),
    (c"psx.input.pport1.multitap", c"0"),
    (c"psx.input.pport2.multitap", c"0"),
    (c"psx.region_autodetect", c"1"),
    (c"psx.region_default", c"jp"),
    (c"psx.slstart", c"0"),
    (c"psx.slend", c"239"),
    (c"psx.slstartp", c"0"),
    (c"psx.slendp", c"287"),
    (c"psx.spu.resamp_quality", c"5"),
];

/// Mednafen's cores all have these two.
#[repr(C)]
pub(super) struct Frame {
    pub video: *mut u32,
    pub sound: *mut i16,
    pub cycles: i64,
    pub width: i32,
    pub height: i32,
    pub samples: i32,
    pub lagged: i32,
    pub flags: i32,
    pub command: i32,
    pub input: *mut u8,
    pub time: i64,
    pub disc: i32,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct Area {
    pub data: *mut c_void,
    pub name: *const c_char,
    pub size: i64,
    pub flags: i64,
}

library!(Core, "", {
    PreInit: unsafe extern "C" fn(),
    SetInitialTime: unsafe extern "C" fn(i64),
    SetFrontendSettingQuery: unsafe extern "C" fn(*mut c_void),
    SetFrontendFirmwareNotify: unsafe extern "C" fn(*mut c_void),
    SetCDCallbacks: unsafe extern "C" fn(*mut c_void, *mut c_void),
    InitCd: unsafe extern "C" fn(i32) -> bool,
    SetInputDevices: unsafe extern "C" fn(*const *const c_char),
    GetSystemInfo: unsafe extern "C" fn() -> *const i32,
    GetMemoryAreas: unsafe extern "C" fn(*mut Area),
    FrameAdvance: unsafe extern "C" fn(*mut Frame),
    ace_set_hooks: unsafe extern "C" fn(*mut c_void, *mut c_void),
    ace_registers: unsafe extern "C" fn(*mut u32),
});
type Bus = unsafe extern "C" fn(*mut u8, i64, i64, bool);

/// The host library, and the core that it runs.
static WATERBOX: OnceLock<(Waterbox, Vec<u8>)> = OnceLock::new();

/// A console for one part of the world.
pub struct Model {
    name: &'static str,
    /// What the core calls its BIOS. It asks for the one that fits the first disc.
    firmware: &'static CStr,
    specs: Specs,
}

/// Pictures have different widths, so they are scaled to this size.
const NTSC: Specs = Specs {
    width: 700, height: 480, clock: 33_868_800, fps: (125_703_417, 1 << 21), keys: 0x1B_FFFF, power: 1 << 18,
};
const PAL: Specs = Specs { width: 768, height: 576, fps: (419_432_765, 1 << 23), ..NTSC };
static MODELS: [Model; 3] = [
    Model { name: "PSX_US", firmware: c"FIRMWARE:$U", specs: NTSC },
    Model { name: "PSX_JP", firmware: c"FIRMWARE:$J", specs: NTSC },
    Model { name: "PSX_EU", firmware: c"FIRMWARE:$E", specs: PAL },
];

/// Registers are r1-r31, pc, hi and lo.
pub struct PlayStation {
    wbx: &'static Waterbox,
    files: Box<Files>,
    /// Taken only while the console is rebuilt.
    inner: Option<Box<Inner>>,
    /// What the child of a fork starts from.
    saved: Vec<u8>,
    cycles: u64,
    raw: Vec<u32>,
    pixels: Vec<u32>,
    audio: Vec<i16>,
}

/// What the core reads through callbacks.
struct Files {
    model: &'static Model,
    discs: Vec<Disc>,
    bios: Vec<u8>,
    host: Cell<Host>,
    /// Why the console can't start.
    problem: Cell<Option<String>>,
}

struct Inner {
    host: Host,
    core: Core,
    exec: *mut c_void,
    write: *mut c_void,
    bus: Bus,
    /// Only readable while the host is active.
    ram: *const u8,
    scratchpad: *mut u8,
    seen: Observer,
}

thread_local! {
    static CURRENT: Current<Inner> = const { Current::none() };
    static FILES: Current<Files> = const { Current::none() };
}

/// Main memory is 2 MiB, repeated 4 times, in three places. Name it as 0x80000000-0x801FFFFF,
/// and the BIOS as 0xBFC00000-0xBFC7FFFF.
fn canonical(addr: u32) -> u32 {
    let physical = addr & 0x1FFF_FFFF;
    match addr >> 29 {
        0 | 4 | 5 if physical < 4 * RAM_SIZE => 0x8000_0000 | (physical % RAM_SIZE),
        0 | 4 | 5 if physical >= 0x1FC0_0000 => 0xA000_0000 | physical,
        0 | 4 | 5 => physical,
        _ => addr,
    }
}

fn registers(core: &Core) -> [u32; MAX_REGISTERS] {
    let mut raw = [0; 38]; // r0-r31, pc, lo, hi, sr, cause, epc.
    // SAFETY: the host is active, and the core writes this many.
    unsafe { (core.ace_registers)(raw.as_mut_ptr()) };
    let mut out = [0; MAX_REGISTERS];
    out[..32].copy_from_slice(&raw[1..33]);
    (out[32], out[33]) = (raw[34], raw[33]);
    out
}

/// Before each instruction, with what the CPU fetched. That can be old: its instruction cache doesn't
/// notice when memory changes.
extern "C" fn on_exec(pc: u32, instruction: u32) {
    // SAFETY: `frame` set this to a live console, and nothing else uses its `seen` meanwhile.
    if let Some(Inner { core, ram, seen, .. }) = CURRENT.with(|c| unsafe { c.0.get().as_mut() }) {
        let read = |a: u32| Some(a).filter(|a| a.wrapping_sub(0x8000_0000) < RAM_SIZE)
            .map(|a| unsafe { *ram.add((a % RAM_SIZE) as usize) });
        let fresh = || {
            let word = [0, 1, 2, 3].map(|i| read(canonical(pc).wrapping_add(i)).unwrap_or(0));
            u32::from_le_bytes(word) == instruction
        };
        seen.on_exec(canonical(pc), || registers(core), read, fresh);
    }
}

/// Before each write by the CPU.
extern "C" fn on_write(addr: u32, size: u32) {
    // SAFETY: as above.
    if let Some(Inner { core, seen, .. }) = CURRENT.with(|c| unsafe { c.0.get().as_mut() }) {
        let addr = canonical(addr);
        if seen.write_watches.iter().any(|w| w.wrapping_sub(addr) < size) {
            seen.record(addr, true, registers(core));
        }
    }
}

/// Use the files of the console that is running.
fn files(work: impl FnOnce(&Files)) {
    // SAFETY: whoever calls the core sets this to live files.
    if let Some(files) = FILES.with(|f| unsafe { f.0.get().as_ref() }) {
        work(files);
    }
}

extern "C" fn on_setting(name: *const c_char, out: *mut u8) {
    // SAFETY: the core gives a name that ends with a zero, and a buffer of 256 bytes.
    unsafe {
        out.write_bytes(0, 256);
        let name = CStr::from_ptr(name);
        match SETTINGS.iter().find(|(n, _)| *n == name) {
            Some((_, value)) => out.copy_from_nonoverlapping(value.as_ptr().cast(), value.count_bytes()),
            None => files(|f| f.problem.set(Some(format!("the core asked for an unknown setting: {name:?}")))),
        }
    }
}

extern "C" fn on_toc(disc: i32, out: *mut Toc) {
    files(|f| {
        if let Some(disc) = f.discs.get(disc as usize) {
            // SAFETY: the core gives a buffer for this.
            unsafe { out.write(disc.toc()) };
        }
    });
}

extern "C" fn on_sector(disc: i32, lba: i32, out: *mut u8) {
    files(|f| {
        if let Some(disc) = f.discs.get(disc as usize) {
            // SAFETY: the core gives a buffer of this size.
            unsafe { out.copy_from_nonoverlapping(disc.read(lba).as_ptr(), FULL_SECTOR) };
        }
    });
}

/// The core is about to open a BIOS file. Which one depends on the disc's region.
extern "C" fn on_firmware(name: *const c_char) {
    files(|f| {
        // SAFETY: the core gives a name that ends with a zero. The host is live, and reads the whole file.
        let mounted = unsafe {
            let wanted = CStr::from_ptr(name);
            let mut rest = if wanted == f.model.firmware { &f.bios[..] } else {
                let right = MODELS.iter().find(|m| m.firmware == wanted).map_or("other", |m| m.name);
                f.problem.set(Some(format!("this disc is for a {right} console")));
                &[]
            };
            let (wbx, _) = WATERBOX.get().expect("a console is starting");
            call(|r| (wbx.mount_file)(f.host.get(), name, read_from, (&raw mut rest).cast(), 0, r))
        };
        if let Err(e) = mounted {
            f.problem.set(Some(e.to_string()));
        }
    });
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
    fn start(wbx: &'static Waterbox, file: &[u8], files: &mut Files, seen: Observer) -> Result<Box<Self>> {
        let layout = Layout { sbrk: 16 << 20, sealed: 48 << 20, invisible: 48 << 20, plain: 48 << 20, mmap: 48 << 20 };
        let mut rest = file;
        // SAFETY: `rest` outlives the call, which reads the whole file.
        let host = call(|r| unsafe {
            (wbx.create_host)(&layout, c"shock.wbx".as_ptr(), read_from, (&raw mut rest).cast(), r)
        })? as Host;
        files.host.set(host);
        FILES.with(|f| f.0.set(files));
        let started = active(wbx, host, || Self::start_core(wbx, host, files, seen));
        FILES.with(|f| f.0.set(null_mut()));
        if started.is_err() {
            let _ = call(|r| unsafe { (wbx.destroy_host)(host, r) });
        }
        started
    }

    fn start_core(wbx: &'static Waterbox, host: Host, files: &Files, seen: Observer) -> Result<Box<Self>> {
        // SAFETY: the host is active. The types match the core's interface.
        unsafe {
            let find = |name: &CStr| call(|r| (wbx.get_proc_addr)(host, name.as_ptr(), r)).unwrap_or(0) as *mut c_void;
            let core = Core::load(find)?;
            let functions = [on_setting as *mut c_void, on_toc as *mut c_void, on_sector as *mut c_void,
                on_firmware as *mut c_void, on_exec as *mut c_void, on_write as *mut c_void];
            let mut thunks = [null_mut(); 6];
            for (i, function) in functions.into_iter().enumerate() {
                thunks[i] = call(|r| (wbx.get_callback_addr)(host, function, i, r))? as *mut c_void;
            }
            let [setting, toc, sector, firmware, exec, write] = thunks;
            (core.PreInit)();
            (core.SetFrontendFirmwareNotify)(firmware);
            (core.SetFrontendSettingQuery)(setting);
            (core.SetInitialTime)(START_TIME);
            (core.SetCDCallbacks)(toc, sector);
            let ok = (core.InitCd)(files.discs.len() as i32);
            if let Some(problem) = files.problem.take() {
                anyhow::bail!(problem);
            }
            ensure!(ok, "the core did not start");
            call(|r| (wbx.unmount_file)(host, files.model.firmware.as_ptr(), None, null_mut(), r))?;
            (core.SetFrontendFirmwareNotify)(null_mut());

            // One DualShock, and a blank memory card in the same port.
            let none = c"none".as_ptr();
            (core.SetInputDevices)([c"dualshock".as_ptr(), none, none, none, none, none, none, none, null()].as_ptr());
            let fps = files.model.specs.fps;
            let rate = *(core.GetSystemInfo)().add(6); // Its seventh number.
            ensure!(rate as u64 * fps.1 as u64 == (fps.0 as u64) << 24, "unexpected frame rate: {rate}");
            let mut areas = [Area { data: null_mut(), name: null(), size: 0, flags: 0 }; 64];
            (core.GetMemoryAreas)(areas.as_mut_ptr());
            let area = |name: &CStr| areas.iter().find(|a| !a.name.is_null() && CStr::from_ptr(a.name) == name)
                .with_context(|| format!("the core has no {name:?}"));
            let ram = area(c"MainRAM")?;
            ensure!(ram.size == i64::from(RAM_SIZE), "unexpected memory size");
            let scratchpad = area(c"DCache")?;
            ensure!(scratchpad.size == i64::from(SCRATCHPAD_SIZE), "unexpected scratchpad size");
            let bus = call(|r| (wbx.get_callin_addr)(host, area(c"System Bus").map_or(null_mut(), |a| a.data), r))?;
            call(|r| (wbx.seal)(host, r))?;
            let inner = Box::new(Self {
                host, core, exec, write, ram: ram.data.cast(), scratchpad: scratchpad.data.cast(), seen,
                bus: std::mem::transmute::<usize, Bus>(bus),
            });
            inner.set_callbacks();
            Ok(inner)
        }
    }

    /// Read or write a byte without side effects, while the host is active.
    fn poke(&self, addr: u32, byte: &mut u8, write: bool) {
        // The core's function for this knows only physical addresses, and not the scratchpad.
        let addr = if addr < 0xC000_0000 { addr & 0x1FFF_FFFF } else { addr };
        let offset = addr.wrapping_sub(SCRATCHPAD);
        // SAFETY: `scratchpad` has this size, and the core ignores addresses that aren't memory.
        unsafe {
            if offset >= SCRATCHPAD_SIZE {
                (self.bus)(byte, addr.into(), 1, write);
            } else if write {
                *self.scratchpad.add(offset as usize) = *byte;
            } else {
                *byte = *self.scratchpad.add(offset as usize);
            }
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

impl PlayStation {
    /// `console` is a name in `MODELS`. See disc.rs for what `rom` can be.
    pub fn new(console: &str, rom: &[u8], bios: &[u8]) -> Result<Self> {
        let model = MODELS.iter().find(|m| m.name == console).context("unknown console")?;
        if WATERBOX.get().is_none() {
            let folder = setting("ACEKIT_NYMASHOCK")?;
            let _ = WATERBOX.set((load_host(&folder)?, std::fs::read(format!("{folder}/shock.wbx"))?));
        }
        let (wbx, file) = WATERBOX.get().context("not loaded")?;
        let mut files = Box::new(Files {
            model, discs: disc::open(rom, disc::Kind::PlayStation)?, bios: bios.to_vec(), host: Cell::new(null_mut()), problem: Cell::new(None),
        });
        let inner = quietly(|| Inner::start(wbx, file, &mut files, Observer::default()))
            .context("the emulator rejected this disc or BIOS")?;
        Ok(Self {
            wbx, files, inner: Some(inner), saved: vec![], cycles: 0,
            raw: vec![0; MAX_PIXELS], pixels: vec![0; model.specs.width * model.specs.height], audio: vec![0; MAX_SAMPLES * 2],
        })
    }

    fn inner(&self) -> &Inner {
        self.inner.as_ref().expect("the console is gone")
    }

    /// Stretch the picture to the size that all have here.
    fn show(&mut self, width: usize, height: usize) {
        if width == 0 || height == 0 || width * height > self.raw.len() {
            return self.pixels.fill(0);
        }
        let specs = &self.files.model.specs;
        for (y, row) in self.pixels.chunks_exact_mut(specs.width).enumerate() {
            let from = &self.raw[y * height / specs.height * width..][..width];
            for (x, pixel) in row.iter_mut().enumerate() {
                *pixel = from[x * width / specs.width];
            }
        }
    }
}

// SAFETY, for all of the below: `host` is live, and active while the core is called.
impl Emulator for PlayStation {
    fn specs(&self) -> &'static Specs {
        &self.files.model.specs
    }
    fn frame(&mut self, buttons: u64) {
        let inner: *mut Inner = &mut **self.inner.as_mut().expect("the console is gone");
        let mut input = [0u8; 256];
        // Our bits are in the core's own order: 16 buttons, then Analog. The sticks are the
        // last 4 bytes, as the distance from the middle, and the core reads 16 bits for each.
        input[..3].copy_from_slice(&(buttons & (KEY_RESET - 1)).to_le_bytes()[..3]);
        for axis in 0..4 {
            input[4 + axis * 2] = buttons.to_le_bytes()[4 + axis] ^ 0x80;
        }
        let command = match buttons {
            _ if buttons & NTSC.power != 0 => COMMAND_POWER,
            _ if buttons & KEY_RESET != 0 => COMMAND_RESET,
            _ => 0,
        };
        let flags = if buttons & KEY_OPEN != 0 { FLAG_OPEN } else { 0 } | if buttons & KEY_CLOSE != 0 { FLAG_CLOSE } else { 0 };
        // The disc that Close Tray puts in, or -1 for none. The core doesn't check it.
        let disc = i32::from(buttons.to_le_bytes()[3] as i8).clamp(-1, self.files.discs.len() as i32 - 1);
        self.audio.resize(MAX_SAMPLES * 2, 0);
        let mut frame = Frame {
            video: self.raw.as_mut_ptr(), sound: self.audio.as_mut_ptr(), cycles: 0, width: 0, height: 0, samples: 0,
            lagged: 0, flags, command, input: input.as_mut_ptr(), time: START_TIME, disc,
        };
        CURRENT.with(|c| c.0.set(inner));
        FILES.with(|f| f.0.set(&mut *self.files));
        active(self.wbx, unsafe { (*inner).host }, || unsafe {
            let advance = (*inner).core.FrameAdvance;
            advance(&mut frame);
        });
        FILES.with(|f| f.0.set(null_mut()));
        CURRENT.with(|c| c.0.set(null_mut()));
        self.audio.truncate(frame.samples.max(0) as usize * 2);
        self.show(frame.width.max(0) as usize, frame.height.max(0) as usize);
        self.cycles += frame.cycles.max(0) as u64;
        self.seen().frame += 1;
    }
    /// In CPU clocks.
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
        canonical(addr)
    }
    fn read(&mut self, addr: u32, out: &mut [u8]) {
        active(self.wbx, self.inner().host, || {
            for (byte, i) in out.iter_mut().zip(0..) {
                self.inner().poke(addr.wrapping_add(i), byte, false);
            }
        });
    }
    fn write(&mut self, addr: u32, data: &[u8]) {
        active(self.wbx, self.inner().host, || {
            for (&byte, i) in data.iter().zip(0..) {
                self.inner().poke(addr.wrapping_add(i), &mut { byte }, true);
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
        let inner = quietly(|| Inner::start(self.wbx, file, &mut self.files, old.seen))?;
        inner.load(self.wbx, &self.saved)?;
        self.inner = Some(inner);
        Ok(())
    }
}

// SAFETY: a console may move between threads, as long as one at a time uses it.
unsafe impl Send for PlayStation {}

impl Drop for PlayStation {
    fn drop(&mut self) {
        if let Some(inner) = self.inner.take() {
            let _ = call(|r| unsafe { (self.wbx.destroy_host)(inner.host, r) });
        }
    }
}
