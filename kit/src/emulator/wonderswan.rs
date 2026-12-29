//! WonderSwan and WonderSwan Color: the Cygne library that ships with BizHawk, based on Mednafen's.
//!
//! Its interface is in BizHawk's BizSwan.cs, and in wonderswan/system.cpp of BizHawk's source.
//!
//! Addresses are physical ones, of 20 bits. A write watch sees what the CPU writes, but not what
//! hardware copies to memory (DMA).

use std::{ffi::{c_char, c_int, c_void}, ptr::null_mut, sync::OnceLock};

use anyhow::{Context, Result, ensure};

use super::{AUDIO_RATE, Current, Emulator, MAX_REGISTERS, Observer, Specs, State, library, open_library, setting};

type Core = *mut c_void;
/// The part of the core that maps addresses to RAM and the cartridge.
type Bus = *mut c_void;
type OnAddr = extern "C" fn(u32);

library!(Library, "", {
    bizswan_new: unsafe extern "C" fn() -> Core,
    bizswan_delete: unsafe extern "C" fn(Core),
    bizswan_reset: unsafe extern "C" fn(Core),
    bizswan_advance: unsafe extern "C" fn(Core, u32, bool, *mut u32, *mut i16, *mut c_int, *mut c_int) -> c_int,
    bizswan_load: unsafe extern "C" fn(Core, *const u8, c_int, *const SyncSettings, *mut c_int) -> bool,
    bizswan_putsettings: unsafe extern "C" fn(Core, *const Settings),
    bizswan_getmemoryarea: unsafe extern "C" fn(Core, c_int, *mut *const c_char, *mut c_int, *mut *mut u8) -> bool,
    bizswan_binstatesize: unsafe extern "C" fn(Core) -> c_int,
    bizswan_binstatesave: unsafe extern "C" fn(Core, *mut u8, c_int) -> bool,
    bizswan_binstateload: unsafe extern "C" fn(Core, *const u8, c_int) -> bool,
    // Reads, instructions and writes. BizHawk mixes up the last two.
    bizswan_setmemorycallbacks: unsafe extern "C" fn(Core, Option<OnAddr>, Option<OnAddr>, Option<OnAddr>),
    bizswan_getnecreg: unsafe extern "C" fn(Core, c_int) -> u32,
    // Memory::Read20 and Memory::Write20. BizHawk doesn't use them, but the library has them. They see
    // the cartridge as it is switched in, and don't call us back.
    _ZN14MDFN_IEN_WSWAN6Memory6Read20Ej: unsafe extern "C" fn(Bus, u32) -> u8,
    _ZN14MDFN_IEN_WSWAN6Memory7Write20Ejh: unsafe extern "C" fn(Bus, u32, u8),
});

static LIBRARY: OnceLock<Library> = OnceLock::new();

/// What the console's owner entered, and the clock.
#[repr(C)]
struct SyncSettings {
    initial_time: u64,
    birth: [u32; 3],
    color: u32,
    real_time: u32,
    language: u32,
    sex: u32,
    blood: u32,
    name: [u8; 17],
}
#[repr(C)]
struct Settings {
    layers: u32,
    greys: [u32; 16],
    colors: [u32; 4096],
}

/// 2010-01-01, when BizHawk's clock starts.
const START_TIME: u64 = 1_262_304_000;
const POWER: u32 = 1 << 22;
/// The buttons of one of the two ways to hold the console.
const PAD: u32 = 0x7FF;

/// Games can change how many lines a frame has, and Power can cut one short. The core doesn't report
/// time, but it makes sound at a fixed rate, so the samples so far are the clock.
const LANDSCAPE: Specs = Specs {
    width: 224, height: 144, clock: AUDIO_RATE as u64, fps: (3_072_000, 159 * 256), keys: 0x3F_FFFF, power: POWER as u64,
};
pub static SPECS: Specs = LANDSCAPE;
/// For games that are played with the console upright.
static PORTRAIT: Specs = Specs { width: 144, height: 224, ..LANDSCAPE };

/// Bigger than the longest frame, of 256 lines, needs.
const MAX_SAMPLES: usize = 2048;

pub struct WonderSwan {
    lib: &'static Library,
    inner: Box<Inner>,
}

struct Inner {
    core: Core,
    bus: Bus,
    seen: Observer,
    specs: &'static Specs,
    pixels: Vec<u32>,
    audio: Vec<i16>,
    audio_frames: usize,
    samples: u64,
}

thread_local! {
    static CURRENT: Current<Inner> = const { Current::none() };
}

/// pc (a physical address), ip, ax, cx, dx, bx, sp, bp, si, di, flags, es, cs, ss, ds.
/// NEC has other names for them, but assemblers use these.
fn registers(lib: &Library, core: Core) -> [u32; MAX_REGISTERS] {
    let mut out = [0; MAX_REGISTERS];
    for (which, register) in (1..=14).zip(&mut out[1..]) {
        // SAFETY: `core` is live.
        *register = unsafe { (lib.bizswan_getnecreg)(core, which) } & 0xFFFF;
    }
    out[0] = ((out[12] << 4) + out[1]) & 0xF_FFFF;
    out
}

/// The same while an instruction runs, when the core has already moved on.
fn registers_at(lib: &Library, core: Core, pc: u32) -> [u32; MAX_REGISTERS] {
    let mut registers = registers(lib, core);
    registers[0] = pc;
    registers[1] = pc.wrapping_sub(registers[12] << 4) & 0xFFFF;
    registers
}

/// For each instruction, and for the one that follows a prefix.
extern "C" fn on_exec(addr: u32) {
    // SAFETY: `frame` set this to a live console, and nothing else uses its `seen` meanwhile.
    let (Some(lib), Some(inner)) = (LIBRARY.get(), CURRENT.with(|c| unsafe { c.0.get().as_mut() })) else { return };
    let (core, bus, addr) = (inner.core, inner.bus, addr & 0xF_FFFF);
    inner.seen.on_exec(addr, || registers_at(lib, core, addr),
        |a| Some(unsafe { (lib._ZN14MDFN_IEN_WSWAN6Memory6Read20Ej)(bus, a & 0xF_FFFF) }), || true);
}

extern "C" fn on_write(addr: u32) {
    // SAFETY: as above.
    let (Some(lib), Some(inner)) = (LIBRARY.get(), CURRENT.with(|c| unsafe { c.0.get().as_mut() })) else { return };
    let addr = addr & 0xF_FFFF;
    for _ in 0..inner.seen.write_watches.iter().filter(|w| **w == addr).count() {
        let registers = registers_at(lib, inner.core, inner.seen.last_executed());
        inner.seen.record(addr, true, registers);
    }
}

impl WonderSwan {
    pub fn new(rom: &[u8], console: &str) -> Result<Self> {
        // The core reads the end of the file without looking at its size first.
        ensure!(rom.len() >= 1 << 16 && rom.len() <= 1 << 24, "a WonderSwan ROM has 64 KiB to 16 MiB");
        if LIBRARY.get().is_none() {
            let handle = open_library(&setting("ACEKIT_CYGNE")?)?;
            // SAFETY: the types match BizHawk's interface to the library, and its source.
            let _ = LIBRARY.set(unsafe { Library::load(|name| libc::dlsym(handle, name.as_ptr())) }?);
        }
        let lib = LIBRARY.get().context("not loaded")?;
        let mut name = [0; 17];
        name[..12].copy_from_slice(b"Lady Ashelia"); // BizHawk's defaults. See Console::sync too.
        let sync = SyncSettings {
            initial_time: START_TIME, birth: [1968, 5, 13], color: (console == "WSC").into(), real_time: 0, language: 0,
            sex: 2, blood: 4, name,
        };
        let mut settings = Box::new(Settings { layers: 7, greys: [0; 16], colors: [0; 4096] });
        for (n, grey) in (0..).zip(&mut settings.greys) {
            *grey = 0xFF00_0000 + n * 0x11_1111;
        }
        for (n, color) in (0..).zip(&mut settings.colors) {
            *color = 0xFF00_0000 + (n >> 8) * 0x11_0000 + (n >> 4 & 15) * 0x1100 + (n & 15) * 0x11;
        }
        // SAFETY: the library copies the ROM and settings. The console is live from here to `drop`.
        unsafe {
            let core = (lib.bizswan_new)();
            ensure!(!core.is_null(), "the emulator did not start");
            let mut console = Self { lib, inner: Box::new(Inner {
                core, bus: null_mut(), seen: Observer::default(), specs: &SPECS, pixels: vec![0; 224 * 144],
                audio: vec![0; MAX_SAMPLES * 2], audio_frames: 0, samples: 0,
            }) };
            let mut upright = 0;
            ensure!((lib.bizswan_load)(core, rom.as_ptr(), rom.len() as c_int, &sync, &mut upright), "the emulator rejected this ROM");
            (lib.bizswan_putsettings)(core, &*settings);
            if upright != 0 {
                console.inner.specs = &PORTRAIT;
            }
            // Work RAM comes first in the core's Memory object, so they have the same address.
            let (mut name, mut size, mut ram) = (std::ptr::null(), 0, null_mut());
            ensure!((lib.bizswan_getmemoryarea)(core, 0, &mut name, &mut size, &mut ram) && size == 1 << 16, "no work RAM");
            console.inner.bus = ram.cast();
            Ok(console)
        }
    }
}

// SAFETY, for all of the below: `core` is live, and the buffers are at least as big as BizHawk's.
impl Emulator for WonderSwan {
    fn specs(&self) -> &'static Specs {
        self.inner.specs
    }
    fn frame(&mut self, buttons: u64) {
        let buttons = buttons as u32; // No higher bits here.
        let inner: *mut Inner = &mut *self.inner;
        CURRENT.with(|c| c.0.set(inner));
        let (mut count, mut upright) = (MAX_SAMPLES as c_int, 0);
        unsafe {
            let core = (*inner).core;
            if buttons & POWER != 0 {
                (self.lib.bizswan_reset)(core);
            }
            let writes = !(*inner).seen.write_watches.is_empty();
            let follows = (*inner).seen.follows() || writes; // A write's hit names the instruction.
            (self.lib.bizswan_setmemorycallbacks)(core, None, follows.then_some(on_exec as OnAddr), writes.then_some(on_write as OnAddr));
            let pads = buttons & PAD | (buttons >> 11 & PAD) << 16;
            (self.lib.bizswan_advance)(core, pads, false, (*inner).pixels.as_mut_ptr(), (*inner).audio.as_mut_ptr(),
                &mut count, &mut upright);
        }
        CURRENT.with(|c| c.0.set(null_mut()));
        self.inner.audio_frames = count.max(0) as usize;
        self.inner.samples += self.inner.audio_frames as u64;
        self.inner.seen.frame += 1;
    }
    fn cycles(&self) -> u64 {
        self.inner.samples
    }
    fn seen(&mut self) -> &mut Observer {
        &mut self.inner.seen
    }
    fn update(&mut self) {}
    fn read(&mut self, addr: u32, out: &mut [u8]) {
        for (byte, i) in out.iter_mut().zip(0..) {
            *byte = unsafe { (self.lib._ZN14MDFN_IEN_WSWAN6Memory6Read20Ej)(self.inner.bus, addr.wrapping_add(i) & 0xF_FFFF) };
        }
    }
    fn write(&mut self, addr: u32, data: &[u8]) {
        for (&byte, i) in data.iter().zip(0..) {
            unsafe { (self.lib._ZN14MDFN_IEN_WSWAN6Memory7Write20Ejh)(self.inner.bus, addr.wrapping_add(i) & 0xF_FFFF, byte) };
        }
    }
    fn registers(&mut self) -> [u32; MAX_REGISTERS] {
        registers(self.lib, self.inner.core)
    }
    fn save_state(&mut self) -> Result<Vec<u8>> {
        unsafe {
            let size = (self.lib.bizswan_binstatesize)(self.inner.core);
            let mut state = vec![0; size as usize];
            ensure!((self.lib.bizswan_binstatesave)(self.inner.core, state.as_mut_ptr(), size), "could not save state");
            Ok(state)
        }
    }
    fn load_state(&mut self, state: &State) -> Result<()> {
        unsafe {
            let size = (self.lib.bizswan_binstatesize)(self.inner.core);
            ensure!(state.data.len() == size as usize, "could not load state");
            ensure!((self.lib.bizswan_binstateload)(self.inner.core, state.data.as_ptr(), size), "could not load state");
        }
        (self.inner.samples, self.inner.seen.frame) = (state.cycles, state.frames);
        Ok(())
    }
    fn pixels(&self) -> &[u32] {
        &self.inner.pixels
    }
    fn audio(&self) -> &[i16] {
        &self.inner.audio[..self.inner.audio_frames * 2]
    }
    fn canonical(&self, addr: u32) -> u32 {
        addr & 0xF_FFFF
    }
}

// SAFETY: a console may move between threads, as long as one at a time uses it.
unsafe impl Send for WonderSwan {}

impl Drop for WonderSwan {
    fn drop(&mut self) {
        unsafe { (self.lib.bizswan_delete)(self.inner.core) };
    }
}
