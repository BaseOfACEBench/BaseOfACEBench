//! BizHawk's cores from Mednafen, which it calls Nyma. All have the same interface, which is in BizHawk's NymaCore.cs
//! and LibNymaCore.cs. Ours have a patch that reports what the CPU does: see nix/nyma.nix.
//!
//! They run inside BizHawk's Waterbox: see waterbox.rs.

use std::{
    cell::Cell,
    ffi::{CStr, c_char, c_void},
    ptr::{null, null_mut},
    sync::Mutex,
};

use anyhow::{Context, Result, ensure};

use super::{Current, Emulator, MAX_REGISTERS, Observer, Specs, State, library, setting};
use super::waterbox::{Host, Layout, Waterbox, active, call, load_host, on_new_stack, quietly, read_from, write_to};
use crate::disc::{Disc, FULL_SECTOR, Toc};

/// 2010-01-01, when BizHawk's clock starts.
const START_TIME: i64 = 1_262_304_000;
/// Makes the core stretch every line to the same width.
pub const FLAG_CONSTANT_SIZE: i32 = 4;
pub const FLAG_OPEN: i32 = 8;
pub const FLAG_CLOSE: i32 = 16;
pub const COMMAND_RESET: i32 = 1;
pub const COMMAND_POWER: i32 = 2;
/// One frame's sound at most.
const MAX_SAMPLES: usize = 22050;
/// At least as many as any core here writes.
const RAW_REGISTERS: usize = 64;

/// What the core gets for one frame.
pub struct Input {
    /// For all ports, one after the other, in the core's own order.
    pub pads: [u8; 256],
    pub flags: i32,
    pub command: i32,
    /// The disc that goes in when the tray closes, or -1 for none.
    pub disc: i32,
}

impl Default for Input {
    fn default() -> Self {
        Self { pads: [0; 256], flags: 0, command: 0, disc: 0 }
    }
}

/// A console, as its core has it.
pub struct Machine {
    /// The variable with the core's folder, and its file there.
    pub folder: &'static str,
    pub file: &'static CStr,
    /// The settings that the core asks for, with BizHawk's defaults.
    pub settings: &'static [(&'static CStr, &'static CStr)],
    /// What is in each port.
    pub devices: &'static [&'static CStr],
    pub specs: Specs,
    /// The most pixels that the core draws.
    pub pixels: usize,
    pub input: fn(u64) -> Input,
    /// See `Emulator::canonical`.
    pub canonical: fn(u32) -> u32,
    /// Puts the core's registers in our order. The other argument says whether the core is calling us just now.
    pub registers: fn(&[u32], bool) -> [u32; MAX_REGISTERS],
    /// Which of ours is the program counter. The cores have already moved on when they report a write.
    pub pc: usize,
    /// Our callbacks before each instruction and before each write, for the core's `ace_set_hooks`.
    pub on_exec: *const c_void,
    pub on_write: *const c_void,
}

// SAFETY: the pointers are to functions.
unsafe impl Sync for Machine {}

pub enum Media {
    /// A cartridge, and the extension of its file name, which the core goes by.
    Rom(Vec<u8>, &'static CStr),
    Discs(Vec<Disc>),
}

/// What the core reads through callbacks.
pub struct Game {
    pub machine: &'static Machine,
    pub media: Media,
    /// The files that the core may ask for, and what it calls them.
    pub firmware: Vec<(&'static CStr, Vec<u8>)>,
    /// Settings that depend on the game.
    pub settings: Vec<(&'static CStr, &'static CStr)>,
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
    flags: i32,
    command: i32,
    input: *mut u8,
    time: i64,
    disc: i32,
}
#[repr(C)]
#[derive(Clone, Copy)]
struct Area {
    data: *mut c_void,
    name: *const c_char,
    size: i64,
    flags: i64,
}
#[repr(C)]
struct RomFile {
    base: *const c_char,
    extension: *const c_char,
    full: *const c_char,
}

library!(Core, "", {
    PreInit: unsafe extern "C" fn(),
    SetInitialTime: unsafe extern "C" fn(i64),
    SetFrontendSettingQuery: unsafe extern "C" fn(*mut c_void),
    SetFrontendFirmwareNotify: unsafe extern "C" fn(*mut c_void),
    SetCDCallbacks: unsafe extern "C" fn(*mut c_void, *mut c_void),
    InitCd: unsafe extern "C" fn(i32) -> bool,
    InitRom: unsafe extern "C" fn(*const RomFile) -> bool,
    SetInputDevices: unsafe extern "C" fn(*const *const c_char),
    GetSystemInfo: unsafe extern "C" fn() -> *const i32,
    GetMemoryAreas: unsafe extern "C" fn(*mut Area),
    GetFrameThreadProc: unsafe extern "C" fn() -> Option<unsafe extern "C" fn()>,
    FrameAdvance: unsafe extern "C" fn(*mut Frame),
    ace_set_hooks: unsafe extern "C" fn(*mut c_void, *mut c_void),
    ace_registers: unsafe extern "C" fn(*mut u32),
    ace_peek: unsafe extern "C" fn(u32) -> u32,
    ace_poke: unsafe extern "C" fn(u32, u8),
});

/// A host library, and the core that it runs.
struct Loaded {
    wbx: Waterbox,
    file: Vec<u8>,
}

/// Every core that was used so far, by its folder. They stay loaded.
static LOADED: Mutex<Vec<(&'static str, &'static Loaded)>> = Mutex::new(vec![]);

fn load(machine: &Machine) -> Result<&'static Loaded> {
    let mut all = LOADED.lock().ok().context("loading a core failed before")?;
    if let Some((_, loaded)) = all.iter().find(|(name, _)| *name == machine.folder) {
        return Ok(loaded);
    }
    let folder = setting(machine.folder)?;
    let file = std::fs::read(format!("{folder}/{}", machine.file.to_str()?))?;
    let loaded = Box::leak(Box::new(Loaded { wbx: load_host(&folder)?, file }));
    all.push((machine.folder, loaded));
    Ok(loaded)
}

pub struct Nyma {
    loaded: &'static Loaded,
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

struct Files {
    game: Game,
    loaded: &'static Loaded,
    host: Cell<Host>,
    /// Those that the core has asked for.
    mounted: Cell<Vec<&'static CStr>>,
    /// Why the console can't start.
    problem: Cell<Option<String>>,
}

struct Inner {
    machine: &'static Machine,
    host: Host,
    core: Core,
    exec: *mut c_void,
    write: *mut c_void,
    seen: Observer,
}

thread_local! {
    static CURRENT: Current<Inner> = const { Current::none() };
    static FILES: Current<Files> = const { Current::none() };
}

fn raw_registers(core: &Core) -> [u32; RAW_REGISTERS] {
    let mut raw = [0; RAW_REGISTERS];
    // SAFETY: the host is active, and no core writes more.
    unsafe { (core.ace_registers)(raw.as_mut_ptr()) };
    raw
}

/// For `Machine::on_exec`. `fresh` says whether the CPU runs what is in memory now, and not something older from a cache.
/// `mark` finds the processor in the core's registers, for the trace: 0 if there is only one.
pub fn marked(pc: u32, mark: impl Fn(&[u32]) -> u32, fresh: impl Fn() -> bool) {
    // SAFETY: `frame` set this to a live console, and nothing else uses its `seen` meanwhile.
    if let Some(Inner { machine, core, seen, .. }) = CURRENT.with(|c| unsafe { c.0.get().as_mut() }) {
        let read = |addr| Some(unsafe { (core.ace_peek)((machine.canonical)(addr)) } as u8);
        if seen.tracing {
            seen.trace_mark = mark(&raw_registers(core));
        }
        seen.on_exec((machine.canonical)(pc), || (machine.registers)(&raw_registers(core), true), read, fresh);
    }
}

/// For `Machine::on_write`, with the size in bytes.
pub fn written(addr: u32, size: u32) {
    // SAFETY: as above.
    if let Some(Inner { machine, core, seen, .. }) = CURRENT.with(|c| unsafe { c.0.get().as_mut() }) {
        let addr = (machine.canonical)(addr);
        if seen.write_watches.iter().any(|w| w.wrapping_sub(addr) < size) {
            let mut registers = (machine.registers)(&raw_registers(core), true);
            registers[machine.pc] = seen.last_executed() & !seen.trace_mark;
            seen.record(addr, true, registers);
        }
    }
}

/// The usual callback before each instruction.
pub extern "C" fn on_exec(pc: u32) {
    marked(pc, |_| 0, || true);
}

/// The usual callback before each write.
pub extern "C" fn on_write(addr: u32, size: u32) {
    written(addr, size);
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
        files(|f| match f.game.settings.iter().chain(f.game.machine.settings).find(|(n, _)| *n == name) {
            Some((_, value)) => out.copy_from_nonoverlapping(value.as_ptr().cast(), value.count_bytes()),
            None => f.problem.set(Some(format!("the core asked for an unknown setting: {name:?}"))),
        });
    }
}

fn disc(files: &Files, number: i32) -> Option<&Disc> {
    match &files.game.media {
        Media::Discs(discs) => discs.get(usize::try_from(number).ok()?),
        Media::Rom(..) => None,
    }
}

extern "C" fn on_toc(number: i32, out: *mut Toc) {
    files(|f| {
        if let Some(disc) = disc(f, number) {
            // SAFETY: the core gives a buffer for this.
            unsafe { out.write(disc.toc()) };
        }
    });
}

extern "C" fn on_sector(number: i32, lba: i32, out: *mut u8) {
    files(|f| {
        if let Some(disc) = disc(f, number) {
            // SAFETY: the core gives a buffer of this size.
            unsafe { out.copy_from_nonoverlapping(disc.read(lba).as_ptr(), FULL_SECTOR) };
        }
    });
}

/// The core is about to open a BIOS file. Which one can depend on the disc.
extern "C" fn on_firmware(name: *const c_char) {
    files(|f| {
        // SAFETY: the core gives a name that ends with a zero.
        let wanted = unsafe { CStr::from_ptr(name) };
        let Some((name, data)) = f.game.firmware.iter().find(|(n, _)| *n == wanted) else {
            f.problem.set(Some(format!("this disc is for another console or region: it needs {wanted:?}")));
            return;
        };
        let mut rest = &data[..];
        // SAFETY: the host is live, and reads the whole file.
        let mounted = call(|r| unsafe {
            (f.loaded.wbx.mount_file)(f.host.get(), name.as_ptr(), read_from, (&raw mut rest).cast(), 0, r)
        });
        match mounted {
            Ok(_) => {
                let mut all = f.mounted.take();
                all.push(name);
                f.mounted.set(all);
            }
            Err(e) => f.problem.set(Some(e.to_string())),
        }
    });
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
    fn start(files: &mut Files, seen: Observer) -> Result<Box<Self>> {
        let Loaded { wbx, file } = files.loaded;
        let layout = Layout { sbrk: 16 << 20, sealed: 48 << 20, invisible: 48 << 20, plain: 48 << 20, mmap: 48 << 20 };
        let mut rest = &file[..];
        // SAFETY: `rest` outlives the call, which reads the whole file.
        let host = call(|r| unsafe {
            (wbx.create_host)(&layout, files.game.machine.file.as_ptr(), read_from, (&raw mut rest).cast(), r)
        })? as Host;
        files.host.set(host);
        files.mounted.take();
        FILES.with(|f| f.0.set(files));
        let started = active(wbx, host, || Self::start_core(wbx, host, files, seen));
        FILES.with(|f| f.0.set(null_mut()));
        if started.is_err() {
            let _ = call(|r| unsafe { (wbx.destroy_host)(host, r) });
        }
        started
    }

    fn start_core(wbx: &'static Waterbox, host: Host, files: &Files, seen: Observer) -> Result<Box<Self>> {
        let machine = files.game.machine;
        // SAFETY: the host is active. The types match the core's interface.
        unsafe {
            let find = |name: &CStr| call(|r| (wbx.get_proc_addr)(host, name.as_ptr(), r)).unwrap_or(0) as *mut c_void;
            let core = Core::load(find)?;
            let functions = [on_setting as *mut c_void, on_toc as *mut c_void, on_sector as *mut c_void,
                on_firmware as *mut c_void, machine.on_exec.cast_mut(), machine.on_write.cast_mut()];
            let mut thunks = [null_mut(); 6];
            for (i, function) in functions.into_iter().enumerate() {
                thunks[i] = call(|r| (wbx.get_callback_addr)(host, function, i, r))? as *mut c_void;
            }
            let [setting, toc, sector, firmware, exec, write] = thunks;
            (core.PreInit)();
            (core.SetFrontendFirmwareNotify)(firmware);
            (core.SetFrontendSettingQuery)(setting);
            (core.SetInitialTime)(START_TIME);
            let mut mounted = vec![];
            let ok = match &files.game.media {
                Media::Discs(discs) => {
                    (core.SetCDCallbacks)(toc, sector);
                    (core.InitCd)(discs.len() as i32)
                }
                Media::Rom(data, extension) => {
                    let name = std::ffi::CString::new(format!("game.{}", extension.to_str()?))?;
                    let mut rest = &data[..];
                    call(|r| (wbx.mount_file)(host, name.as_ptr(), read_from, (&raw mut rest).cast(), 0, r))?;
                    let ok = (core.InitRom)(&RomFile { base: c"game".as_ptr(), extension: extension.as_ptr(), full: name.as_ptr() });
                    mounted.push(name);
                    ok
                }
            };
            if let Some(problem) = files.problem.take() {
                anyhow::bail!(problem);
            }
            ensure!(ok, "the core did not start");
            mounted.extend(files.mounted.take().into_iter().map(CStr::to_owned));
            for name in mounted {
                call(|r| (wbx.unmount_file)(host, name.as_ptr(), None, null_mut(), r))?;
            }
            (core.SetFrontendFirmwareNotify)(null_mut());

            let devices: Vec<*const c_char> = machine.devices.iter().map(|d| d.as_ptr()).chain([null()]).collect();
            (core.SetInputDevices)(devices.as_ptr());
            let fps = machine.specs.fps;
            let rate = *(core.GetSystemInfo)().add(6); // Its seventh number.
            ensure!(rate as u32 as u64 * fps.1 as u64 == (fps.0 as u64) << 24, "unexpected frame rate: {rate}");
            call(|r| (wbx.seal)(host, r))?;
            let inner = Box::new(Self { machine, host, core, exec, write, seen });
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

    /// Run a frame while the host is active. Some cores do part of the work in a thread, which ends with the frame.
    ///
    /// # Safety
    /// `inner` must be live. The core calls back, and that uses it too.
    unsafe fn advance(inner: *mut Self, frame: &mut Frame) {
        // SAFETY: as the caller promises. BizHawk calls the thread's function in the same way.
        unsafe {
            let (advance, thread) = ((*inner).core.FrameAdvance, (*inner).core.GetFrameThreadProc);
            std::thread::scope(|scope| {
                if let Some(work) = thread() {
                    scope.spawn(move || on_new_stack(|| work()));
                }
                advance(frame);
            });
        }
    }
}

impl Nyma {
    pub fn new(game: Game) -> Result<Self> {
        let (machine, loaded) = (game.machine, load(game.machine)?);
        let mut files = Box::new(Files {
            game, loaded, host: Cell::new(null_mut()), mounted: Cell::default(), problem: Cell::default(),
        });
        let inner = quietly(|| Inner::start(&mut files, Observer::default())).context("the emulator rejected this game or BIOS")?;
        Ok(Self {
            loaded, files, inner: Some(inner), saved: vec![], cycles: 0, raw: vec![0; machine.pixels],
            pixels: vec![0; machine.specs.width * machine.specs.height], audio: vec![0; MAX_SAMPLES * 2],
        })
    }

    fn inner(&self) -> &Inner {
        self.inner.as_ref().expect("the console is gone")
    }

    /// The size of a part of the console's memory.
    pub fn area(&mut self, name: &CStr) -> Result<i64> {
        let mut areas = [Area { data: null_mut(), name: null(), size: 0, flags: 0 }; 64];
        let size = active(&self.loaded.wbx, self.inner().host, || unsafe {
            (self.inner().core.GetMemoryAreas)(areas.as_mut_ptr());
            areas.iter().find(|a| !a.name.is_null() && CStr::from_ptr(a.name) == name).map(|a| a.size)
        });
        size.with_context(|| format!("the core has no {name:?}"))
    }

    /// Stretch the picture to the size that all of this console's have here.
    fn show(&mut self, width: usize, height: usize) {
        if width == 0 || height == 0 || width * height > self.raw.len() {
            return self.pixels.fill(0);
        }
        let specs = &self.files.game.machine.specs;
        for (y, row) in self.pixels.chunks_exact_mut(specs.width).enumerate() {
            let from = &self.raw[y * height / specs.height * width..][..width];
            for (x, pixel) in row.iter_mut().enumerate() {
                *pixel = from[x * width / specs.width];
            }
        }
    }
}

// SAFETY, for all of the below: `host` is live, and active while the core is called.
impl Emulator for Nyma {
    fn specs(&self) -> &'static Specs {
        &self.files.game.machine.specs
    }
    fn frame(&mut self, buttons: u64) {
        let inner: *mut Inner = &mut **self.inner.as_mut().expect("the console is gone");
        let mut input = (self.files.game.machine.input)(buttons);
        // The core doesn't check the number of the disc.
        let discs = if let Media::Discs(discs) = &self.files.game.media { discs.len() as i32 } else { 1 };
        self.audio.resize(MAX_SAMPLES * 2, 0);
        let mut frame = Frame {
            video: self.raw.as_mut_ptr(), sound: self.audio.as_mut_ptr(), cycles: 0, width: 0, height: 0, samples: 0,
            lagged: 0, flags: input.flags, command: input.command, input: input.pads.as_mut_ptr(), time: START_TIME,
            disc: input.disc.clamp(-1, discs - 1),
        };
        CURRENT.with(|c| c.0.set(inner));
        FILES.with(|f| f.0.set(&mut *self.files));
        active(&self.loaded.wbx, unsafe { (*inner).host }, || unsafe { Inner::advance(inner, &mut frame) });
        FILES.with(|f| f.0.set(null_mut()));
        CURRENT.with(|c| c.0.set(null_mut()));
        self.audio.truncate(frame.samples.max(0) as usize * 2);
        self.show(frame.width.max(0) as usize, frame.height.max(0) as usize);
        self.cycles += frame.cycles.max(0) as u64;
        self.seen().frame += 1;
    }
    /// In master clocks.
    fn cycles(&self) -> u64 {
        self.cycles
    }
    fn seen(&mut self) -> &mut Observer {
        &mut self.inner.as_mut().expect("the console is gone").seen
    }
    fn update(&mut self) {
        active(&self.loaded.wbx, self.inner().host, || self.inner().set_callbacks());
    }
    fn canonical(&self, addr: u32) -> u32 {
        (self.files.game.machine.canonical)(addr)
    }
    fn read(&mut self, addr: u32, out: &mut [u8]) {
        active(&self.loaded.wbx, self.inner().host, || {
            for (byte, i) in out.iter_mut().zip(0..) {
                *byte = unsafe { (self.inner().core.ace_peek)(self.canonical(addr.wrapping_add(i))) } as u8;
            }
        });
    }
    fn write(&mut self, addr: u32, data: &[u8]) {
        active(&self.loaded.wbx, self.inner().host, || {
            for (&byte, i) in data.iter().zip(0..) {
                unsafe { (self.inner().core.ace_poke)(self.canonical(addr.wrapping_add(i)), byte) };
            }
        });
    }
    fn registers(&mut self) -> [u32; MAX_REGISTERS] {
        active(&self.loaded.wbx, self.inner().host, || (self.inner().machine.registers)(&raw_registers(&self.inner().core), false))
    }
    fn save_state(&mut self) -> Result<Vec<u8>> {
        let mut state: Vec<u8> = vec![];
        call(|r| unsafe { (self.loaded.wbx.save_state)(self.inner().host, write_to, (&raw mut state).cast(), r) })?;
        Ok(state)
    }
    fn load_state(&mut self, state: &State) -> Result<()> {
        self.inner().load(&self.loaded.wbx, &state.data).context("could not load state")?;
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
        call(|r| unsafe { (self.loaded.wbx.destroy_host)(old.host, r) })?;
        let inner = quietly(|| Inner::start(&mut self.files, old.seen))?;
        inner.load(&self.loaded.wbx, &self.saved)?;
        self.inner = Some(inner);
        Ok(())
    }
}

// SAFETY: a console may move between threads, as long as one at a time uses it.
unsafe impl Send for Nyma {}

impl Drop for Nyma {
    fn drop(&mut self) {
        if let Some(inner) = self.inner.take() {
            let _ = call(|r| unsafe { (self.loaded.wbx.destroy_host)(inner.host, r) });
        }
    }
}
