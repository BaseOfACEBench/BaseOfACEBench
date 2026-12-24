//! Genesis: the Genesis Plus GX core that ships with BizHawk.
//!
//! BizHawk ships this core in "Waterbox" form: a program that runs inside a host library, which gives
//! it the same memory layout and starting state every time. The host is what this file talks to. Its
//! interface is described in BizHawk's WaterboxHostNative.cs, and the core's in GPGX.cs and LibGPGX.cs.
//!
//! Addresses are the 68000's. The sound processor, a Z80, can't be watched. A write watch also
//! reports writes that start up to 3 bytes before the address, as the core doesn't say how long a
//! write is.

use std::{
    ffi::{CStr, c_char, c_void},
    ptr::{null, null_mut},
    sync::OnceLock,
};

use anyhow::{Context, Result, bail, ensure};

use super::{Current, Emulator, MAX_REGISTERS, Observer, Specs, State, library, open_library, setting};

const FRAME_CLOCKS: u64 = 3420 * 262; // Of the 53.693175 MHz master clock, for NTSC.
const KEY_RESET: u32 = 0x100;

#[repr(C)]
struct Answer {
    error: [c_char; 1024],
    data: usize,
}
#[repr(C)]
struct Layout {
    sbrk: usize,
    sealed: usize,
    invisible: usize,
    plain: usize,
    mmap: usize,
}
type Host = *mut c_void;
type Reader = extern "C" fn(*mut c_void, *mut u8, usize) -> isize;
type Writer = extern "C" fn(*mut c_void, *const u8, usize) -> i32;

library!(Waterbox, "wbx_", {
    create_host: unsafe extern "C" fn(*const Layout, *const c_char, Reader, *mut c_void, *mut Answer),
    destroy_host: unsafe extern "C" fn(Host, *mut Answer),
    activate_host: unsafe extern "C" fn(Host, *mut Answer),
    deactivate_host: unsafe extern "C" fn(Host, *mut Answer),
    get_proc_addr: unsafe extern "C" fn(Host, *const c_char, *mut Answer),
    get_callback_addr: unsafe extern "C" fn(Host, *mut c_void, usize, *mut Answer),
    seal: unsafe extern "C" fn(Host, *mut Answer),
    save_state: unsafe extern "C" fn(Host, Writer, *mut c_void, *mut Answer),
    load_state: unsafe extern "C" fn(Host, Reader, *mut c_void, *mut Answer),
    set_always_evict_blocks: unsafe extern "C" fn(u8),
});

#[repr(C)]
#[derive(Default)]
struct Settings {
    backdrop: u32,
    region: i32,
    force_vdp: i32,
    low_pass_range: u16,
    low_freq: i16,
    high_freq: i16,
    low_gain: i16,
    mid_gain: i16,
    high_gain: i16,
    filter: u8,
    port_a: u8,
    port_b: u8,
    six_button: u8,
    force_sram: u8,
    sms_fm: u8,
    genesis_fm: u8,
    sprites_on_top: u8,
    load_bios: u8,
    overscan: u8,
    gg_extra: u8,
}
#[repr(C)]
#[derive(Default)]
struct Input {
    system: [u8; 2],
    dev: [u8; 8],
    pad: [u16; 8],
    analog: [i16; 16],
    x: i32,
    y: i32,
}
#[repr(C)]
#[derive(Clone, Copy)]
struct Register {
    value: u32,
    name: *const c_char,
}

library!(Core, "gpgx_", {
    init: unsafe extern "C" fn(*const c_char, *mut c_void, *mut Settings) -> i32,
    advance: unsafe extern "C" fn(),
    reset: unsafe extern "C" fn(i32),
    get_control: unsafe extern "C" fn(*mut Input, i32) -> i32,
    put_control: unsafe extern "C" fn(*mut Input, i32) -> i32,
    get_video: unsafe extern "C" fn(*mut i32, *mut i32, *mut i32, *mut *mut c_void),
    get_audio: unsafe extern "C" fn(*mut i32, *mut *mut c_void),
    get_memdom: unsafe extern "C" fn(i32, *mut *mut c_void, *mut i32) -> *const c_char,
    peek_m68k_bus: unsafe extern "C" fn(u32) -> u8,
    write_m68k_bus: unsafe extern "C" fn(u32, u32),
    getregs: unsafe extern "C" fn(*mut Register) -> i32,
    set_mem_callback: unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void),
    set_draw_mask: unsafe extern "C" fn(i32),
    set_sprite_limit_enabled: unsafe extern "C" fn(i32),
    invalidate_pattern_cache: unsafe extern "C" fn(),
});

/// The host library, and the core that it runs.
static WATERBOX: OnceLock<(Waterbox, Vec<u8>)> = OnceLock::new();

pub static SPECS: Specs = Specs {
    width: 320, height: 224, clock: 53_693_175, fps: (53_693_175, 3420 * 262), keys: 0x1FF, power: 0x200,
};

/// Registers are d0-d7, a0-a6, sp, pc and sr.
pub struct Genesis {
    wbx: &'static Waterbox,
    rom: Vec<u8>,
    /// Taken only while the console is rebuilt.
    inner: Option<Box<Inner>>,
    input: Input,
    /// What the child of a fork starts from.
    saved: Vec<u8>,
    frames: u64,
    pixels: Vec<u32>,
    audio: Vec<i16>,
}

struct Inner {
    host: Host,
    core: Core,
    exec: *mut c_void,
    write: *mut c_void,
    /// Only readable while the host is active.
    ram: *const u8,
    seen: Observer,
}

thread_local! {
    static CURRENT: Current<Inner> = const { Current::none() };
    static ROM: Current<Vec<u8>> = const { Current::none() };
}

/// Do a call of the host library, which reports errors as text.
fn call(call: impl FnOnce(*mut Answer)) -> Result<usize> {
    let mut answer = Answer { error: [0; 1024], data: 0 };
    call(&mut answer);
    if answer.error[0] != 0 {
        // SAFETY: the library ends its text with a zero.
        bail!("{}", unsafe { CStr::from_ptr(answer.error.as_ptr()) }.to_string_lossy());
    }
    Ok(answer.data)
}

/// Run something while the console's memory is there.
fn active<T>(wbx: &Waterbox, host: Host, work: impl FnOnce() -> T) -> T {
    // SAFETY: `host` is live.
    call(|r| unsafe { (wbx.activate_host)(host, r) }).expect("activating the console");
    let result = work();
    call(|r| unsafe { (wbx.deactivate_host)(host, r) }).expect("deactivating the console");
    result
}

extern "C" fn read_from(user: *mut c_void, out: *mut u8, count: usize) -> isize {
    // SAFETY: `user` is the slice that we passed with this function.
    unsafe {
        let rest = &mut *user.cast::<&[u8]>();
        let count = count.min(rest.len());
        out.copy_from_nonoverlapping(rest.as_ptr(), count);
        *rest = &rest[count..];
        count as isize
    }
}
extern "C" fn write_to(user: *mut c_void, data: *const u8, count: usize) -> i32 {
    // SAFETY: `user` is the vector that we passed with this function.
    unsafe { (*user.cast::<Vec<u8>>()).extend_from_slice(std::slice::from_raw_parts(data, count)) };
    0
}

/// Work RAM is 64 KiB, repeated from $E00000 to $FFFFFF. Name it as $FFxxxx.
fn canonical(addr: u32) -> u32 {
    let addr = addr & 0xFF_FFFF;
    if addr >= 0xE0_0000 { addr | 0xFF_0000 } else { addr }
}

fn registers(core: &Core) -> [u32; MAX_REGISTERS] {
    let (mut raw, mut out) = ([Register { value: 0, name: null() }; 64], [0; MAX_REGISTERS]);
    // SAFETY: the host is active, and the core has fewer than 64 registers.
    unsafe { (core.getregs)(raw.as_mut_ptr()) }; // a0-a7, d0-d7, pc, sr, ...
    for i in 0..8 {
        (out[i], out[8 + i]) = (raw[8 + i].value, raw[i].value);
    }
    (out[16], out[17]) = (raw[16].value & 0xFF_FFFF, raw[17].value);
    out
}

/// Before each instruction of the 68000.
extern "C" fn on_exec(addr: u32, value: u32) -> u32 {
    // SAFETY: `frame` set this to a live console, and nothing else uses its `seen` meanwhile.
    if let Some(Inner { core, ram, seen, .. }) = CURRENT.with(|c| unsafe { c.0.get().as_mut() }) {
        let read = |a: u32| Some(unsafe { *ram.add((a as usize & 0xFFFF) ^ 1) });
        seen.on_exec(canonical(addr), || registers(core), read, || true);
    }
    value
}

/// Before each write by the 68000.
extern "C" fn on_write(addr: u32, value: u32) -> u32 {
    // SAFETY: as above.
    if let Some(Inner { core, seen, .. }) = CURRENT.with(|c| unsafe { c.0.get().as_mut() }) {
        let addr = canonical(addr);
        if seen.write_watches.iter().any(|w| w.wrapping_sub(addr) < 4) {
            seen.record(addr, true, registers(core));
        }
    }
    value
}

extern "C" fn load_file(name: *const c_char, out: *mut u8, max: i32) -> i32 {
    // SAFETY: `start` set this to a live ROM, and the core gives a buffer of `max` bytes.
    unsafe {
        match ROM.with(|r| r.0.get().as_ref()) {
            Some(rom) if CStr::from_ptr(name) == c"PRIMARY_ROM" && rom.len() <= max as usize => {
                out.copy_from_nonoverlapping(rom.as_ptr(), rom.len());
                rom.len() as i32
            }
            _ => 0,
        }
    }
}

/// Hide what the host and core print. The grader's report goes to stdout.
fn quietly<T>(work: impl FnOnce() -> T) -> T {
    // SAFETY: plain calls on file descriptors that are ours.
    unsafe {
        libc::fflush(null_mut());
        let (out, err) = (libc::dup(1), libc::dup(2));
        let quiet = libc::open(c"/dev/null".as_ptr(), libc::O_WRONLY);
        libc::dup2(quiet, 1);
        libc::dup2(quiet, 2);
        let result = work();
        libc::fflush(null_mut());
        libc::dup2(out, 1);
        libc::dup2(err, 2);
        for fd in [out, err, quiet] {
            libc::close(fd);
        }
        result
    }
}

impl Inner {
    /// Following every instruction is slow, so do it only when something needs it.
    fn set_callbacks(&self) {
        let write = if self.seen.write_watches.is_empty() { null_mut() } else { self.write };
        let exec = if self.seen.follows() { self.exec } else { null_mut() };
        // SAFETY: the host is active, and both are addresses that it gave us.
        unsafe { (self.core.set_mem_callback)(null_mut(), write, exec) };
    }

    /// Start the core as BizHawk does. Every setting here must match bk2.rs.
    fn start(wbx: &'static Waterbox, file: &[u8], rom: &mut Vec<u8>, seen: Observer, input: &mut Input) -> Result<Box<Self>> {
        let layout = Layout { sbrk: 512 << 10, sealed: 4096 << 10, invisible: 4096 << 10, plain: 4096 << 10, mmap: 1024 << 10 };
        let mut rest = file;
        // SAFETY: `rest` outlives the call, which reads the whole file.
        let host = call(|r| unsafe {
            (wbx.create_host)(&layout, c"gpgx.wbx".as_ptr(), read_from, (&raw mut rest).cast(), r)
        })? as Host;
        let started = active(wbx, host, || Self::start_core(wbx, host, rom, seen, input));
        if started.is_err() {
            let _ = call(|r| unsafe { (wbx.destroy_host)(host, r) });
        }
        started
    }

    fn start_core(wbx: &'static Waterbox, host: Host, rom: &mut Vec<u8>, seen: Observer, input: &mut Input) -> Result<Box<Self>> {
        // SAFETY: the host is active. The types match the core's interface.
        unsafe {
            let find = |name: &CStr| call(|r| (wbx.get_proc_addr)(host, name.as_ptr(), r)).unwrap_or(0) as *mut c_void;
            let core = Core::load(find)?;
            let functions = [load_file as *mut c_void, on_exec as *mut c_void, on_write as *mut c_void];
            let mut thunks = [null_mut(); 3];
            for (i, function) in functions.into_iter().enumerate() {
                thunks[i] = call(|r| (wbx.get_callback_addr)(host, function, i, r))? as *mut c_void;
            }
            let mut settings = Settings {
                backdrop: 0xFFFF_00FF, region: 1 /* USA */, low_pass_range: 0x6666, low_freq: 880, high_freq: 5000,
                low_gain: 100, mid_gain: 100, high_gain: 100, filter: 1 /* low pass */, port_a: 1 /* gamepad */,
                port_b: 0 /* nothing */, sms_fm: 1, ..Settings::default()
            };
            ROM.with(|r| r.0.set(rom));
            let ok = (core.init)(c"GEN".as_ptr(), thunks[0], &mut settings);
            ROM.with(|r| r.0.set(null_mut()));
            ensure!(ok != 0, "the core did not start");
            call(|r| (wbx.seal)(host, r))?;
            let (mut ram, mut size) = (null_mut(), 0);
            let name = (core.get_memdom)(0, &mut ram, &mut size);
            ensure!(!name.is_null() && CStr::from_ptr(name) == c"68K RAM" && size == 0x10000, "no work RAM");
            ensure!((core.get_control)(input, size_of::<Input>() as i32) != 0, "no controllers");
            (core.set_draw_mask)(15);
            (core.set_sprite_limit_enabled)(1);
            let inner = Box::new(Self { host, core, exec: thunks[1], write: thunks[2], ram: ram.cast(), seen });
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
            unsafe {
                (self.core.invalidate_pattern_cache)();
                (self.core.set_draw_mask)(15);
                (self.core.set_sprite_limit_enabled)(1);
            }
        });
        Ok(())
    }
}

impl Genesis {
    pub fn new(rom: &[u8]) -> Result<Self> {
        if WATERBOX.get().is_none() {
            let folder = setting("ACEKIT_GPGX")?;
            let handle = open_library(&format!("{folder}/libwaterboxhost.so"))?;
            // SAFETY: the types match the host's interface.
            let wbx = unsafe { Waterbox::load(|name| libc::dlsym(handle, name.as_ptr())) }?;
            unsafe { (wbx.set_always_evict_blocks)(0) };
            let _ = WATERBOX.set((wbx, std::fs::read(format!("{folder}/gpgx.wbx"))?));
        }
        let (wbx, file) = WATERBOX.get().context("not loaded")?;
        let (mut rom, mut input) = (rom.to_vec(), Input::default());
        let inner = quietly(|| Inner::start(wbx, file, &mut rom, Observer::default(), &mut input))
            .context("the emulator rejected this ROM or BIOS")?;
        Ok(Self {
            wbx, rom, inner: Some(inner), input, saved: vec![], frames: 0,
            pixels: vec![0; SPECS.width * SPECS.height], audio: vec![],
        })
    }

    fn inner(&self) -> &Inner {
        self.inner.as_ref().expect("the console is gone")
    }
}

// SAFETY, for all of the below: `host` is live, and active while the core is called.
impl Emulator for Genesis {
    fn specs(&self) -> &'static Specs {
        &SPECS
    }
    fn frame(&mut self, buttons: u32) {
        let inner: *mut Inner = &mut **self.inner.as_mut().expect("the console is gone");
        let (wbx, host) = (self.wbx, unsafe { (*inner).host });
        CURRENT.with(|c| c.0.set(inner));
        active(wbx, host, || unsafe {
            let core = &raw const (*inner).core;
            if buttons & KEY_RESET != 0 {
                ((*core).reset)(0);
            }
            if buttons & SPECS.power != 0 {
                ((*core).reset)(1);
            }
            self.input.pad[0] = (buttons & 0xFF) as u16; // Our bits are in the core's own order.
            ((*core).put_control)(&mut self.input, size_of::<Input>() as i32);
            ((*core).advance)();

            let (mut w, mut h, mut pitch, mut count, mut data) = (0, 0, 0, 0, null_mut());
            ((*core).get_video)(&mut w, &mut h, &mut pitch, &mut data);
            // Games use 256 or 320 columns. Center the narrow mode, and skip every other line of
            // interlaced pictures.
            self.pixels.fill(0);
            let skip = if h > 240 { 2 } else { 1 };
            let rows = (h as usize / skip).min(SPECS.height);
            let columns = (w as usize).min(SPECS.width);
            for y in 0..rows {
                let start = (y + (SPECS.height - rows) / 2) * SPECS.width + (SPECS.width - columns) / 2;
                let row = data.cast::<u8>().add(y * skip * pitch as usize).cast::<u32>();
                self.pixels[start..start + columns].copy_from_slice(std::slice::from_raw_parts(row, columns));
            }
            ((*core).get_audio)(&mut count, &mut data);
            self.audio.clear();
            self.audio.extend_from_slice(std::slice::from_raw_parts(data.cast(), count.clamp(0, 2048) as usize * 2));
        });
        CURRENT.with(|c| c.0.set(null_mut()));
        self.frames += 1;
        self.seen().frame += 1;
    }
    /// In master clocks. BizHawk also counts whole frames.
    fn cycles(&self) -> u64 {
        self.frames * FRAME_CLOCKS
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
    /// Hardware registers read as $FF.
    fn read(&mut self, addr: u32, out: &mut [u8]) {
        active(self.wbx, self.inner().host, || {
            for (byte, i) in out.iter_mut().zip(0..) {
                *byte = unsafe { (self.inner().core.peek_m68k_bus)(addr.wrapping_add(i)) };
            }
        });
    }
    fn write(&mut self, addr: u32, data: &[u8]) {
        active(self.wbx, self.inner().host, || {
            for (&byte, i) in data.iter().zip(0..) {
                unsafe { (self.inner().core.write_m68k_bus)(addr.wrapping_add(i), byte.into()) };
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
        self.frames = state.cycles / FRAME_CLOCKS;
        self.seen().frame = state.frames;
        Ok(())
    }
    fn pixels(&self) -> &[u32] {
        &self.pixels
    }
    fn audio(&self) -> &[i16] {
        &self.audio
    }

    // The host keeps the console in memory that a fork shares rather than copies, so parent and
    // child would both change it. So the child rebuilds its own console, from a state.
    fn before_fork(&mut self) -> Result<()> {
        self.saved = self.save_state().context("could not save the console before a fork")?;
        Ok(())
    }
    fn in_child(&mut self) -> Result<()> {
        let old = self.inner.take().context("the console is gone")?;
        call(|r| unsafe { (self.wbx.destroy_host)(old.host, r) })?;
        let (_, file) = WATERBOX.get().context("not loaded")?;
        let inner = quietly(|| Inner::start(self.wbx, file, &mut self.rom, old.seen, &mut self.input))?;
        inner.load(self.wbx, &self.saved)?;
        self.inner = Some(inner);
        Ok(())
    }
}

// SAFETY: a console may move between threads, as long as one at a time uses it.
unsafe impl Send for Genesis {}

impl Drop for Genesis {
    fn drop(&mut self) {
        if let Some(inner) = self.inner.take() {
            let _ = call(|r| unsafe { (self.wbx.destroy_host)(inner.host, r) });
        }
    }
}
