//! Game Boy Advance: the mGBA library that ships with BizHawk.

use std::{ffi::c_void, ptr::null_mut, sync::OnceLock};

use anyhow::{Context, Result, ensure};

use super::{Current, Emulator, MAX_REGISTERS, Observer, Specs, State, library, open_library, setting};

type Core = *mut c_void;

const RTC_START: i64 = 1_262_304_000; // 2010-01-01, BizHawk's default for movies.

#[repr(C)]
struct Overrides {
    save_type: i32,
    hardware: i32,
    idle_loop: u32,
    vba_bug_compat: bool,
    detect_pokemon_romhacks: bool,
}

#[repr(C)]
struct Areas {
    bios: *mut u8,
    wram: *mut u8,
    iwram: *mut u8,
    mmio: *mut u8,
    palram: *mut u8,
    vram: *mut u8,
    oam: *mut u8,
    rom: *mut u8,
    sram: *mut u8,
}

type OnExec = extern "C" fn(u32);
type OnWrite = extern "C" fn(u32, i32, u32, u32);

library!(Library, "Biz", {
    Create: unsafe extern "C" fn(*const u8, *const u8, u32, *const Overrides, bool) -> Core,
    Destroy: unsafe extern "C" fn(Core),
    Reset: unsafe extern "C" fn(Core),
    Advance: unsafe extern "C" fn(Core, u16, *mut u32, *mut u32, *mut i16, i64, i16, i16, i16, u8, *mut u32) -> bool,
    SetPalette: unsafe extern "C" fn(Core, *const u32),
    GetMemoryAreas: unsafe extern "C" fn(Core, *mut Areas),
    StartGetState: unsafe extern "C" fn(Core, *mut *mut c_void, *mut u32) -> bool,
    FinishGetState: unsafe extern "C" fn(*mut c_void, *mut u8, u32),
    PutState: unsafe extern "C" fn(Core, *const u8, u32) -> bool,
    GetRegisters: unsafe extern "C" fn(Core, *mut u32),
    SetInputCallback: unsafe extern "C" fn(Core, extern "C" fn()),
    SetRumbleCallback: unsafe extern "C" fn(Core, extern "C" fn(i32)),
    SetExecCallback: unsafe extern "C" fn(Core, Option<OnExec>),
    SetMemCallback: unsafe extern "C" fn(Core, OnWrite),
    SetWatchpoint: unsafe extern "C" fn(Core, u32, i32) -> i64,
});

static LIBRARY: OnceLock<Library> = OnceLock::new();

pub static SPECS: Specs = Specs {
    width: 240, height: 160, clock: 1 << 24, fps: (4194304, 70224), keys: 0x3FF, power: 0x400,
};

/// Registers are r0-r12, sp, lr, pc and cpsr. `pc` is as the CPU sees it: past the current instruction.
pub struct GameBoyAdvance {
    lib: &'static Library,
    inner: Box<Inner>,
    pixels: Vec<u32>,
    audio: Vec<i16>,
    audio_frames: u32,
    cycles: u64,
    /// How many write watches the library knows.
    watching: usize,
}

struct Inner {
    core: Core,
    rom_len: u32,
    seen: Observer,
}

thread_local! {
    static CURRENT: Current<Inner> = const { Current::none() };
}

extern "C" fn on_input() {}
extern "C" fn on_rumble(_: i32) {}

fn registers(lib: &Library, core: Core) -> [u32; MAX_REGISTERS] {
    let mut out = [0; MAX_REGISTERS];
    // SAFETY: `core` is live, and the library writes at most 18 numbers.
    unsafe { (lib.GetRegisters)(core, out.as_mut_ptr()) };
    out
}

/// Where a byte is, without going through the emulated bus.
fn locate(lib: &Library, core: Core, rom_len: u32, addr: u32) -> Option<*mut u8> {
    // SAFETY: `core` is live. Each offset stays within its area's fixed size.
    unsafe {
        let mut areas = std::mem::zeroed::<Areas>();
        (lib.GetMemoryAreas)(core, &mut areas);
        let offset = addr as usize & 0xFF_FFFF;
        let (area, offset) = match addr >> 24 {
            0x0 if offset < 0x4000 => (areas.bios, offset),
            0x2 => (areas.wram, offset & 0x3FFFF),
            0x3 => (areas.iwram, offset & 0x7FFF),
            0x4 if offset < 0x400 => (areas.mmio, offset),
            0x5 => (areas.palram, offset & 0x3FF),
            0x6 => {
                let offset = offset & 0x1FFFF;
                (areas.vram, if offset < 0x18000 { offset } else { offset - 0x8000 })
            }
            0x7 => (areas.oam, offset & 0x3FF),
            0x8..=0xD if addr & 0x1FF_FFFF < rom_len => (areas.rom, addr as usize & 0x1FF_FFFF),
            0xE if offset < 0x10000 => (areas.sram, offset),
            _ => return None,
        };
        (!area.is_null()).then(|| area.add(offset))
    }
}

extern "C" fn on_exec(addr: u32) {
    // SAFETY: `frame` set this to a live console, and nothing else uses its `seen` meanwhile.
    let (Some(lib), Some(inner)) = (LIBRARY.get(), CURRENT.with(|c| unsafe { c.0.get().as_mut() })) else { return };
    let (core, rom_len) = (inner.core, inner.rom_len);
    inner.seen.on_exec(
        addr, || registers(lib, core), |a| locate(lib, core, rom_len, a).map(|p| unsafe { *p }),
        || registers(lib, core)[16] & 0x20 == 0); // The payload is ARM code, not Thumb.
}

extern "C" fn on_write(addr: u32, _: i32, _: u32, _: u32) {
    // SAFETY: as above.
    let (Some(lib), Some(inner)) = (LIBRARY.get(), CURRENT.with(|c| unsafe { c.0.get().as_mut() })) else { return };
    inner.seen.record(addr, true, registers(lib, inner.core));
}

impl GameBoyAdvance {
    pub fn new(rom: &[u8], bios: &[u8]) -> Result<Self> {
        if LIBRARY.get().is_none() {
            let handle = open_library(&setting("ACEKIT_MGBA")?)?;
            // SAFETY: the types match mGBA's BizHawk interface.
            let _ = LIBRARY.set(unsafe { Library::load(|name| libc::dlsym(handle, name.as_ptr())) }?);
        }
        let lib = LIBRARY.get().context("not loaded")?;
        // BizHawk's defaults: detect save type and cartridge hardware, no idle loop skipping. The
        // BIOS intro always runs, as it does for any BizHawk movie.
        let overrides = Overrides {
            save_type: -1, hardware: 128 | 256 | 512 | 1024 | 2048, idle_loop: u32::MAX, vba_bug_compat: false,
            detect_pokemon_romhacks: true,
        };
        ensure!(bios.len() == 0x4000, "the emulator rejected this ROM or BIOS");
        // SAFETY: the library copies its arguments.
        let core = unsafe { (lib.Create)(bios.as_ptr(), rom.as_ptr(), rom.len() as u32, &overrides, false) };
        ensure!(!core.is_null(), "the emulator rejected this ROM or BIOS");
        let palette: Vec<u32> = (0..65536).map(|i| {
            let wide = |c: u32| (c & 31) << 3 | (c & 31) >> 2;
            0xFF00_0000 | wide(i) << 16 | wide(i >> 5) << 8 | wide(i >> 10)
        }).collect();
        // SAFETY: `core` is live from here to `drop`. The library calls the first two unconditionally.
        unsafe {
            (lib.SetInputCallback)(core, on_input);
            (lib.SetRumbleCallback)(core, on_rumble);
            (lib.SetPalette)(core, palette.as_ptr());
        }
        Ok(Self {
            lib, inner: Box::new(Inner { core, rom_len: rom.len() as u32, seen: Observer::default() }),
            pixels: vec![0; SPECS.width * SPECS.height], audio: vec![0; 4096], audio_frames: 0, cycles: 0, watching: 0,
        })
    }
}

// SAFETY, for all of the below: `core` is live, and the buffers have the sizes that BizHawk uses.
impl Emulator for GameBoyAdvance {
    fn specs(&self) -> &'static Specs {
        &SPECS
    }
    fn frame(&mut self, buttons: u64) {
        let buttons = buttons as u32; // No higher bits here.
        let inner: *mut Inner = &mut *self.inner;
        CURRENT.with(|c| c.0.set(inner));
        let mut cycles = 0;
        unsafe {
            let core = (*inner).core;
            if buttons & SPECS.power as u32 != 0 {
                (self.lib.Reset)(core);
            }
            (self.lib.Advance)(
                core, (buttons & SPECS.keys as u32) as u16, self.pixels.as_mut_ptr(), &mut self.audio_frames,
                self.audio.as_mut_ptr(), RTC_START + (self.cycles >> 24) as i64, 0, 0, 0, 255, &mut cycles);
        }
        CURRENT.with(|c| c.0.set(null_mut()));
        self.cycles += u64::from(cycles);
        self.inner.seen.frame += 1;
    }
    fn cycles(&self) -> u64 {
        self.cycles
    }
    fn seen(&mut self) -> &mut Observer {
        &mut self.inner.seen
    }
    fn update(&mut self) {
        let Inner { core, seen, .. } = &*self.inner;
        unsafe {
            // Following every instruction is slow, so do it only when something needs it.
            (self.lib.SetExecCallback)(*core, if seen.follows() { Some(on_exec) } else { None });
            for &addr in &seen.write_watches[self.watching..] {
                (self.lib.SetMemCallback)(*core, on_write);
                (self.lib.SetWatchpoint)(*core, addr, 1);
            }
        }
        self.watching = seen.write_watches.len();
    }
    fn read(&mut self, addr: u32, out: &mut [u8]) {
        for (byte, i) in out.iter_mut().zip(0..) {
            let place = locate(self.lib, self.inner.core, self.inner.rom_len, addr.wrapping_add(i));
            *byte = place.map_or(0, |p| unsafe { *p });
        }
    }
    fn write(&mut self, addr: u32, data: &[u8]) {
        for (&byte, i) in data.iter().zip(0..) {
            if let Some(place) = locate(self.lib, self.inner.core, self.inner.rom_len, addr.wrapping_add(i)) {
                unsafe { *place = byte };
            }
        }
    }
    fn registers(&mut self) -> [u32; MAX_REGISTERS] {
        registers(self.lib, self.inner.core)
    }
    fn save_state(&mut self) -> Result<Vec<u8>> {
        let (mut state, mut len) = (null_mut(), 0);
        unsafe {
            ensure!((self.lib.StartGetState)(self.inner.core, &mut state, &mut len), "could not save the state");
            let mut out = vec![0; len as usize];
            (self.lib.FinishGetState)(state, out.as_mut_ptr(), len);
            Ok(out)
        }
    }
    fn load_state(&mut self, state: &State) -> Result<()> {
        let ok = unsafe { (self.lib.PutState)(self.inner.core, state.data.as_ptr(), state.data.len() as u32) };
        ensure!(ok, "could not load state");
        self.cycles = state.cycles;
        self.inner.seen.frame = state.frames;
        Ok(())
    }
    fn pixels(&self) -> &[u32] {
        &self.pixels
    }
    fn audio(&self) -> &[i16] {
        &self.audio[..self.audio_frames as usize * 2]
    }
}

// SAFETY: a console may move between threads, as long as one at a time uses it.
unsafe impl Send for GameBoyAdvance {}

impl Drop for GameBoyAdvance {
    fn drop(&mut self) {
        unsafe { (self.lib.Destroy)(self.inner.core) };
    }
}
