//! Genesis, Sega CD, Master System and Game Gear: the Genesis Plus GX core that ships with BizHawk.
//!
//! It runs inside BizHawk's Waterbox: see waterbox.rs. The core's interface is in BizHawk's GPGX.cs and
//! LibGPGX.cs.
//!
//! Addresses are the main processor's. On the Genesis that is a 68000, and its sound processor, a Z80,
//! can't be watched. A write watch there also reports writes that start up to 3 bytes before the address,
//! as the core doesn't say how long a write is.
//!
//! The Sega CD has two 68000s. Addresses are those of the first, which the Genesis has too. BizHawk's build doesn't say
//! which of them it reports, so this uses ours, which leaves out the second: see nix/gpgx.nix.
//!
//! On the other two the Z80 is the main processor. BizHawk's build can't report what that does, so they use ours too.

use std::{
    ffi::{CStr, c_char, c_void},
    ptr::{null, null_mut},
    sync::OnceLock,
};

use anyhow::{Context, Result, ensure};

use super::{Current, Emulator, MAX_REGISTERS, Observer, Specs, State, library, setting};
use super::waterbox::{Host, Layout, Waterbox, active, call, load_host, quietly, read_from, write_to};
use crate::disc::{self, Disc, Kind as DiscKind, SECTOR};

/// Buttons, as the core has them.
const START: u16 = 0x80;
const GENESIS_RESET: u32 = 0x100;
const PREVIOUS_DISC: u32 = 0x400;
const NEXT_DISC: u32 = 0x800;
/// The two-button pad, among the core's devices.
const PAD_2B: u8 = 2;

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
/// A disc's table of contents, as the core has it.
#[repr(C)]
#[derive(Clone, Copy)]
struct Track {
    file: *mut c_void,
    offset: i32,
    start: i32,
    end: i32,
    mode: i32,
    loop_enabled: i32,
    loop_offset: i32,
}
#[repr(C)]
struct Toc {
    end: i32,
    last: i32,
    tracks: [Track; 100],
    subcode: *mut c_void,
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
    peek_z80_bus: unsafe extern "C" fn(u32) -> u8,
    write_z80_bus: unsafe extern "C" fn(u32, u32),
    set_draw_mask: unsafe extern "C" fn(i32),
    set_sprite_limit_enabled: unsafe extern "C" fn(i32),
    invalidate_pattern_cache: unsafe extern "C" fn(),
    set_cdd_callback: unsafe extern "C" fn(*mut c_void),
    swap_disc: unsafe extern "C" fn(*const Toc, i8),
});

/// The host library, and the core that it runs: BizHawk's build, and ours.
type Loaded = OnceLock<(Waterbox, Vec<u8>)>;
static WATERBOX: Loaded = Loaded::new();
static WATERBOX_OURS: Loaded = Loaded::new();

/// A frame has 262 lines of 3420 clocks, or 313 in Europe.
const NTSC: Specs = Specs {
    width: 320, height: 224, clock: 53_693_175, fps: (53_693_175, 3420 * 262), keys: 0x1FF, power: 0x200,
};
static GENESIS: Specs = NTSC;
static SEGA_CD: Specs = Specs { keys: 0xDFF, ..NTSC };
/// European games can have 240 lines.
static SEGA_CD_PAL: Specs = Specs { height: 240, clock: 53_203_424, fps: (53_203_424, 3420 * 313), ..SEGA_CD };
/// Nearly every game has 192 lines, but some have 224. The core also has a mode of 240 lines, which is cut.
const MASTER: Specs = Specs { width: 256, keys: 0x1FFF, power: 0x2000, ..NTSC };
static MASTER_SYSTEM: Specs = MASTER;
static MASTER_SYSTEM_PAL: Specs = Specs { clock: 53_203_424, fps: (53_203_424, 3420 * 313), ..MASTER };
const GEAR: Specs = Specs { width: 160, height: 144, keys: 0x7F, power: 0x80, ..NTSC };
static GAME_GEAR: Specs = GEAR;
/// For Master System games on a Game Gear cartridge. The console shrinks their picture to its screen.
static GAME_GEAR_WIDE: Specs = Specs { width: 256, height: 192, ..GEAR };

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Genesis,
    SegaCd,
    MasterSystem,
    GameGear,
}

/// What a console is to the core. Every setting must match bk2.rs.
#[derive(Clone, Copy)]
struct Machine {
    kind: Kind,
    region: i32,
    /// Whether the Master System has its extra sound chip, as only the Japanese one does.
    fm: u8,
}

impl Machine {
    fn new(console: &str) -> Self {
        let (kind, region, fm) = match console {
            "SMS_US" => (Kind::MasterSystem, 1, 0),
            "SMS_EU" => (Kind::MasterSystem, 2, 0),
            "SMS_JP" => (Kind::MasterSystem, 3, 1),
            "GG_US" => (Kind::GameGear, 1, 0),
            "GG_JP" => (Kind::GameGear, 3, 0),
            "SCD_US" => (Kind::SegaCd, 1, 1),
            "SCD_EU" => (Kind::SegaCd, 2, 1),
            "SCD_JP" => (Kind::SegaCd, 3, 1),
            _ => (Kind::Genesis, 1, 1), // The Genesis doesn't have the chip, whatever this says.
        };
        Self { kind, region, fm }
    }

    /// Whether the Z80 is the main processor.
    fn z80(self) -> bool {
        matches!(self.kind, Kind::MasterSystem | Kind::GameGear)
    }

    /// What the core calls the BIOS.
    fn bios(self) -> &'static CStr {
        match self.region {
            2 => c"CD_BIOS_EU",
            3 => c"CD_BIOS_JP",
            _ => c"CD_BIOS_US",
        }
    }

    fn extension(self) -> &'static CStr {
        match self.kind {
            Kind::Genesis | Kind::SegaCd => c"GEN",
            Kind::MasterSystem => c"SMS",
            Kind::GameGear => c".GG",
        }
    }

    fn library(self) -> Result<&'static (Waterbox, Vec<u8>)> {
        let (loaded, name) = match self.kind {
            Kind::Genesis => (&WATERBOX, "ACEKIT_GPGX"),
            _ => (&WATERBOX_OURS, "ACEKIT_GPGX_HOOKS"),
        };
        if loaded.get().is_none() {
            let folder = setting(name)?;
            let _ = loaded.set((load_host(&folder)?, std::fs::read(format!("{folder}/gpgx.wbx"))?));
        }
        loaded.get().context("not loaded")
    }

    /// The pads of both ports, from an input mask. The low bits are in the core's own order.
    fn pads(self, buttons: u32) -> [u16; 2] {
        let start = |bit: u32| if buttons >> bit & 1 != 0 { START } else { 0 };
        match self.kind {
            Kind::Genesis | Kind::SegaCd => [(buttons & 0xFF) as u16, 0],
            // The core takes the console's Pause button from the first pad.
            Kind::MasterSystem => [(buttons & 0x3F) as u16 | start(12), (buttons >> 6 & 0x3F) as u16],
            Kind::GameGear => [(buttons & 0x3F) as u16 | start(6), 0],
        }
    }

    /// Work RAM is repeated: 64 KiB from $E00000 to $FFFFFF, which we name as $FFxxxx, or on the
    /// consoles with a Z80, 8 KiB from $C000 to $FFFF, which we name as $C000-$DFFF.
    fn canonical(self, addr: u32) -> u32 {
        if self.z80() {
            let addr = addr & 0xFFFF;
            return if addr >= 0xE000 { addr - 0x2000 } else { addr };
        }
        let addr = addr & 0xFF_FFFF;
        if addr >= 0xE0_0000 { addr | 0xFF_0000 } else { addr }
    }
}

/// Registers are d0-d7, a0-a6, sp, pc and sr. With a Z80: pc, sp, af, bc, de, hl, ix, iy, and the other
/// af, bc, de and hl.
pub struct Genesis {
    machine: Machine,
    specs: &'static Specs,
    wbx: &'static Waterbox,
    file: &'static [u8],
    media: Box<Media>,
    /// Taken only while the console is rebuilt.
    inner: Option<Box<Inner>>,
    input: Input,
    /// What the child of a fork starts from.
    saved: Vec<u8>,
    frames: u64,
    pixels: Vec<u32>,
    audio: Vec<i16>,
}

/// What the core reads through callbacks.
struct Media {
    /// The cartridge, or nothing.
    rom: Vec<u8>,
    /// What the core calls the BIOS, and the file.
    bios: Option<(&'static CStr, Vec<u8>)>,
    discs: Vec<Disc>,
    drive: Drive,
}

/// What BizHawk keeps outside of the core. Its buttons for discs count when they go down.
#[derive(Clone, Copy, Default)]
struct Drive {
    /// The number of the disc in the drive, or -1 for none.
    disc: i8,
    held: u8,
}

struct Inner {
    machine: Machine,
    host: Host,
    core: Core,
    exec: *mut c_void,
    write: *mut c_void,
    sector: *mut c_void,
    /// Only readable while the host is active.
    ram: *const u8,
    seen: Observer,
}

thread_local! {
    static CURRENT: Current<Inner> = const { Current::none() };
    static MEDIA: Current<Media> = const { Current::none() };
}

fn registers(core: &Core, machine: Machine) -> [u32; MAX_REGISTERS] {
    let (mut raw, mut out) = ([Register { value: 0, name: null() }; 64], [0; MAX_REGISTERS]);
    // SAFETY: the host is active, and the core has fewer than 64 registers.
    unsafe { (core.getregs)(raw.as_mut_ptr()) }; // a0-a7, d0-d7, pc, sr, ...
    if machine.z80() {
        // The ninth one is internal.
        for (register, from) in out.iter_mut().zip((0..13).filter(|i| *i != 8)) {
            *register = raw[from].value & 0xFFFF;
        }
        return out;
    }
    for i in 0..8 {
        (out[i], out[8 + i]) = (raw[8 + i].value, raw[i].value);
    }
    (out[16], out[17]) = (raw[16].value & 0xFF_FFFF, raw[17].value);
    out
}

/// Before each instruction of the main processor.
extern "C" fn on_exec(addr: u32, value: u32) -> u32 {
    // SAFETY: `frame` set this to a live console, and nothing else uses its `seen` meanwhile.
    if let Some(Inner { machine, core, ram, seen, .. }) = CURRENT.with(|c| unsafe { c.0.get().as_mut() }) {
        let read = |a: u32| Some(unsafe {
            match machine.kind {
                Kind::Genesis => *ram.add((a as usize & 0xFFFF) ^ 1),
                Kind::SegaCd => (core.peek_m68k_bus)(a),
                _ => (core.peek_z80_bus)(a & 0xFFFF),
            }
        });
        seen.on_exec(machine.canonical(addr), || registers(core, *machine), read, || true);
    }
    value
}

/// Before each write by the main processor.
extern "C" fn on_write(addr: u32, value: u32) -> u32 {
    // SAFETY: as above.
    if let Some(Inner { machine, core, seen, .. }) = CURRENT.with(|c| unsafe { c.0.get().as_mut() }) {
        let addr = machine.canonical(addr);
        // The Z80 writes one byte at a time.
        let reach = if machine.z80() { 1 } else { 4 };
        if seen.write_watches.iter().any(|w| w.wrapping_sub(addr) < reach) {
            let mut registers = registers(core, *machine);
            if machine.z80() {
                registers[0] = seen.last_executed(); // The core has already moved on.
            }
            seen.record(addr, true, registers);
        }
    }
    value
}

extern "C" fn load_file(name: *const c_char, out: *mut u8, max: i32) -> i32 {
    // SAFETY: `start` set this to live media, and the core gives a buffer of `max` bytes.
    unsafe {
        let Some(media) = MEDIA.with(|m| m.0.get().as_ref()) else { return 0 };
        let name = CStr::from_ptr(name);
        let toc;
        let data = match (&media.bios, media.discs.first()) {
            _ if name == c"PRIMARY_ROM" => &media.rom[..],
            (_, Some(disc)) if name == c"PRIMARY_CD" || name == c"SECONDARY_CD" => {
                toc = table(disc);
                std::slice::from_raw_parts((&raw const toc).cast(), size_of::<Toc>())
            }
            (Some((known, data)), _) if name == *known => data,
            _ => return 0,
        };
        if data.len() > max as usize {
            return 0;
        }
        out.copy_from_nonoverlapping(data.as_ptr(), data.len());
        data.len() as i32
    }
}

/// As BizHawk makes it. A track ends where the next one starts.
fn table(disc: &Disc) -> Toc {
    let (tracks, end) = disc.tracks();
    let empty = Track { file: null_mut(), offset: 0, start: 0, end: 0, mode: 0, loop_enabled: 0, loop_offset: 0 };
    let mut toc = Toc { end, last: tracks.len() as i32, tracks: [empty; 100], subcode: null_mut() };
    for (i, &start) in tracks.iter().enumerate() {
        let end = tracks.get(i + 1).copied().unwrap_or(end);
        toc.tracks[i] = Track { start, end, mode: disc.mode(i).into(), ..empty };
    }
    toc
}

/// The core reads a sector of the disc in the drive.
extern "C" fn on_sector(lba: i32, out: *mut u8, subcode: i32) {
    // SAFETY: whoever calls the core sets this to live media, and the core gives a buffer of this size.
    unsafe {
        let Some(media) = MEDIA.with(|m| m.0.get().as_ref()) else { return };
        let Some(disc) = usize::try_from(media.drive.disc).ok().and_then(|n| media.discs.get(n)) else { return };
        if subcode != 0 {
            let channels = disc.channels(lba);
            out.copy_from_nonoverlapping(channels.as_ptr(), channels.len());
        } else {
            out.copy_from_nonoverlapping(disc.read(lba).as_ptr(), SECTOR);
        }
    }
}

impl Inner {
    /// Following every instruction is slow, so do it only when something needs it.
    fn set_callbacks(&self) {
        let write = if self.seen.write_watches.is_empty() { null_mut() } else { self.write };
        // With a Z80, a write's hit names the last instruction.
        let follows = self.seen.follows() || self.machine.z80() && !write.is_null();
        let exec = if follows { self.exec } else { null_mut() };
        // SAFETY: the host is active, and both are addresses that it gave us.
        unsafe { (self.core.set_mem_callback)(null_mut(), write, exec) };
    }

    /// Start the core as BizHawk does. Every setting here must match bk2.rs.
    fn start(machine: Machine, wbx: &'static Waterbox, file: &[u8], media: &mut Media, seen: Observer, input: &mut Input) -> Result<Box<Self>> {
        let layout = Layout { sbrk: 512 << 10, sealed: 4096 << 10, invisible: 4096 << 10, plain: 4096 << 10, mmap: 1024 << 10 };
        let mut rest = file;
        // SAFETY: `rest` outlives the call, which reads the whole file.
        let host = call(|r| unsafe {
            (wbx.create_host)(&layout, c"gpgx.wbx".as_ptr(), read_from, (&raw mut rest).cast(), r)
        })? as Host;
        MEDIA.with(|m| m.0.set(media));
        let started = active(wbx, host, || Self::start_core(machine, wbx, host, seen, input));
        MEDIA.with(|m| m.0.set(null_mut()));
        if started.is_err() {
            let _ = call(|r| unsafe { (wbx.destroy_host)(host, r) });
        }
        started
    }

    fn start_core(
        machine: Machine, wbx: &'static Waterbox, host: Host, seen: Observer, input: &mut Input,
    ) -> Result<Box<Self>> {
        // SAFETY: the host is active. The types match the core's interface.
        unsafe {
            let find = |name: &CStr| call(|r| (wbx.get_proc_addr)(host, name.as_ptr(), r)).unwrap_or(0) as *mut c_void;
            let core = Core::load(find)?;
            let functions = [load_file as *mut c_void, on_exec as *mut c_void, on_write as *mut c_void, on_sector as *mut c_void];
            let mut thunks = [null_mut(); 4];
            for (i, function) in functions.into_iter().enumerate() {
                thunks[i] = call(|r| (wbx.get_callback_addr)(host, function, i, r))? as *mut c_void;
            }
            let mut settings = Settings {
                backdrop: 0xFFFF_00FF, region: machine.region, low_pass_range: 0x6666, low_freq: 880, high_freq: 5000,
                low_gain: 100, mid_gain: 100, high_gain: 100, filter: 1 /* low pass */, port_a: 1 /* gamepad */,
                port_b: (machine.kind == Kind::MasterSystem).into(), sms_fm: machine.fm, ..Settings::default()
            };
            let cd = machine.kind == Kind::SegaCd;
            if cd {
                (core.set_cdd_callback)(thunks[3]);
            }
            let ok = (core.init)(machine.extension().as_ptr(), thunks[0], &mut settings);
            ensure!(ok != 0, "the core did not start");
            // No address of ours can be in the core when it is sealed.
            (core.set_cdd_callback)(null_mut());
            call(|r| (wbx.seal)(host, r))?;
            if cd {
                (core.set_cdd_callback)(thunks[3]);
            }
            let (mut ram, mut size) = (null_mut(), 0);
            let name = (core.get_memdom)(0, &mut ram, &mut size);
            let expected = if machine.z80() { (c"Main RAM", 0x2000) } else { (c"68K RAM", 0x10000) };
            ensure!(!name.is_null() && (CStr::from_ptr(name), size) == expected, "no work RAM");
            ensure!((core.get_control)(input, size_of::<Input>() as i32) != 0, "no controllers");
            // The core knows which games are for a light gun or a paddle, and connects that instead.
            ensure!(!machine.z80() || input.dev[0] == PAD_2B, "this game is for another controller than the normal pad");
            (core.set_draw_mask)(15);
            (core.set_sprite_limit_enabled)(1);
            let inner = Box::new(Self { machine, host, core, exec: thunks[1], write: thunks[2], sector: thunks[3], ram: ram.cast(), seen });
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
                if self.machine.kind == Kind::SegaCd {
                    (self.core.set_cdd_callback)(self.sector);
                }
                (self.core.invalidate_pattern_cache)();
                (self.core.set_draw_mask)(15);
                (self.core.set_sprite_limit_enabled)(1);
            }
        });
        Ok(())
    }
}

impl Genesis {
    pub fn new(rom: &[u8], console: &str) -> Result<Self> {
        let machine = Machine::new(console);
        Self::with(machine, Media { rom: rom.to_vec(), bios: None, discs: vec![], drive: Drive::default() })
    }

    /// `rom` is one or more discs: see disc.rs.
    pub fn cd(rom: &[u8], console: &str, bios: &[u8]) -> Result<Self> {
        let machine = Machine::new(console);
        let discs = disc::open(rom, DiscKind::SegaCd)?;
        Self::with(machine, Media { rom: vec![], bios: Some((machine.bios(), bios.to_vec())), discs, drive: Drive::default() })
    }

    fn with(machine: Machine, media: Media) -> Result<Self> {
        // The core divides by the number of whole KiB in these.
        ensure!(!machine.z80() || media.rom.len() >= 1 << 10, "a Master System or Game Gear ROM has at least 1 KiB");
        let (wbx, file) = machine.library()?;
        let (mut media, mut input) = (Box::new(media), Input::default());
        let inner = quietly(|| Inner::start(machine, wbx, file, &mut media, Observer::default(), &mut input))
            .context("the emulator rejected this ROM or BIOS")?;
        let mut width = 0;
        active(wbx, inner.host, || unsafe { (inner.core.get_video)(&mut width, null_mut(), null_mut(), null_mut()) });
        let specs = match (machine.kind, machine.region) {
            (Kind::Genesis, _) => &GENESIS,
            (Kind::SegaCd, 2) => &SEGA_CD_PAL,
            (Kind::SegaCd, _) => &SEGA_CD,
            (Kind::MasterSystem, 2) => &MASTER_SYSTEM_PAL,
            (Kind::MasterSystem, _) => &MASTER_SYSTEM,
            (Kind::GameGear, _) if width > 160 => &GAME_GEAR_WIDE,
            (Kind::GameGear, _) => &GAME_GEAR,
        };
        Ok(Self {
            machine, specs, wbx, file, media, inner: Some(inner), input, saved: vec![], frames: 0,
            pixels: vec![0; specs.width * specs.height], audio: vec![],
        })
    }

    fn load(&mut self, state: &[u8]) -> Result<()> {
        let (state, &[disc, held]) = state.split_last_chunk().context("no state")?;
        self.inner().load(self.wbx, state)?;
        self.media.drive = Drive { disc: disc as i8, held };
        Ok(())
    }

    /// The disc that BizHawk's two buttons ask for, if that is another than the one in the drive.
    fn change_disc(&mut self, buttons: u32) -> Option<i8> {
        let Media { drive, discs, .. } = &mut *self.media;
        let held = u8::from(buttons & PREVIOUS_DISC != 0) | u8::from(buttons & NEXT_DISC != 0) << 1;
        let pressed = held & !drive.held;
        let wanted = (drive.disc - (pressed & 1) as i8 + (pressed >> 1) as i8).clamp(-1, discs.len() as i8 - 1);
        drive.held = held;
        (wanted != std::mem::replace(&mut drive.disc, wanted)).then_some(wanted)
    }

    fn inner(&self) -> &Inner {
        self.inner.as_ref().expect("the console is gone")
    }
}

// SAFETY, for all of the below: `host` is live, and active while the core is called.
impl Emulator for Genesis {
    fn specs(&self) -> &'static Specs {
        self.specs
    }
    fn frame(&mut self, buttons: u64) {
        let buttons = buttons as u32; // No higher bits here.
        let inner: *mut Inner = &mut **self.inner.as_mut().expect("the console is gone");
        let (wbx, host, specs) = (self.wbx, unsafe { (*inner).host }, self.specs);
        let cd = self.machine.kind == Kind::SegaCd;
        let change = if cd { self.change_disc(buttons) } else { None };
        CURRENT.with(|c| c.0.set(inner));
        MEDIA.with(|m| m.0.set(&mut *self.media));
        active(wbx, host, || unsafe {
            let core = &raw const (*inner).core;
            if !self.machine.z80() && buttons & GENESIS_RESET != 0 {
                ((*core).reset)(0);
            }
            if buttons & specs.power as u32 != 0 {
                ((*core).reset)(1);
            }
            if let Some(number) = change {
                let toc = usize::try_from(number).ok().map(|n| table(&self.media.discs[n]));
                ((*core).swap_disc)(toc.as_ref().map_or(null(), |t| t), number);
            }
            [self.input.pad[0], self.input.pad[4]] = self.machine.pads(buttons); // The second port's comes fifth.
            ((*core).put_control)(&mut self.input, size_of::<Input>() as i32);
            ((*core).advance)();

            let (mut w, mut h, mut pitch, mut count, mut data) = (0, 0, 0, 0, null_mut());
            ((*core).get_video)(&mut w, &mut h, &mut pitch, &mut data);
            // Games use 256 or 320 columns, and different numbers of lines. Center what is smaller, cut what is
            // taller, and skip every other line of interlaced pictures.
            self.pixels.fill(0);
            let skip = if h > 240 { 2 } else { 1 };
            let lines = h as usize / skip;
            let (rows, columns) = (lines.min(specs.height), (w as usize).min(specs.width));
            let cut = if self.machine.z80() { (lines - rows) / 2 } else { 0 };
            for y in 0..rows {
                let start = (y + (specs.height - rows) / 2) * specs.width + (specs.width - columns) / 2;
                let row = data.cast::<u8>().add((y + cut) * skip * pitch as usize).cast::<u32>();
                self.pixels[start..start + columns].copy_from_slice(std::slice::from_raw_parts(row, columns));
            }
            ((*core).get_audio)(&mut count, &mut data);
            self.audio.clear();
            self.audio.extend_from_slice(std::slice::from_raw_parts(data.cast(), count.clamp(0, 2048) as usize * 2));
        });
        MEDIA.with(|m| m.0.set(null_mut()));
        CURRENT.with(|c| c.0.set(null_mut()));
        self.frames += 1;
        self.seen().frame += 1;
    }
    /// In master clocks. BizHawk also counts whole frames.
    fn cycles(&self) -> u64 {
        self.frames * u64::from(self.specs.fps.1)
    }
    fn seen(&mut self) -> &mut Observer {
        &mut self.inner.as_mut().expect("the console is gone").seen
    }
    fn update(&mut self) {
        active(self.wbx, self.inner().host, || self.inner().set_callbacks());
    }
    fn canonical(&self, addr: u32) -> u32 {
        self.machine.canonical(addr)
    }
    /// The Genesis's hardware registers read as $FF.
    fn read(&mut self, addr: u32, out: &mut [u8]) {
        active(self.wbx, self.inner().host, || {
            for (byte, i) in out.iter_mut().zip(0..) {
                *byte = unsafe {
                    let (core, addr) = (&self.inner().core, addr.wrapping_add(i));
                    if self.machine.z80() { (core.peek_z80_bus)(addr & 0xFFFF) } else { (core.peek_m68k_bus)(addr) }
                };
            }
        });
    }
    fn write(&mut self, addr: u32, data: &[u8]) {
        active(self.wbx, self.inner().host, || {
            for (&byte, i) in data.iter().zip(0..) {
                unsafe {
                    let (core, addr) = (&self.inner().core, addr.wrapping_add(i));
                    if self.machine.z80() {
                        (core.write_z80_bus)(addr & 0xFFFF, byte.into());
                    } else {
                        (core.write_m68k_bus)(addr, byte.into());
                    }
                };
            }
        });
    }
    fn registers(&mut self) -> [u32; MAX_REGISTERS] {
        active(self.wbx, self.inner().host, || registers(&self.inner().core, self.machine))
    }
    fn save_state(&mut self) -> Result<Vec<u8>> {
        let mut state: Vec<u8> = vec![];
        call(|r| unsafe { (self.wbx.save_state)(self.inner().host, write_to, (&raw mut state).cast(), r) })?;
        state.extend([self.media.drive.disc as u8, self.media.drive.held]);
        Ok(state)
    }
    fn load_state(&mut self, state: &State) -> Result<()> {
        self.load(&state.data).context("could not load state")?;
        self.frames = state.cycles / u64::from(self.specs.fps.1);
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
        let inner = quietly(|| Inner::start(self.machine, self.wbx, self.file, &mut self.media, old.seen, &mut self.input))?;
        self.inner = Some(inner);
        let saved = std::mem::take(&mut self.saved);
        self.load(&saved)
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
