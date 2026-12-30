//! BizHawk's Waterbox: a host library that runs an emulator core as a program of its own, with the
//! same memory layout and starting state every time. The interface is described in BizHawk's
//! WaterboxHostNative.cs.
//!
//! A forked process shares the core's memory instead of copying it, so cores that use this have to
//! be rebuilt in the child.

use std::{ffi::{CStr, c_char, c_void}, ptr::null_mut};

use anyhow::{Result, bail};

use super::{library, open_library};

#[repr(C)]
pub struct Answer {
    error: [c_char; 1024],
    data: usize,
}
#[repr(C)]
pub struct Layout {
    pub sbrk: usize,
    pub sealed: usize,
    pub invisible: usize,
    pub plain: usize,
    pub mmap: usize,
}
pub type Host = *mut c_void;
type Reader = extern "C" fn(*mut c_void, *mut u8, usize) -> isize;
type Writer = extern "C" fn(*mut c_void, *const u8, usize) -> i32;

library!(Waterbox, "wbx_", {
    create_host: unsafe extern "C" fn(*const Layout, *const c_char, Reader, *mut c_void, *mut Answer),
    destroy_host: unsafe extern "C" fn(Host, *mut Answer),
    activate_host: unsafe extern "C" fn(Host, *mut Answer),
    deactivate_host: unsafe extern "C" fn(Host, *mut Answer),
    get_proc_addr: unsafe extern "C" fn(Host, *const c_char, *mut Answer),
    get_callin_addr: unsafe extern "C" fn(Host, *mut c_void, *mut Answer),
    get_callback_addr: unsafe extern "C" fn(Host, *mut c_void, usize, *mut Answer),
    mount_file: unsafe extern "C" fn(Host, *const c_char, Reader, *mut c_void, u8, *mut Answer),
    unmount_file: unsafe extern "C" fn(Host, *const c_char, Option<Writer>, *mut c_void, *mut Answer),
    seal: unsafe extern "C" fn(Host, *mut Answer),
    save_state: unsafe extern "C" fn(Host, Writer, *mut c_void, *mut Answer),
    load_state: unsafe extern "C" fn(Host, Reader, *mut c_void, *mut Answer),
    set_always_evict_blocks: unsafe extern "C" fn(u8),
});

/// Load the host library.
pub fn load_host(folder: &str) -> Result<Waterbox> {
    let handle = open_library(&format!("{folder}/libwaterboxhost.so"))?;
    // SAFETY: the types match the host's interface.
    unsafe {
        let wbx = Waterbox::load(|name| libc::dlsym(handle, name.as_ptr()))?;
        (wbx.set_always_evict_blocks)(0);
        Ok(wbx)
    }
}

/// Do a call of the host library, which reports errors as text.
pub fn call(call: impl FnOnce(*mut Answer)) -> Result<usize> {
    let mut answer = Answer { error: [0; 1024], data: 0 };
    call(&mut answer);
    if answer.error[0] != 0 {
        // SAFETY: the library ends its text with a zero.
        bail!("{}", unsafe { CStr::from_ptr(answer.error.as_ptr()) }.to_string_lossy());
    }
    Ok(answer.data)
}

/// Run something while the console's memory is there.
pub fn active<T>(wbx: &Waterbox, host: Host, work: impl FnOnce() -> T) -> T {
    signal_stack();
    // SAFETY: `host` is live.
    call(|r| unsafe { (wbx.activate_host)(host, r) }).expect("activating the console");
    let result = work();
    call(|r| unsafe { (wbx.deactivate_host)(host, r) }).expect("deactivating the console");
    result
}

pub extern "C" fn read_from(user: *mut c_void, out: *mut u8, count: usize) -> isize {
    // SAFETY: `user` is the slice that we passed with this function.
    unsafe {
        let rest = &mut *user.cast::<&[u8]>();
        let count = count.min(rest.len());
        out.copy_from_nonoverlapping(rest.as_ptr(), count);
        *rest = &rest[count..];
        count as isize
    }
}
pub extern "C" fn write_to(user: *mut c_void, data: *const u8, count: usize) -> i32 {
    // SAFETY: `user` is the vector that we passed with this function.
    unsafe { (*user.cast::<Vec<u8>>()).extend_from_slice(std::slice::from_raw_parts(data, count)) };
    0
}

/// Hide what the host and core print. The grader's report goes to stdout.
pub fn quietly<T>(work: impl FnOnce() -> T) -> T {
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

/// The host write-protects the core's memory and handles the faults, to learn what changes. bsnes has
/// its stacks in that memory, so the handler needs another one. Python gives threads none.
fn signal_stack() {
    const SIZE: usize = 64 << 10;
    thread_local! {
        static READY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }
    if READY.replace(true) {
        return;
    }
    // SAFETY: plain calls. The stack is never freed, as the thread may use it until it ends.
    unsafe {
        let mut old: libc::stack_t = std::mem::zeroed();
        if libc::sigaltstack(std::ptr::null(), &mut old) == 0 && old.ss_flags & libc::SS_DISABLE != 0 {
            let memory = Box::leak(vec![0u8; SIZE].into_boxed_slice());
            let stack = libc::stack_t { ss_sp: memory.as_mut_ptr().cast(), ss_flags: 0, ss_size: SIZE };
            libc::sigaltstack(&stack, null_mut());
        }
    }
}

/// Run something that uses the core's memory on a thread that lasts for only that. As above, but the stack for the
/// handler goes away with the thread.
pub fn on_new_stack(work: impl FnOnce()) {
    let mut memory = vec![0u8; 64 << 10];
    // SAFETY: plain calls. The thread doesn't use the stack any more when it is freed.
    unsafe {
        let mut old: libc::stack_t = std::mem::zeroed();
        let stack = libc::stack_t { ss_sp: memory.as_mut_ptr().cast(), ss_flags: 0, ss_size: memory.len() };
        libc::sigaltstack(&stack, &mut old);
        work();
        libc::sigaltstack(&old, null_mut());
    }
}
