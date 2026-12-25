//! Minimal headless libretro host, used to cross-check on an independent emulator.
//!
//! Cores keep global state, so this is for a process of its own.

use std::{
    ffi::{CStr, CString, c_char, c_uint, c_void},
    ptr::null,
    sync::{OnceLock, atomic::{AtomicU32, Ordering}},
};

use anyhow::{Result, ensure};

use crate::emulator::{library, open_library};

#[repr(C)]
struct GameInfo {
    path: *const c_char,
    data: *const u8,
    size: usize,
    meta: *const c_char,
}
#[repr(C)]
struct Variable {
    key: *const c_char,
    value: *const c_char,
}

type Batch = extern "C" fn(*const i16, usize) -> usize;
type Video = extern "C" fn(*const c_void, c_uint, c_uint, usize);

library!(Library, "retro_", {
    set_environment: unsafe extern "C" fn(extern "C" fn(c_uint, *mut c_void) -> bool),
    set_video_refresh: unsafe extern "C" fn(Video),
    set_audio_sample: unsafe extern "C" fn(extern "C" fn(i16, i16)),
    set_audio_sample_batch: unsafe extern "C" fn(Batch),
    set_input_poll: unsafe extern "C" fn(extern "C" fn()),
    set_input_state: unsafe extern "C" fn(extern "C" fn(c_uint, c_uint, c_uint, c_uint) -> i16),
    init: unsafe extern "C" fn(),
    load_game: unsafe extern "C" fn(*const GameInfo) -> bool,
    run: unsafe extern "C" fn(),
    get_memory_data: unsafe extern "C" fn(c_uint) -> *const u8,
    get_memory_size: unsafe extern "C" fn(c_uint) -> usize,
});

const SYSTEM_RAM: c_uint = 2;

/// The bit of our input masks for each libretro joypad button: b, y, select, start, up, down, left, right, a.
pub type Bits = [Option<u32>; 9];
pub const GAME_BOY: Bits = [Some(5), None, Some(6), Some(7), Some(2), Some(3), Some(1), Some(0), Some(4)];
/// The second player's buttons are 8 bits higher.
pub const NES: Bits = [Some(1), None, Some(2), Some(3), Some(4), Some(5), Some(6), Some(7), Some(0)];

struct Setup {
    players: u32,
    bits: Bits,
    folder: CString,
    options: Vec<(CString, CString)>,
}
static SETUP: OnceLock<Setup> = OnceLock::new();
static KEYS: AtomicU32 = AtomicU32::new(0);

extern "C" fn environment(command: c_uint, data: *mut c_void) -> bool {
    let Some(setup) = SETUP.get() else { return false };
    // SAFETY: libretro.h says what `data` points to for each command.
    unsafe {
        match command {
            9 | 31 => *data.cast::<*const c_char>() = setup.folder.as_ptr(), // System and save directory.
            3 => *data.cast::<bool>() = true,                                // Can repeat frames.
            10 => {}                                                        // Pixel format.
            15 => {
                let variable = &mut *data.cast::<Variable>();
                let key = CStr::from_ptr(variable.key);
                let Some((_, value)) = setup.options.iter().find(|(k, _)| k.as_c_str() == key) else { return false };
                variable.value = value.as_ptr();
            }
            _ => return false,
        }
    }
    true
}
extern "C" fn video(_: *const c_void, _: c_uint, _: c_uint, _: usize) {}
extern "C" fn sample(_: i16, _: i16) {}
extern "C" fn batch(_: *const i16, count: usize) -> usize {
    count
}
extern "C" fn poll() {}
extern "C" fn input(port: c_uint, device: c_uint, _: c_uint, button: c_uint) -> i16 {
    let Some(setup) = SETUP.get() else { return 0 };
    match setup.bits.get(button as usize) {
        Some(Some(bit)) if port < setup.players && device == 1 => (KEYS.load(Ordering::Relaxed) >> (bit + 8 * port) & 1) as i16,
        _ => 0,
    }
}

/// Play a movie from power-on. Returns the console's work RAM at the end.
pub fn play(core: &str, rom: &[u8], file: &str, bits: Bits, players: u32, options: &[(&str, &str)],
            inputs: impl Iterator<Item = u32>) -> Result<Vec<u8>> {
    let folder = tempfile::tempdir()?;
    let options = options.iter().map(|(k, v)| Ok((CString::new(*k)?, CString::new(*v)?))).collect::<Result<_>>()?;
    // Some cores want the ROM in memory, and others open the file.
    let path = folder.path().join(file);
    std::fs::write(&path, rom)?;
    let file = CString::new(path.as_os_str().as_encoded_bytes())?;
    let setup = Setup { players, bits, folder: CString::new(folder.path().as_os_str().as_encoded_bytes())?, options };
    ensure!(SETUP.set(setup).is_ok(), "one core per process");
    let handle = open_library(core)?;
    // SAFETY: the types match libretro.h, and `rom` outlives the calls.
    unsafe {
        let core = Library::load(|name| libc::dlsym(handle, name.as_ptr()))?;
        (core.set_environment)(environment);
        (core.init)(); // Mesen crashes if the others come first.
        (core.set_video_refresh)(video);
        (core.set_audio_sample)(sample);
        (core.set_audio_sample_batch)(batch);
        (core.set_input_poll)(poll);
        (core.set_input_state)(input);
        let info = GameInfo { path: file.as_ptr(), data: rom.as_ptr(), size: rom.len(), meta: null() };
        ensure!((core.load_game)(&info), "the core rejected the ROM");
        for mask in inputs {
            KEYS.store(mask, Ordering::Relaxed);
            (core.run)();
        }
        let (ram, size) = ((core.get_memory_data)(SYSTEM_RAM), (core.get_memory_size)(SYSTEM_RAM));
        ensure!(!ram.is_null(), "the core has no work RAM");
        Ok(std::slice::from_raw_parts(ram, size).to_vec())
    }
}
