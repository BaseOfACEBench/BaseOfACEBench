//! NES: the QuickerNES library that ships with BizHawk, where it is called QuickNes.

use std::{ffi::{CStr, c_char, c_void}, sync::OnceLock};

use anyhow::{Context, Result, ensure};

use super::{Current, Emulator, MAX_REGISTERS, Observer, Specs, State, library, open_library, setting};

type Core = *mut c_void;
/// a, x, y, sp, pc, status, opcode
type OnExec = extern "C" fn(*const u32);

library!(Library, "qn_", {
    new: unsafe extern "C" fn() -> Core,
    delete: unsafe extern "C" fn(Core),
    loadines: unsafe extern "C" fn(Core, *const u8, i32) -> *const c_char,
    set_sample_rate: unsafe extern "C" fn(Core, i32) -> *const c_char,
    set_sprite_limit: unsafe extern "C" fn(Core, i32),
    emulate_frame: unsafe extern "C" fn(Core, u32, u32, u8, u8, u32) -> *const c_char,
    blit: unsafe extern "C" fn(Core, *mut u32, *const u32, i32, i32, i32, i32),
    get_default_colors: unsafe extern "C" fn() -> *const u8,
    read_audio: unsafe extern "C" fn(Core, *mut i16, i32) -> i32,
    reset: unsafe extern "C" fn(Core, i32),
    state_size: unsafe extern "C" fn(Core, *mut i32) -> *const c_char,
    state_save: unsafe extern "C" fn(Core, *mut u8, i32) -> *const c_char,
    state_load: unsafe extern "C" fn(Core, *const u8, i32) -> *const c_char,
    peek_prgbus: unsafe extern "C" fn(Core, i32) -> u8,
    poke_prgbus: unsafe extern "C" fn(Core, i32, u8),
    get_cpuregs: unsafe extern "C" fn(Core, *mut u32),
    set_tracecb: unsafe extern "C" fn(Core, Option<OnExec>),
});

static LIBRARY: OnceLock<Library> = OnceLock::new();

/// PPU cycles in one frame, as BizHawk counts them. The core doesn't report time inside a frame.
const FRAME: u64 = 655171;

/// BizHawk cuts off the top and bottom 8 lines, as televisions did.
pub static SPECS: Specs = Specs {
    width: 256, height: 224, clock: 39375000, fps: (39375000, FRAME as u32), keys: 0xFFFF, power: 0x20000,
};
const RESET: u32 = 0x10000;

pub struct Nes {
    lib: &'static Library,
    inner: Box<Inner>,
}

struct Inner {
    core: Core,
    seen: Observer,
    cycles: u64,
    colors: Vec<u32>,
    pixels: Vec<u32>,
    audio: Vec<i16>,
}

thread_local! {
    static CURRENT: Current<Inner> = const { Current::none() };
}

/// Work RAM repeats every $800 bytes.
fn canonical(addr: u32) -> u32 {
    let addr = addr & 0xFFFF;
    if addr < 0x2000 { addr & 0x7FF } else { addr }
}

/// The address that the instruction at `pc` writes to, apart from the stack.
fn written(pc: u32, x: u32, y: u32, read: impl Fn(u32) -> u32) -> Option<u32> {
    let (opcode, low) = (read(pc), read(pc.wrapping_add(1) & 0xFFFF));
    let word = || low | read(pc.wrapping_add(2) & 0xFFFF) << 8;
    let pointer = |at: u32| read(at & 0xFF) | read((at + 1) & 0xFF) << 8;
    let addr = match opcode {
        // Unofficial ones that read (NOP, LAX) or stay in registers have the same shapes.
        0x04 | 0x0C | 0x14 | 0x1C | 0x34 | 0x3C | 0x44 | 0x54 | 0x5C | 0x64 | 0x74 | 0x7C | 0x80 | 0x9A => return None,
        _ => match opcode & 0x1F {
            0x04..=0x07 => low,
            0x0C..=0x0F => word(),
            0x03 | 0x01 => pointer(low + x),
            0x13 | 0x11 => pointer(low) + y,
            // STX and SAX use y.
            0x14..=0x17 => (low + if matches!(opcode, 0x96 | 0x97) { y } else { x }) & 0xFF,
            0x1B | 0x19 => word() + y,
            0x1C..=0x1F => word() + if matches!(opcode, 0x9E | 0x9F) { y } else { x },
            _ => return None,
        },
    };
    let stores = matches!(opcode, 0x80..=0x9F);
    // Shifts, INC, DEC, and the unofficial instructions that combine them with something else.
    let modifies = matches!(opcode & 3, 2 | 3) && !matches!(opcode, 0xA0..=0xBF);
    (stores || modifies).then_some(addr & 0xFFFF)
}

/// pc, a, x, y, sp, p
fn registers(raw: &[u32; 6]) -> [u32; MAX_REGISTERS] {
    let mut out = [0; MAX_REGISTERS];
    out[..6].copy_from_slice(&[raw[4], raw[0], raw[1], raw[2], raw[3] & 0xFF, raw[5] & 0xFF]);
    out
}

extern "C" fn on_exec(data: *const u32) {
    // SAFETY: `frame` set this to a live console, and nothing else uses its `seen` meanwhile.
    let (Some(lib), Some(inner)) = (LIBRARY.get(), CURRENT.with(|c| unsafe { c.0.get().as_mut() })) else { return };
    // SAFETY: the library passes 7 numbers.
    let mut raw: [u32; 6] = unsafe { *data.cast() };
    // While it runs, the core keeps the stack pointer one higher.
    raw[3] = raw[3].wrapping_sub(1);
    let core = inner.core;
    let read = |addr: u32| unsafe { (lib.peek_prgbus)(core, addr as i32) };
    let pc = raw[4] & 0xFFFF;
    inner.seen.on_exec(canonical(pc), || registers(&raw), |a| Some(read(a)), || true);
    if inner.seen.write_watches.is_empty() {
        return;
    }
    let mut writes = written(pc, raw[1], raw[2], |a| read(a).into()).map(|a| (a, 1));
    let pushed = match read(pc) {
        0x48 | 0x08 => 1,
        0x20 => 2,
        0x00 => 3,
        _ => 0,
    };
    if pushed > 0 {
        writes = Some((0x100 + (raw[3] & 0xFF), pushed));
    }
    let Some((addr, count)) = writes else { return };
    for i in 0..count {
        let addr = if pushed > 0 { 0x100 + (addr.wrapping_sub(i) & 0xFF) } else { canonical(addr) };
        for _ in 0..inner.seen.write_watches.iter().filter(|w| **w == addr).count() {
            inner.seen.record(addr, true, registers(&raw));
        }
    }
}

fn check(error: *const c_char) -> Result<()> {
    // SAFETY: the library returns null or a fixed text.
    ensure!(error.is_null(), "the emulator failed: {}", unsafe { CStr::from_ptr(error) }.to_string_lossy());
    Ok(())
}

impl Nes {
    pub fn new(rom: &[u8]) -> Result<Self> {
        if LIBRARY.get().is_none() {
            let handle = open_library(&setting("ACEKIT_QUICKNES")?)?;
            // SAFETY: the types match BizHawk's interface to the library.
            let _ = LIBRARY.set(unsafe { Library::load(|name| libc::dlsym(handle, name.as_ptr())) }?);
        }
        let lib = LIBRARY.get().context("not loaded")?;
        // SAFETY: the library copies the ROM, and has 512 colors of 3 bytes.
        unsafe {
            let core = (lib.new)();
            ensure!(!core.is_null(), "the emulator did not start");
            let colors = std::slice::from_raw_parts((lib.get_default_colors)(), 512 * 3).as_chunks().0.iter()
                .map(|&[red, green, blue]| u32::from_be_bytes([0xFF, red, green, blue])).collect();
            let console = Self { lib, inner: Box::new(Inner {
                core, seen: Observer::default(), cycles: 0, colors, pixels: vec![0; 256 * 240], audio: vec![],
            }) };
            check((lib.loadines)(core, rom.as_ptr(), rom.len() as i32)).context("the emulator rejected this ROM")?;
            check((lib.set_sample_rate)(core, super::AUDIO_RATE as i32))?;
            (lib.set_sprite_limit)(core, 8);
            Ok(console)
        }
    }

    fn state_size(&self) -> i32 {
        let mut size = 0;
        unsafe { (self.lib.state_size)(self.inner.core, &raw mut size) };
        size
    }
}

// SAFETY, for all of the below: `core` is live, and the buffers have the sizes that BizHawk uses.
impl Emulator for Nes {
    fn specs(&self) -> &'static Specs {
        &SPECS
    }
    fn frame(&mut self, buttons: u64) {
        let buttons = buttons as u32; // No higher bits here.
        let inner: *mut Inner = &mut *self.inner;
        CURRENT.with(|c| c.0.set(inner));
        let mut mono = [0; 1024];
        // The bits that nobody drives read as 1, and 1 is the controller type for joypads.
        let pads = [buttons & 0xFF, buttons >> 8 & 0xFF].map(|pad| pad | 0xFFFFFF00);
        let samples = unsafe {
            let core = (*inner).core;
            if buttons & SPECS.power as u32 != 0 {
                (self.lib.reset)(core, 1);
            }
            if buttons & RESET != 0 {
                (self.lib.reset)(core, 0);
            }
            (self.lib.set_tracecb)(core, (*inner).seen.follows().then_some(on_exec as OnExec));
            (self.lib.emulate_frame)(core, pads[0], pads[1], 0, 0, 1);
            (self.lib.blit)(core, (*inner).pixels.as_mut_ptr(), (*inner).colors.as_ptr(), 0, 8, 0, 8);
            (self.lib.read_audio)(core, mono.as_mut_ptr(), mono.len() as i32)
        };
        CURRENT.with(|c| c.0.set(std::ptr::null_mut()));
        self.inner.audio.clear();
        self.inner.audio.extend(mono[..samples.max(0) as usize].iter().flat_map(|s| [*s, *s]));
        self.inner.cycles += FRAME;
        self.inner.seen.frame += 1;
    }
    fn cycles(&self) -> u64 {
        self.inner.cycles
    }
    fn seen(&mut self) -> &mut Observer {
        &mut self.inner.seen
    }
    fn update(&mut self) {}
    fn read(&mut self, addr: u32, out: &mut [u8]) {
        for (byte, i) in out.iter_mut().zip(0..) {
            *byte = unsafe { (self.lib.peek_prgbus)(self.inner.core, addr.wrapping_add(i) as i32) };
        }
    }
    fn write(&mut self, addr: u32, data: &[u8]) {
        for (&byte, i) in data.iter().zip(0..) {
            unsafe { (self.lib.poke_prgbus)(self.inner.core, addr.wrapping_add(i) as i32, byte) };
        }
    }
    fn registers(&mut self) -> [u32; MAX_REGISTERS] {
        let mut raw = [0; 6];
        unsafe { (self.lib.get_cpuregs)(self.inner.core, raw.as_mut_ptr()) };
        registers(&raw)
    }
    fn save_state(&mut self) -> Result<Vec<u8>> {
        let mut state = vec![0; self.state_size() as usize];
        check(unsafe { (self.lib.state_save)(self.inner.core, state.as_mut_ptr(), state.len() as i32) })?;
        Ok(state)
    }
    fn load_state(&mut self, state: &State) -> Result<()> {
        ensure!(state.data.len() == self.state_size() as usize, "could not load state");
        check(unsafe { (self.lib.state_load)(self.inner.core, state.data.as_ptr(), state.data.len() as i32) })?;
        (self.inner.cycles, self.inner.seen.frame) = (state.cycles, state.frames);
        Ok(())
    }
    fn pixels(&self) -> &[u32] {
        &self.inner.pixels[..SPECS.width * SPECS.height]
    }
    fn audio(&self) -> &[i16] {
        &self.inner.audio
    }
    fn canonical(&self, addr: u32) -> u32 {
        canonical(addr)
    }
}

// SAFETY: a console may move between threads, as long as one at a time uses it.
unsafe impl Send for Nes {}

impl Drop for Nes {
    fn drop(&mut self) {
        unsafe { (self.lib.delete)(self.inner.core) };
    }
}

#[cfg(test)]
mod tests {
    use super::written;

    #[test]
    fn knows_what_instructions_write_to() {
        let at = |code: &[u8]| {
            let read = |a: u32| match a {
                0x10 | 0x15 => 0x34, // A pointer to $1234 at $10, and at $15 for x = 5.
                0x11 | 0x16 => 0x12,
                _ => u32::from(*code.get(a.wrapping_sub(0x8000) as usize).unwrap_or(&0)),
            };
            written(0x8000, 5, 7, read)
        };
        for (code, addr) in [
            (&[0x85, 0x20][..], 0x20), (&[0x95, 0xFE], 0x03), (&[0x96, 0x20], 0x27), (&[0x8D, 0x00, 0x03], 0x300),
            (&[0x9D, 0x00, 0x03], 0x305), (&[0x99, 0x00, 0x03], 0x307), (&[0x81, 0x10], 0x1234), (&[0x91, 0x10], 0x123B),
            (&[0xE6, 0x20], 0x20), (&[0xCE, 0x00, 0x03], 0x300), (&[0x1E, 0x00, 0x03], 0x305), (&[0x8E, 0x00, 0x03], 0x300),
            (&[0x84, 0x20], 0x20), (&[0xC7, 0x20], 0x20), (&[0xFB, 0x00, 0x03], 0x307), (&[0x87, 0x20], 0x20),
        ] {
            assert_eq!(at(code), Some(addr), "{code:02X?}");
        }
        // Loads, comparisons, branches, register moves and jumps.
        for opcode in [0xA5, 0xB1, 0xBD, 0xBE, 0xA7, 0xBF, 0xC5, 0xE4, 0x24, 0x2C, 0xD0, 0x90, 0x0A, 0xCA, 0xEA, 0x8A, 0x9A,
            0x98, 0x88, 0x4C, 0x6C, 0x20, 0x60, 0xE9, 0xEB, 0x0B, 0x04, 0x5C, 0x69, 0xA2, 0x82, 0xC2, 0xE2, 0x89, 0x8B] {
            assert_eq!(at(&[opcode, 0x10, 0x03]), None, "{opcode:02X}");
        }
    }
}
