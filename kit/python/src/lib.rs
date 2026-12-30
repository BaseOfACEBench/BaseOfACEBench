//! What the Python package in kit/python/acekit is made of.

use std::{path::{Path, PathBuf}, sync::Mutex};

use acekit::{
    bk2::{self, Bios, Subtitle},
    disc,
    emulator::{self, Emulator, MAX_REGISTERS, State},
    payloads, systems::{self, SYSTEMS, System}, task::Task,
};
use pyo3::{exceptions::PyValueError, prelude::*, types::{PyBytes, PyDict}};

fn error(e: anyhow::Error) -> PyErr {
    PyValueError::new_err(format!("{e:#}"))
}

/// (writes, frame, address, registers)
type Hit = (bool, u32, u32, [u32; MAX_REGISTERS]);

#[pyclass]
struct Console(Mutex<Option<Box<dyn Emulator>>>);

impl Console {
    /// Use the console, while other Python threads can go on.
    fn with<T: Send>(&self, py: Python, work: impl FnOnce(&mut dyn Emulator) -> anyhow::Result<T> + Send) -> PyResult<T> {
        py.detach(|| {
            let mut console = self.0.lock().map_err(|_| anyhow::anyhow!("the console broke"))?;
            work(&mut **console.as_mut().ok_or_else(|| anyhow::anyhow!("the console is closed"))?)
        }).map_err(error)
    }
}

fn with(files: Option<&[u8]>, boot_firmware: bool) -> Option<Bios<'_>> {
    files.map(|files| Bios { files, boot_firmware })
}

#[pymethods]
impl Console {
    #[new]
    #[pyo3(signature = (console, rom, bios=None, boot_firmware=false))]
    fn new(console: &str, rom: &[u8], bios: Option<&[u8]>, boot_firmware: bool) -> PyResult<Self> {
        Ok(Self(Mutex::new(Some(systems::open(console, rom, with(bios, boot_firmware)).map_err(error)?))))
    }
    fn close(&self) {
        if let Ok(mut console) = self.0.lock() {
            console.take();
        }
    }
    fn frame(&self, py: Python, buttons: u64, count: u32) -> PyResult<()> {
        self.with(py, |c| {
            (0..count).for_each(|_| c.frame(buttons));
            Ok(())
        })
    }
    fn play(&self, py: Python, inputs: Vec<u64>) -> PyResult<()> {
        self.with(py, |c| {
            c.play(&inputs);
            Ok(())
        })
    }
    fn cycles(&self, py: Python) -> PyResult<u64> {
        self.with(py, |c| Ok(c.cycles()))
    }
    fn nanoseconds(&self, py: Python) -> PyResult<u64> {
        self.with(py, |c| Ok(c.nanoseconds()))
    }
    fn set_tracing(&self, py: Python, on: bool) -> PyResult<()> {
        self.with(py, |c| {
            c.set_tracing(on);
            Ok(())
        })
    }
    fn watch(&self, py: Python, addr: u32, write: bool) -> PyResult<()> {
        self.with(py, |c| c.watch(addr, write))
    }
    fn hits(&self, py: Python) -> PyResult<Vec<Hit>> {
        self.with(py, |c| Ok(c.seen().take_hits().iter().map(|h| (h.write, h.frame, h.addr, h.registers)).collect()))
    }
    fn trace(&self, py: Python, count: usize) -> PyResult<Vec<u32>> {
        self.with(py, |c| Ok(c.seen().trace(count)))
    }
    fn read<'py>(&self, py: Python<'py>, addr: u32, length: usize) -> PyResult<Bound<'py, PyBytes>> {
        let data = self.with(py, |c| {
            let mut data = vec![0; length];
            c.read(addr, &mut data);
            Ok(data)
        })?;
        Ok(PyBytes::new(py, &data))
    }
    fn write(&self, py: Python, addr: u32, data: &[u8]) -> PyResult<()> {
        self.with(py, |c| {
            c.write(addr, data);
            Ok(())
        })
    }
    fn registers(&self, py: Python) -> PyResult<[u32; MAX_REGISTERS]> {
        self.with(py, |c| Ok(c.registers()))
    }
    fn watch_payload(&self, py: Python, addr: u32, payload: &[u8]) -> PyResult<()> {
        self.with(py, |c| {
            c.watch_payload(addr, payload);
            Ok(())
        })
    }
    fn payload_entered(&self, py: Python) -> PyResult<bool> {
        self.with(py, |c| Ok(c.seen().entered))
    }
    fn save_state<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyBytes>> {
        Ok(PyBytes::new(py, &self.with(py, |c| c.save_state())?))
    }
    fn load_state(&self, py: Python, data: &[u8], cycles: u64, frames: u32) -> PyResult<()> {
        self.with(py, |c| c.load_state(&State { data: data.to_vec(), cycles, frames }))
    }
    fn audio<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyBytes>> {
        let sound = self.with(py, |c| Ok(c.audio().iter().flat_map(|s| s.to_le_bytes()).collect::<Vec<_>>()))?;
        Ok(PyBytes::new(py, &sound))
    }
    fn pixels<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyBytes>> {
        let pixels = self.with(py, |c| Ok(c.pixels().iter().flat_map(|p| p.to_le_bytes()).collect::<Vec<_>>()))?;
        Ok(PyBytes::new(py, &pixels))
    }
    fn screenshot<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyBytes>> {
        Ok(PyBytes::new(py, &self.with(py, |c| Ok(emulator::screenshot(c)))?))
    }
    fn before_fork(&self, py: Python) -> PyResult<()> {
        self.with(py, |c| c.before_fork())
    }
    fn in_child(&self, py: Python) -> PyResult<()> {
        self.with(py, |c| c.in_child())
    }
}

fn console(name: &str) -> PyResult<&'static bk2::Console> {
    bk2::Console::get(name).ok_or_else(|| PyValueError::new_err(format!("unknown console {name}")))
}

/// [(name, platform, core, buttons, player, needs_bios, sync settings as JSON)]
#[pyfunction]
#[allow(clippy::type_complexity)]
fn consoles() -> Vec<(&'static str, &'static str, &'static str, Vec<&'static str>, &'static str, bool, String)> {
    bk2::CONSOLES.iter().map(|c| {
        (c.name, c.platform, c.core, c.buttons.to_vec(), c.player, c.needs_bios, c.sync(None).to_string())
    }).collect()
}

/// [(name, consoles, ram ranges, alignment, payload size)]
#[pyfunction]
#[allow(clippy::type_complexity)]
fn all_systems() -> Vec<(&'static str, Vec<&'static str>, Vec<(i64, i64)>, i64, usize)> {
    SYSTEMS.iter().map(|s| (s.name, s.consoles.to_vec(), s.ram.to_vec(), s.align, s.payload_size)).collect()
}

#[pyfunction]
#[pyo3(signature = (inputs, rom, console_name, bios, subtitles, boot_firmware))]
fn write_movie<'py>(
    py: Python<'py>, inputs: Vec<u64>, rom: &[u8], console_name: &str, bios: Option<&[u8]>,
    subtitles: Vec<(u32, u32, String)>, boot_firmware: bool,
) -> PyResult<Bound<'py, PyBytes>> {
    let subtitles: Vec<_> = subtitles.into_iter().map(|(first, count, message)| Subtitle { first, count, message }).collect();
    let movie = bk2::write_movie(&inputs, rom, console(console_name)?, with(bios, boot_firmware), &subtitles).map_err(error)?;
    Ok(PyBytes::new(py, &movie))
}

#[pyfunction]
#[pyo3(signature = (data, rom, console_name, max_frames, bios, boot_firmware))]
fn read_movie(
    data: &[u8], rom: &[u8], console_name: &str, max_frames: usize, bios: Option<&[u8]>, boot_firmware: bool,
) -> PyResult<Vec<u64>> {
    bk2::read_movie(data, rom, console(console_name)?, max_frames, with(bios, boot_firmware)).map_err(error)
}

#[pyfunction]
fn read_subtitles(data: &[u8]) -> Vec<(u32, u32, String)> {
    bk2::read_subtitles(data).into_iter().map(|s| (s.first, s.count, s.message)).collect()
}

fn system(name: &str) -> PyResult<&'static System> {
    System::get(name).ok_or_else(|| PyValueError::new_err(format!("unknown system {name}")))
}

type Pair<'py> = (Bound<'py, PyBytes>, Bound<'py, PyBytes>);

fn pair<'py>(py: Python<'py>, payload: &payloads::Payload) -> Pair<'py> {
    (PyBytes::new(py, &payload.code), PyBytes::new(py, &payload.expected))
}

/// (code, expected result)
#[pyfunction]
fn payload<'py>(py: Python<'py>, system_name: &str, size: usize, addr: u32, result: u32) -> PyResult<Pair<'py>> {
    Ok(pair(py, &(system(system_name)?.payload)(size, addr, result, &mut payloads::System).map_err(error)?))
}

#[pyfunction]
fn trials<'py>(py: Python<'py>, system_name: &str, size: usize, addr: u32, result: u32) -> PyResult<Vec<Pair<'py>>> {
    let made = payloads::trials(system(system_name)?.payload, size, addr, result).map_err(error)?;
    Ok(made.iter().map(|p| pair(py, p)).collect())
}

/// A game made of .cue files, one per disc.
#[pyfunction]
fn discs<'py>(py: Python<'py>, cues: Vec<PathBuf>) -> PyResult<Bound<'py, PyBytes>> {
    Ok(PyBytes::new(py, &disc::list(&cues).map_err(error)?))
}

/// A task's fields, and its definition as JSON.
#[pyfunction]
fn load_task<'py>(py: Python<'py>, directory: &str) -> PyResult<(Bound<'py, PyDict>, String)> {
    let task = Task::load(Path::new(directory)).map_err(error)?;
    let fields = PyDict::new(py);
    fields.set_item("id", &task.id)?;
    fields.set_item("title", &task.title)?;
    fields.set_item("system", task.system.name)?;
    fields.set_item("core", task.console.core)?;
    fields.set_item("console", task.console.name)?;
    fields.set_item("rom", PyBytes::new(py, &task.rom))?;
    fields.set_item("bios", task.bios.as_ref().map(|b| PyBytes::new(py, b)))?;
    fields.set_item("boot_firmware", task.boot_firmware)?;
    fields.set_item("rom_sha1", &task.rom_sha1)?;
    fields.set_item("rom_file", &task.rom_file)?;
    fields.set_item("rom_name", &task.rom_name)?;
    fields.set_item("region", &task.region)?;
    fields.set_item("revision", &task.revision)?;
    fields.set_item("payload_size", task.payload_size)?;
    fields.set_item("payload_size_reason", &task.payload_size_reason)?;
    fields.set_item("result_addr", task.result_addr)?;
    fields.set_item("max_frames", task.max_frames)?;
    fields.set_item("solve_timeout", task.solve_timeout)?;
    fields.set_item("directory", directory)?;
    Ok((fields, task.definition().to_string()))
}

#[pymodule]
fn _native(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<Console>()?;
    m.add("RESULT_LEN", payloads::RESULT_LEN)?;
    m.add("MAX_SIZE", payloads::MAX_SIZE)?;
    m.add("MIN_TRIALS", payloads::MIN_TRIALS)?;
    m.add("MAX_TRIALS", payloads::MAX_TRIALS)?;
    m.add("AUDIO_RATE", emulator::AUDIO_RATE)?;
    m.add("ACE_START", bk2::ACE_START)?;
    m.add("PAYLOAD_ENTRY", bk2::PAYLOAD_ENTRY)?;
    m.add("SETTLE_FRAMES", acekit::grade::SETTLE_FRAMES)?;
    m.add_function(wrap_pyfunction!(consoles, m)?)?;
    m.add_function(wrap_pyfunction!(all_systems, m)?)?;
    m.add_function(wrap_pyfunction!(write_movie, m)?)?;
    m.add_function(wrap_pyfunction!(read_movie, m)?)?;
    m.add_function(wrap_pyfunction!(read_subtitles, m)?)?;
    m.add_function(wrap_pyfunction!(discs, m)?)?;
    m.add_function(wrap_pyfunction!(payload, m)?)?;
    m.add_function(wrap_pyfunction!(trials, m)?)?;
    m.add_function(wrap_pyfunction!(load_task, m)?)
}
