//! Game Boy: the SameBoy library that ships with BizHawk.

use std::{ffi::c_void, sync::OnceLock};

use anyhow::{Context, Result, ensure};

use crate::bk2::{Bios, Console};

use super::{Current, Emulator, MAX_REGISTERS, Observer, Specs, State, library, open_library, setting};

type Core = *mut c_void;
type OnAddr = extern "C" fn(u16);

library!(Library, "sameboy_", {
    create: unsafe extern "C" fn(*const u8, u32, *const u8, u32, i32, bool, bool) -> Core,
    destroy: unsafe extern "C" fn(Core),
    setinputcallback: unsafe extern "C" fn(Core, extern "C" fn()),
    setrumblecallback: unsafe extern "C" fn(Core, extern "C" fn(u32)),
    frameadvance: unsafe extern "C" fn(Core, u32, u16, u16, *mut i16, *mut u32, *mut u32, bool, bool),
    reset: unsafe extern "C" fn(Core),
    savestate: unsafe extern "C" fn(Core, *mut u8),
    loadstate: unsafe extern "C" fn(Core, *const u8, u32) -> u32,
    statelen: unsafe extern "C" fn(Core) -> u32,
    cpuread: unsafe extern "C" fn(Core, u16) -> u8,
    cpuwrite: unsafe extern "C" fn(Core, u16, u8),
    getcyclecount: unsafe extern "C" fn(Core) -> u64,
    setcyclecount: unsafe extern "C" fn(Core, u64),
    settracecallback: unsafe extern "C" fn(Core, OnAddr),
    setmemorycallback: unsafe extern "C" fn(Core, u32, OnAddr),
    getregs: unsafe extern "C" fn(Core, *mut u32),
});

static LIBRARY: OnceLock<Library> = OnceLock::new();

pub static SPECS: Specs = Specs {
    width: 160, height: 144, clock: 1 << 21, fps: (4194304, 70224), keys: 0xFF, power: 0x100,
};

pub struct GameBoy {
    lib: &'static Library,
    inner: Box<Inner>,
}

struct Inner {
    core: Core,
    seen: Observer,
    pixels: Vec<u32>,
    audio: Vec<i16>,
    audio_frames: u32,
}

thread_local! {
    static CURRENT: Current<Inner> = const { Current::none() };
}

extern "C" fn on_input() {}
extern "C" fn on_rumble(_: u32) {}

/// pc, af, bc, de, hl, sp
fn registers(lib: &Library, core: Core) -> [u32; MAX_REGISTERS] {
    let (mut raw, mut out) = ([0; 10], [0; MAX_REGISTERS]);
    // SAFETY: `core` is live, and the library writes 10 numbers.
    unsafe { (lib.getregs)(core, raw.as_mut_ptr()) };
    out[0] = raw[0];
    for i in 0..4 {
        out[1 + i] = raw[1 + 2 * i] << 8 | raw[2 + 2 * i];
    }
    out[5] = raw[9];
    out
}

extern "C" fn on_exec(addr: u16) {
    // SAFETY: `frame` set this to a live console, and nothing else uses its `seen` meanwhile.
    let (Some(lib), Some(inner)) = (LIBRARY.get(), CURRENT.with(|c| unsafe { c.0.get().as_mut() })) else { return };
    let core = inner.core;
    let registers = || {
        let mut registers = registers(lib, core);
        registers[0] = addr.into(); // The core has already moved on.
        registers
    };
    inner.seen.on_exec(addr.into(), registers, |a| Some(unsafe { (lib.cpuread)(core, a as u16) }), || true);
}

extern "C" fn on_write(addr: u16) {
    // SAFETY: as above.
    let (Some(lib), Some(inner)) = (LIBRARY.get(), CURRENT.with(|c| unsafe { c.0.get().as_mut() })) else { return };
    let times = inner.seen.write_watches.iter().filter(|w| **w == u32::from(addr)).count();
    for _ in 0..times {
        let mut registers = registers(lib, inner.core);
        registers[0] = inner.seen.last_executed(); // The instruction that writes, not the next one.
        inner.seen.record(addr.into(), true, registers);
    }
}

impl GameBoy {
    /// Without a BIOS, this uses SameBoy's own replacement, like BizHawk.
    pub fn new(rom: &[u8], console: &str, bios: Option<Bios>) -> Result<Self> {
        if LIBRARY.get().is_none() {
            let handle = open_library(&setting("ACEKIT_SAMEBOY")?)?;
            // SAFETY: the types match SameBoy's BizHawk interface.
            let _ = LIBRARY.set(unsafe { Library::load(|name| libc::dlsym(handle, name.as_ptr())) }?);
        }
        let lib = LIBRARY.get().context("not loaded")?;
        let (model, boot) = if console == "DMG_B" { (0x002, "dmg_boot.bin") } else { (0x205, "cgb_boot.bin") };
        let boot = match bios {
            Some(bios) => {
                Console::get(console).context("unknown console")?.check_bios(bios)?;
                bios.files.to_vec()
            }
            None => std::fs::read(format!("{}/{boot}", setting("ACEKIT_GB_BOOTROMS")?))?,
        };
        // SAFETY: the library copies both files. The last two arguments match BizHawk's sync
        // settings: emulated clock, no bounce.
        let core = unsafe {
            (lib.create)(rom.as_ptr(), rom.len() as u32, boot.as_ptr(), boot.len() as u32, model, false, true)
        };
        ensure!(!core.is_null(), "the emulator rejected this ROM or BIOS");
        // SAFETY: `core` is live from here to `drop`.
        unsafe {
            (lib.setinputcallback)(core, on_input);
            (lib.setrumblecallback)(core, on_rumble);
            (lib.settracecallback)(core, on_exec);
        }
        Ok(Self { lib, inner: Box::new(Inner {
            core, seen: Observer::default(), pixels: vec![0; 256 * 224], audio: vec![0; 16384], audio_frames: 0,
        }) })
    }
}

// SAFETY, for all of the below: `core` is live, and the buffers have the sizes that BizHawk uses.
impl Emulator for GameBoy {
    fn specs(&self) -> &'static Specs {
        &SPECS
    }
    fn frame(&mut self, buttons: u64) {
        let buttons = buttons as u32; // No higher bits here.
        let inner: *mut Inner = &mut *self.inner;
        CURRENT.with(|c| c.0.set(inner));
        unsafe {
            if buttons & SPECS.power as u32 != 0 {
                (self.lib.reset)((*inner).core);
            }
            (self.lib.frameadvance)(
                (*inner).core, buttons & SPECS.keys as u32, 0, 0, (*inner).audio.as_mut_ptr(), &raw mut (*inner).audio_frames,
                (*inner).pixels.as_mut_ptr(), true, false);
        }
        CURRENT.with(|c| c.0.set(std::ptr::null_mut()));
        self.inner.seen.frame += 1;
    }
    fn cycles(&self) -> u64 {
        unsafe { (self.lib.getcyclecount)(self.inner.core) }
    }
    fn seen(&mut self) -> &mut Observer {
        &mut self.inner.seen
    }
    fn update(&mut self) {
        if !self.inner.seen.write_watches.is_empty() {
            unsafe { (self.lib.setmemorycallback)(self.inner.core, 1, on_write) };
        }
    }
    fn read(&mut self, addr: u32, out: &mut [u8]) {
        for (byte, i) in out.iter_mut().zip(0..) {
            *byte = unsafe { (self.lib.cpuread)(self.inner.core, addr.wrapping_add(i) as u16) };
        }
    }
    fn write(&mut self, addr: u32, data: &[u8]) {
        for (&byte, i) in data.iter().zip(0..) {
            unsafe { (self.lib.cpuwrite)(self.inner.core, addr.wrapping_add(i) as u16, byte) };
        }
    }
    fn registers(&mut self) -> [u32; MAX_REGISTERS] {
        registers(self.lib, self.inner.core)
    }
    fn save_state(&mut self) -> Result<Vec<u8>> {
        unsafe {
            let mut state = vec![0; (self.lib.statelen)(self.inner.core) as usize];
            (self.lib.savestate)(self.inner.core, state.as_mut_ptr());
            Ok(state)
        }
    }
    fn load_state(&mut self, state: &State) -> Result<()> {
        let failed = unsafe { (self.lib.loadstate)(self.inner.core, state.data.as_ptr(), state.data.len() as u32) };
        ensure!(failed == 0, "could not load state");
        unsafe { (self.lib.setcyclecount)(self.inner.core, state.cycles) };
        self.inner.seen.frame = state.frames;
        Ok(())
    }
    fn pixels(&self) -> &[u32] {
        &self.inner.pixels[..SPECS.width * SPECS.height]
    }
    fn audio(&self) -> &[i16] {
        &self.inner.audio[..self.inner.audio_frames as usize * 2]
    }
}

// SAFETY: a console may move between threads, as long as one at a time uses it.
unsafe impl Send for GameBoy {}

impl Drop for GameBoy {
    fn drop(&mut self) {
        unsafe { (self.lib.destroy)(self.inner.core) };
    }
}
