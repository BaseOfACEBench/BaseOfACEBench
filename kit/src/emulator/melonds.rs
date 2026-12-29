//! Nintendo DS: the melonDS core that ships with BizHawk.
//!
//! It runs inside BizHawk's Waterbox: see waterbox.rs. The core's interface is in BizHawk's MelonDS.cs,
//! LibMelonDS.cs and WaterboxCore.cs.
//!
//! The console has two processors, and the core's callbacks don't say which one they are about. But the
//! program counter of the one that is running is always 4 (Thumb) or 8 (ARM) past its instruction.

use std::{ffi::{CStr, c_char, c_void}, ptr::{null, null_mut}, sync::OnceLock};

use anyhow::{Context, Result, ensure};

use crate::bk2::{Bios, Console, DS_ARM7_BIOS, crc32};

use super::{Current, Emulator, MAX_REGISTERS, Observer, Specs, State, library, setting};
use super::waterbox::{Host, Layout, Waterbox, active, call, load_host, quietly, read_from, write_to};

/// Set in addresses in the trace that the ARM7 executed, and in addresses to read as the ARM7 sees them.
const ARM7: u32 = 1 << 30;
const TOUCH: u32 = 1 << 12;
const SCREEN: usize = 256 * 192;
const MAX_SAMPLES: usize = 4096;
const MIB: usize = 1 << 20;

pub static SPECS: Specs = Specs {
    width: 256, height: 384, clock: 33_513_982, fps: (33_513_982, 560_190), keys: 0xFFFF_7FFF, power: 1 << 15,
};

#[repr(C)]
struct File {
    data: *const u8,
    length: u32,
}
const NO_FILE: File = File { data: null(), length: 0 };

#[repr(C)]
struct Settings {
    rom: File,
    gba_rom: File,
    /// ARM9 and ARM7 BIOS and firmware. The core has replacements.
    system: [File; 3],
    dsi: [File; 4],
    /// The last file is not a `File`, because the flags follow without a gap.
    dsi_title: *const u8,
    dsi_title_length: u32,
    is_dsi: bool,
    clear_nand: bool,
    skip_firmware: bool,
    full_dsi_boot: bool,
    dldi: bool,
    dsi_sd_card: bool,
    dsi_dsp_hle: bool,
    jit: bool,
    jit_block_size: u32,
    jit_literals: bool,
    jit_branches: bool,
    audio_bits: i32,
    audio_interpolation: i32,
    renderer: i32,
    threaded: bool,
    scale: i32,
    better_polygons: bool,
    fine_coordinates: bool,
    /// Year (of the century), month, day, hour, minute, second.
    start: [i32; 6],
    firmware: Firmware,
}
const _: () = {
    // As the core's compiler lays them out.
    assert!(std::mem::offset_of!(Settings, is_dsi) == 156 && std::mem::offset_of!(Settings, jit_block_size) == 164);
    assert!(std::mem::offset_of!(Settings, start) == 196 && std::mem::offset_of!(Settings, firmware) == 220);
    assert!(size_of::<Firmware>() == 108 && std::mem::offset_of!(Frame, keys) == 48 && size_of::<Frame>() == 64);
};

#[repr(C)]
struct Firmware {
    set: bool,
    name_length: i32,
    name: [u16; 10],
    language: i32,
    birth_month: i32,
    birth_day: i32,
    color: i32,
    message_length: i32,
    message: [u16; 26],
    mac: [u8; 6],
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
    console: *mut c_void,
    keys: u32,
    touch: [u8; 2],
    microphone: u8,
    light: u8,
    alternative_lag: bool,
    touch_interpolation: bool,
}
#[repr(C)]
#[derive(Clone, Copy)]
struct Area {
    data: *mut c_void,
    name: *const c_char,
    size: i64,
    flags: i64,
}

type OnMemory = *mut c_void;
/// Read or write bytes as one processor does: buffer, address, count.
type Bus = unsafe extern "C" fn(*mut u8, i64, i64);

library!(Core, "", {
    CreateConsole: unsafe extern "C" fn(*const Settings, *mut c_char) -> *mut c_void,
    ResetConsole: unsafe extern "C" fn(*mut c_void, bool, u64),
    FrameAdvance: unsafe extern "C" fn(*mut Frame),
    GetMemoryAreas: unsafe extern "C" fn(*mut Area),
    GetRegs: unsafe extern "C" fn(*mut c_void, *mut u32),
    SetMemoryCallback: unsafe extern "C" fn(u32, OnMemory),
    SetLogCallback: unsafe extern "C" fn(*mut c_void),
    SetSoundConfig: unsafe extern "C" fn(*mut c_void, i32, i32),
});

/// The host library, and the core that it runs.
static WATERBOX: OnceLock<(Waterbox, Vec<u8>)> = OnceLock::new();

/// Registers are r0-r12, sp, lr and pc of the ARM9, the same for the ARM7, and for hits which processor
/// this is about and whether it runs Thumb code. `pc` is as the CPU sees it: past the instruction.
pub struct NintendoDs {
    wbx: &'static Waterbox,
    rom: Vec<u8>,
    /// The ARM9's BIOS, the ARM7's BIOS and the firmware.
    bios: Option<Vec<Vec<u8>>>,
    skip_firmware: bool,
    /// Taken only while the console is rebuilt.
    inner: Option<Box<Inner>>,
    /// What the child of a fork starts from.
    saved: Vec<u8>,
    cycles: u64,
    pixels: Vec<u32>,
    audio: Vec<i16>,
}

struct Inner {
    host: Host,
    core: Core,
    console: *mut c_void,
    exec: OnMemory,
    write: OnMemory,
    /// Main RAM. Only readable while the host is active.
    ram: *const u8,
    /// Reading and writing, for the ARM9 and then the ARM7.
    buses: [[Bus; 2]; 2],
    seen: Observer,
}

thread_local! {
    static CURRENT: Current<Inner> = const { Current::none() };
}

/// Main RAM is 4 MiB, repeated until $02FFFFFF. Name it as $02000000-$023FFFFF.
fn canonical(addr: u32) -> u32 {
    if addr >> 24 == 2 { addr & 0x023F_FFFF } else { addr }
}

impl Inner {
    fn registers(&self) -> [u32; MAX_REGISTERS] {
        let mut out = [0; MAX_REGISTERS];
        // SAFETY: the host is active. The core writes 32 registers.
        unsafe { (self.core.GetRegs)(self.console, out.as_mut_ptr()) };
        out
    }

    /// Whether the ARM7 is about to run the instruction at `addr`, and whether it is a Thumb one.
    fn running(&self, addr: u32) -> (bool, bool) {
        let registers = self.registers();
        let ahead = [registers[15], registers[31]].map(|pc| pc.wrapping_sub(addr));
        let arm7 = !matches!(ahead[0], 4 | 8) && matches!(ahead[1], 4 | 8);
        (arm7, ahead[usize::from(arm7)] == 4)
    }

    fn hit(&self, arm7: bool, thumb: bool) -> [u32; MAX_REGISTERS] {
        let mut out = self.registers();
        (out[32], out[33]) = (arm7.into(), thumb.into());
        out
    }

    /// Memory as the processor that is running sees it. Main RAM is read directly, because the ARM9's
    /// data memory (DTCM) can cover it for data, but not for instructions.
    fn code(&self, addr: u32, arm7: bool) -> u8 {
        // SAFETY: the host is active, and main RAM has 4 MiB.
        unsafe {
            if addr >> 24 == 2 {
                return *self.ram.add(addr as usize & 0x3F_FFFF);
            }
            let mut byte = 0;
            self.buses[usize::from(arm7)][0](&mut byte, addr.into(), 1);
            byte
        }
    }

    /// Following every instruction is slow, so do it only when something needs it. Write watches
    /// need it to know which processor writes.
    fn set_callbacks(&self) {
        let writes = !self.seen.write_watches.is_empty();
        let exec = if writes || self.seen.follows() { self.exec } else { null_mut() };
        // SAFETY: the host is active, and both are addresses that it gave us.
        unsafe {
            (self.core.SetMemoryCallback)(0, null_mut());
            (self.core.SetMemoryCallback)(1, if writes { self.write } else { null_mut() });
            (self.core.SetMemoryCallback)(2, exec);
        }
    }
}

/// Before each instruction of either processor.
extern "C" fn on_exec(raw: u32, _: u32) {
    // SAFETY: `frame` set this to a live console, and nothing else uses its `seen` meanwhile.
    let Some(inner) = CURRENT.with(|c| unsafe { c.0.get().as_mut() }) else { return };
    let seen: *mut Observer = &mut inner.seen;
    // SAFETY: the closures use everything but `seen`.
    let seen = unsafe { &mut *seen };
    let mark = seen.tracing || !seen.write_watches.is_empty();
    seen.trace_mark = if mark && inner.running(raw).0 { ARM7 } else { 0 };
    let registers = || {
        let (arm7, thumb) = inner.running(raw);
        inner.hit(arm7, thumb)
    };
    seen.on_exec(canonical(raw), registers, |a| Some(inner.code(a, inner.running(raw).0)), || !inner.running(raw).1);
}

/// Before each write by either processor. The core doesn't say how long it is.
extern "C" fn on_write(addr: u32, _: u32) {
    // SAFETY: as above.
    let Some(inner) = CURRENT.with(|c| unsafe { c.0.get().as_mut() }) else { return };
    if inner.seen.write_watches.iter().any(|w| w.wrapping_sub(addr) < 4) {
        let last = inner.seen.last_executed();
        let arm7 = last & ARM7 != 0;
        let mut registers = inner.hit(arm7, false);
        let pc = registers[if arm7 { 31 } else { 15 }];
        registers[33] = (canonical(pc.wrapping_sub(4)) == last & !ARM7).into();
        inner.seen.record(addr, true, registers);
    }
}
extern "C" fn on_log(_: i32, _: *const c_char) {}

fn word(rom: &[u8], at: usize) -> usize {
    rom[at..at + 4].iter().rev().fold(0, |all, byte| all << 8 | usize::from(*byte))
}

/// Refuse what BizHawk would run on another machine, and what could crash the core.
fn check(rom: &[u8], bios: Option<&[&[u8]]>) -> Result<()> {
    ensure!(rom.len() >= 0x1000, "this file is too small for a DS game");
    for at in [0x20, 0x30] { // The programs of the two processors.
        let (start, size) = (word(rom, at), word(rom, at + 12));
        ensure!(start >= 0x200 && start + size <= rom.len(), "this is not a complete DS game");
    }
    let title = word(rom, 0x234);
    ensure!(title & !0xFF != 0x0003_0000 || title == 0x0003_0000, "this is a DSiWare game, which needs a DSi");
    let start = word(rom, 0x20);
    if (0x4000..0x8000).contains(&start) && rom.get(start..start + 8) != Some(&[0xFF, 0xDE, 0xFF, 0xE7].repeat(2)[..]) {
        // The keys are in the ARM7's BIOS. The core only looks for them in the original.
        ensure!(bios.is_some_and(|files| crc32(files[1]) == DS_ARM7_BIOS),
            "the first part of this game's program (its secure area) is encrypted: use a decrypted copy of the ROM, \
             or a task with the DS's original BIOS");
    }
    Ok(())
}

/// Text as the firmware stores it, and its length.
fn text<const N: usize>(text: &str) -> ([u16; N], i32) {
    let mut out = [0; N];
    let units: Vec<u16> = text.encode_utf16().take(N).collect();
    out[..units.len()].copy_from_slice(&units);
    (out, units.len() as i32)
}

impl Inner {
    /// Start the core as BizHawk does. Every setting here must match bk2.rs.
    fn start(wbx: &'static Waterbox, file: &[u8], rom: &[u8], bios: Option<&[&[u8]]>, skip_firmware: bool, seen: Observer) -> Result<Box<Self>> {
        let full = rom.len().next_power_of_two();
        let rounded = if full == rom.len() { 0 } else { rom.len().div_ceil(MIB) };
        let layout = Layout {
            sbrk: 32 * MIB, sealed: 4 << 10, invisible: 176 * MIB, plain: 4 << 10, mmap: (128 + full / MIB + rounded) * MIB,
        };
        let mut rest = file;
        // SAFETY: `rest` outlives the call, which reads the whole file.
        let host = call(|r| unsafe {
            (wbx.create_host)(&layout, c"melonDS.wbx".as_ptr(), read_from, (&raw mut rest).cast(), r)
        })? as Host;
        let started = active(wbx, host, || Self::start_core(wbx, host, rom, bios, skip_firmware, seen));
        if started.is_err() {
            let _ = call(|r| unsafe { (wbx.destroy_host)(host, r) });
        }
        started
    }

    fn start_core(
        wbx: &'static Waterbox, host: Host, rom: &[u8], bios: Option<&[&[u8]]>, skip_firmware: bool, seen: Observer,
    ) -> Result<Box<Self>> {
        let ((name, name_length), (message, message_length)) = (text("melonDS"), text("Melons Taste Great!"));
        let file = |data: &[u8]| File { data: data.as_ptr(), length: data.len() as u32 };
        let settings = Settings {
            rom: file(rom), gba_rom: NO_FILE,
            system: std::array::from_fn(|i| bios.map_or(NO_FILE, |files| file(files[i]))),
            dsi: [NO_FILE; 4], dsi_title: null(), dsi_title_length: 0, is_dsi: false, clear_nand: true, skip_firmware, full_dsi_boot: false, dldi: false,
            dsi_sd_card: false, dsi_dsp_hle: true, jit: false, jit_block_size: 32, jit_literals: true, jit_branches: true,
            audio_bits: 0, audio_interpolation: 0, renderer: 0 /* software */, threaded: false, scale: 1,
            better_polygons: false, fine_coordinates: false, start: [10, 1, 1, 0, 0, 0],
            firmware: Firmware {
                set: true, name_length, name, language: 0x41 /* English, start the game at once */, birth_month: 11,
                birth_day: 3, color: 2, message_length, message, mac: [0x00, 0x09, 0xBF, 0x0E, 0x49, 0x16],
            },
        };
        // SAFETY: the host is active. The types match the core's interface.
        unsafe {
            let find = |name: &CStr| call(|r| (wbx.get_proc_addr)(host, name.as_ptr(), r)).unwrap_or(0) as *mut c_void;
            let core = Core::load(find)?;
            let functions = [on_write as *mut c_void, on_exec as *mut c_void, on_log as *mut c_void];
            let mut thunks = [null_mut(); 3];
            for (i, function) in functions.into_iter().enumerate() {
                thunks[i] = call(|r| (wbx.get_callback_addr)(host, function, i, r))? as *mut c_void;
            }
            (core.SetLogCallback)(thunks[2]);
            let mut error = [0; 1024];
            let console = (core.CreateConsole)(&settings, error.as_mut_ptr());
            error[1023] = 0;
            ensure!(!console.is_null(), "{}", CStr::from_ptr(error.as_ptr()).to_string_lossy());

            let mut areas = [Area { data: null_mut(), name: null(), size: 0, flags: 0 }; 256];
            (core.GetMemoryAreas)(areas.as_mut_ptr());
            let area = |name: &CStr| {
                areas.iter().find(|a| !a.name.is_null() && CStr::from_ptr(a.name) == name).map(|a| a.data)
                    .with_context(|| format!("the core has no {name:?}"))
            };
            let ram = area(c"Main RAM")?.cast_const().cast();
            let bus = |name: &CStr| -> Result<[Bus; 2]> {
                // The core's own functions, for bytes first. The host has to wrap them.
                let raw = area(name)?.cast::<[*mut c_void; 2]>().read();
                let mut out = [null_mut(); 2];
                for (out, raw) in out.iter_mut().zip(raw) {
                    *out = call(|r| (wbx.get_callin_addr)(host, raw, r))? as *mut c_void;
                    ensure!(!out.is_null(), "the core has no memory functions");
                }
                Ok(out.map(|f| std::mem::transmute::<*mut c_void, Bus>(f)))
            };
            let buses = [bus(c"ARM9 System Bus")?, bus(c"ARM7 System Bus")?];
            call(|r| (wbx.seal)(host, r))?;
            let inner = Box::new(Self { host, core, console, exec: thunks[1], write: thunks[0], ram, buses, seen });
            inner.set_callbacks();
            Ok(inner)
        }
    }

    fn load(&self, wbx: &Waterbox, state: &[u8]) -> Result<()> {
        let mut rest = state;
        // SAFETY: `host` is live, and `rest` outlives the call.
        call(|r| unsafe { (wbx.load_state)(self.host, read_from, (&raw mut rest).cast(), r) })?;
        active(wbx, self.host, || {
            self.set_callbacks(); // As BizHawk does after loading a state.
            unsafe { (self.core.SetSoundConfig)(self.console, 0, 0) };
        });
        Ok(())
    }

    /// Read (0) or write (1) as the processor that `addr` names.
    fn transfer(&self, wbx: &Waterbox, way: usize, addr: u32, data: *mut u8, count: usize) {
        let bus = self.buses[usize::from(addr & !0x3FFF_FFFF == ARM7)][way];
        let addr = if addr & !0x3FFF_FFFF == ARM7 { addr & !ARM7 } else { addr };
        // SAFETY: the host is active, and `data` has `count` bytes.
        active(wbx, self.host, || unsafe { bus(data, addr.into(), count as i64) });
    }
}

impl NintendoDs {
    pub fn new(rom: &[u8], bios: Option<Bios>) -> Result<Self> {
        let console = Console::get("NTR").context("no such console")?;
        bios.map(|b| console.check_bios(b)).transpose()?;
        let skip_firmware = !bios.is_some_and(|b| b.boot_firmware);
        let bios = bios.map(|b| console.bios_files(b.files)).transpose()?;
        let bios = bios.as_deref();
        check(rom, bios)?;
        if WATERBOX.get().is_none() {
            let folder = setting("ACEKIT_MELONDS")?;
            let _ = WATERBOX.set((load_host(&folder)?, std::fs::read(format!("{folder}/melonDS.wbx"))?));
        }
        let (wbx, file) = WATERBOX.get().context("not loaded")?;
        let inner = quietly(|| Inner::start(wbx, file, rom, bios, skip_firmware, Observer::default())).context("the emulator rejected this ROM")?;
        Ok(Self {
            wbx, rom: rom.to_vec(), bios: bios.map(|files| files.iter().map(|f| f.to_vec()).collect()), skip_firmware, inner: Some(inner), saved: vec![], cycles: 0, pixels: vec![0; 2 * SCREEN], audio: vec![],
        })
    }

    fn inner(&self) -> &Inner {
        self.inner.as_ref().expect("the console is gone")
    }
}

// SAFETY, for all of the below: `host` is live, and active while the core is called.
impl Emulator for NintendoDs {
    fn specs(&self) -> &'static Specs {
        &SPECS
    }
    fn frame(&mut self, buttons: u64) {
        let buttons = buttons as u32; // No higher bits here.
        let inner: *mut Inner = &mut **self.inner.as_mut().expect("the console is gone");
        let (wbx, host) = (self.wbx, unsafe { (*inner).host });
        self.audio.resize(2 * MAX_SAMPLES, 0);
        let [_, _, x, y] = buttons.to_le_bytes();
        let mut frame = Frame {
            video: self.pixels.as_mut_ptr(), sound: self.audio.as_mut_ptr(), cycles: 0, width: 0, height: 0, samples: 0,
            lagged: 0, console: unsafe { (*inner).console },
            keys: buttons & 0x7FFF, // Our bits are in the core's own order.
            touch: if buttons & TOUCH != 0 { [x, y.min(191)] } else { [0; 2] },
            microphone: 0, light: 0, alternative_lag: false, touch_interpolation: true,
        };
        CURRENT.with(|c| c.0.set(inner));
        // The callbacks change `inner` while the core runs, so this only uses raw pointers.
        active(wbx, host, || unsafe {
            let core = &raw const (*inner).core;
            if buttons & SPECS.power as u32 != 0 {
                ((*core).ResetConsole)(frame.console, self.skip_firmware, 0);
            }
            ((*core).FrameAdvance)(&mut frame);
        });
        CURRENT.with(|c| c.0.set(null_mut()));
        self.audio.truncate(2 * frame.samples.clamp(0, MAX_SAMPLES as i32) as usize);
        self.cycles += frame.cycles.max(0) as u64;
        self.seen().frame += 1;
    }
    /// In cycles of the 33.5 MHz system clock, which BizHawk counts too.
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
    /// A write watch uses the address as it is, because the ARM9 may see its DTCM in place of a copy
    /// of main RAM.
    fn watch(&mut self, addr: u32, write: bool) -> Result<()> {
        let seen = self.seen();
        let (list, addr) = if write { (&mut seen.write_watches, addr) } else { (&mut seen.exec_watches, canonical(addr)) };
        ensure!(list.len() < super::MAX_WATCHES, "too many watches");
        list.push(addr);
        self.update();
        Ok(())
    }
    /// As the ARM9 sees it, or the ARM7 if its bit is set in the address.
    fn read(&mut self, addr: u32, out: &mut [u8]) {
        self.inner().transfer(self.wbx, 0, addr, out.as_mut_ptr(), out.len());
    }
    fn write(&mut self, addr: u32, data: &[u8]) {
        // The core only reads from the buffer.
        self.inner().transfer(self.wbx, 1, addr, data.as_ptr().cast_mut(), data.len());
    }
    fn registers(&mut self) -> [u32; MAX_REGISTERS] {
        active(self.wbx, self.inner().host, || self.inner().registers())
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
    /// The upper screen, and the lower one below it.
    fn pixels(&self) -> &[u32] {
        &self.pixels
    }
    fn audio(&self) -> &[i16] {
        &self.audio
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
        let bios = self.bios.as_ref().map(|files| files.iter().map(Vec::as_slice).collect::<Vec<_>>());
        let inner = quietly(|| Inner::start(self.wbx, file, &self.rom, bios.as_deref(), self.skip_firmware, old.seen))?;
        inner.load(self.wbx, &self.saved)?;
        self.inner = Some(inner);
        Ok(())
    }
}

// SAFETY: a console may move between threads, as long as one at a time uses it.
unsafe impl Send for NintendoDs {}

impl Drop for NintendoDs {
    fn drop(&mut self) {
        if let Some(inner) = self.inner.take() {
            let _ = call(|r| unsafe { (self.wbx.destroy_host)(inner.host, r) });
        }
    }
}
