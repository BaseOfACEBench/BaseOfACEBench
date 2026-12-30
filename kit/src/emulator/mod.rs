//! The emulated consoles. Emulation goes through the same calls that BizHawk makes, so a movie
//! behaves the same here. This adds only observation: execution traces, watches, and the check
//! that a payload really ran.

use std::{cell::Cell, ffi::{CStr, CString, c_void}, io::Write, ptr::null_mut};

use anyhow::{Context, Result, bail};
use flate2::{Compression, Crc, write::ZlibEncoder};

pub mod genesis;
pub mod melonds;
pub mod mgba;
pub mod n64;
pub mod ngpc;
pub mod nyma;
pub mod pce;
pub mod psx;
pub mod quicknes;
pub mod sameboy;
pub mod saturn;
pub mod snes;
mod waterbox;
pub mod wonderswan;

pub const AUDIO_RATE: u32 = 44100;
pub const MAX_HITS: usize = 4096;
pub const MAX_WATCHES: usize = 16;
pub const MAX_REGISTERS: usize = 34;
const TRACE_LEN: usize = 65536;

/// The constants of one console.
pub struct Specs {
    pub width: usize,
    pub height: usize,
    /// How many of `cycles()` make a second.
    pub clock: u64,
    /// Frames per second, as a fraction.
    pub fps: (u32, u32),
    /// Which bits of an input mask are buttons, and which is Power.
    pub keys: u64,
    pub power: u64,
}

/// One watched instruction or write.
#[derive(Clone, Copy)]
pub struct Hit {
    pub write: bool,
    pub frame: u32,
    pub addr: u32,
    pub registers: [u32; MAX_REGISTERS],
}

pub struct State {
    pub data: Vec<u8>,
    pub cycles: u64,
    pub frames: u32,
}

pub trait Emulator: Send {
    fn specs(&self) -> &'static Specs;
    /// Run one frame with these buttons held (bits are listed in bk2.rs).
    fn frame(&mut self, buttons: u64);
    fn cycles(&self) -> u64;
    fn seen(&mut self) -> &mut Observer;
    /// Called after `seen` changed what it watches.
    fn update(&mut self);
    /// Memory without side effects.
    fn read(&mut self, addr: u32, out: &mut [u8]);
    /// For research only: a graded replay never calls this.
    fn write(&mut self, addr: u32, data: &[u8]);
    fn registers(&mut self) -> [u32; MAX_REGISTERS];
    fn save_state(&mut self) -> Result<Vec<u8>>;
    fn load_state(&mut self, state: &State) -> Result<()>;
    /// `width` x `height` pixels of B, G, R and one unused byte.
    fn pixels(&self) -> &[u32];
    /// The last frame's sound: 16-bit stereo samples at AUDIO_RATE.
    fn audio(&self) -> &[i16];
    /// The address as `Observer` sees it, where memory is repeated.
    fn canonical(&self, addr: u32) -> u32 {
        addr
    }
    fn before_fork(&mut self) -> Result<()> {
        Ok(())
    }
    fn in_child(&mut self) -> Result<()> {
        Ok(())
    }

    fn play(&mut self, inputs: &[u64]) {
        for &mask in inputs {
            self.frame(mask);
        }
    }
    /// Emulated time since power-on.
    fn nanoseconds(&self) -> u64 {
        (self.cycles() as u128 * 1_000_000_000 / self.specs().clock as u128) as u64
    }
    fn watch_payload(&mut self, addr: u32, payload: &[u8]) {
        let addr = self.canonical(addr);
        let seen = self.seen();
        (seen.payload_addr, seen.payload, seen.entered) = (addr, payload.to_vec(), false);
        self.update();
    }
    /// Record a hit whenever the instruction at `addr` is about to run, or the CPU writes to it.
    fn watch(&mut self, addr: u32, write: bool) -> Result<()> {
        let addr = self.canonical(addr);
        let seen = self.seen();
        let list = if write { &mut seen.write_watches } else { &mut seen.exec_watches };
        if list.len() >= MAX_WATCHES {
            bail!("too many watches");
        }
        list.push(addr);
        self.update();
        Ok(())
    }
    fn set_tracing(&mut self, on: bool) {
        self.seen().tracing = on;
        self.update();
    }
}

/// What the emulators report while they run.
pub struct Observer {
    pub frame: u32,
    pub entered: bool,
    pub tracing: bool,
    /// Added to addresses in the trace, to tell processors apart.
    trace_mark: u32,
    payload_addr: u32,
    payload: Vec<u8>,
    exec_watches: Vec<u32>,
    write_watches: Vec<u32>,
    hits: Vec<Hit>,
    trace: Box<[u32]>,
    executed: usize,
}

impl Default for Observer {
    fn default() -> Self {
        Self {
            frame: 0, entered: false, tracing: false, trace_mark: 0, payload_addr: 0, payload: vec![], exec_watches: vec![],
            write_watches: vec![], hits: Vec::with_capacity(MAX_HITS), // Never grows during a callback.
            trace: vec![0; TRACE_LEN].into(), executed: 0,
        }
    }
}

impl Observer {
    /// Whether something needs `on_exec`, which slows emulation.
    fn follows(&self) -> bool {
        self.tracing || !self.exec_watches.is_empty() || !self.payload.is_empty()
    }

    /// Before each instruction. `registers` and `read` ask the emulator.
    #[inline]
    fn on_exec(&mut self, addr: u32, registers: impl Fn() -> [u32; MAX_REGISTERS], read: impl Fn(u32) -> Option<u8>,
               valid: impl Fn() -> bool) {
        self.trace[self.executed % TRACE_LEN] = addr | self.trace_mark;
        self.executed += 1;
        for i in 0..self.exec_watches.len() {
            if self.exec_watches[i] == addr {
                self.record(addr, false, registers());
            }
        }
        if addr == self.payload_addr && !self.entered && !self.payload.is_empty() {
            let intact = self.payload.iter().zip(0..).all(|(&byte, i)| read(addr.wrapping_add(i)) == Some(byte));
            self.entered = intact && valid();
        }
    }

    fn record(&mut self, addr: u32, write: bool, registers: [u32; MAX_REGISTERS]) {
        if self.hits.len() < MAX_HITS {
            self.hits.push(Hit { write, frame: self.frame, addr, registers });
        }
    }

    /// Hits since the last call, oldest first.
    pub fn take_hits(&mut self) -> Vec<Hit> {
        std::mem::replace(&mut self.hits, Vec::with_capacity(MAX_HITS))
    }

    fn last_executed(&self) -> u32 {
        self.trace[self.executed.wrapping_sub(1) % TRACE_LEN]
    }

    /// Addresses of the most recently executed instructions, oldest first.
    pub fn trace(&self, count: usize) -> Vec<u32> {
        let count = count.min(TRACE_LEN).min(self.executed);
        (self.executed - count..self.executed).map(|i| self.trace[i % TRACE_LEN]).collect()
    }
}

/// The current screen as a PNG picture.
pub fn screenshot(console: &dyn Emulator) -> Vec<u8> {
    let Specs { width, height, .. } = *console.specs();
    let mut rows = ZlibEncoder::new(vec![], Compression::default());
    for row in console.pixels().chunks_exact(width) {
        let row: Vec<u8> = std::iter::once(0).chain(row.iter().flat_map(|p| {
            let [blue, green, red, _] = p.to_le_bytes();
            [red, green, blue]
        })).collect();
        rows.write_all(&row).expect("writing to memory");
    }
    let mut header = [width as u32, height as u32].map(u32::to_be_bytes).concat();
    header.extend([8, 2, 0, 0, 0]); // 8 bits each of red, green and blue.
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    for (name, data) in [(b"IHDR", header), (b"IDAT", rows.finish().expect("writing to memory")), (b"IEND", vec![])] {
        let body = [&name[..], &data].concat();
        let mut crc = Crc::new();
        crc.update(&body);
        png.extend((data.len() as u32).to_be_bytes());
        png.extend(body);
        png.extend(crc.sum().to_be_bytes());
    }
    png
}

/// Which console is running. The emulators' callbacks don't say.
struct Current<T>(Cell<*mut T>);

impl<T> Current<T> {
    const fn none() -> Self {
        Self(Cell::new(null_mut()))
    }
}

/// Open a library, or explain why not.
pub(crate) fn open_library(path: &str) -> Result<*mut c_void> {
    let name = CString::new(path)?;
    // SAFETY: plain calls with a valid string. The libraries come from our own packages.
    unsafe {
        // The cores use the maths library without saying so.
        libc::dlopen(c"libm.so.6".as_ptr(), libc::RTLD_NOW | libc::RTLD_GLOBAL);
        let handle = libc::dlopen(name.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL);
        if handle.is_null() {
            bail!("could not load {path}: {}", CStr::from_ptr(libc::dlerror()).to_string_lossy());
        }
        Ok(handle)
    }
}

fn setting(name: &str) -> Result<String> {
    std::env::var(name).with_context(|| format!("{name} is not set"))
}

/// A struct with the functions of a library, by name.
macro_rules! library {
    ($name:ident, $prefix:literal, { $($function:ident: $type:ty,)* }) => {
        #[allow(non_snake_case, private_interfaces)]
        pub struct $name { $(pub $function: $type,)* }
        impl $name {
            /// `find` returns the address of a name, or null.
            ///
            /// # Safety
            /// The functions must have the types given here.
            pub unsafe fn load(find: impl Fn(&std::ffi::CStr) -> *mut std::ffi::c_void) -> anyhow::Result<Self> {
                Ok(Self { $($function: {
                    let name = concat!($prefix, stringify!($function), "\0");
                    let address = find(std::ffi::CStr::from_bytes_with_nul(name.as_bytes())?);
                    anyhow::ensure!(!address.is_null(), "missing {}", name);
                    unsafe { std::mem::transmute::<*mut std::ffi::c_void, $type>(address) }
                },)* })
            }
        }
    };
}
pub(crate) use library;
