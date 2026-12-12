// RIES — Find Algebraic Equations, Given Their Solution
// Copyright (C) 2000-2026 Robert P. Munafo
// Rust port by long-programming, December 2026, based on the May 6 release.
// Free software under GPL-3.0-or-later, without warranty. See COPYING.
//! RIES process entry and search-mode dispatch.
mod cli;
mod options;
mod profile;
mod search;
mod settings;
mod symbols;
mod target;
mod timing;
use cli::Cli;
use libc::{c_char, c_int};
use search::print_end;
use std::{process::ExitCode, ptr};

// Profile storage must survive the search and be released on early exits.
static mut CLI: *mut Cli = ptr::null_mut();
extern "C" fn close_cli() {
    unsafe {
        drop(Box::from_raw(CLI));
    }
}

unsafe fn run(args: &[*mut c_char]) -> c_int {
    timing::ries_elapsed();
    settings::initialize_precision();
    settings::g_argv0 = args[0];
    if args.len() < 2 {
        options::missing_target(args[0]);
    }
    options::initialize();
    symbols::initialize();
    CLI = Box::into_raw(Box::new(Cli::new(&args[1..])));
    libc::atexit(close_cli);
    while let Some(command) = (*CLI).next_command() {
        if !settings::apply(&command) && !symbols::apply(&command) {
            options::apply(&command, args[0]);
        }
    }
    options::finish();
    if settings::g_show_ss != 0 {
        symbols::show();
        return 0;
    }
    if settings::g_eval_expr != 0 && settings::g_num_find_expr > 0 {
        search::evaluate();
        return 0;
    }
    if settings::g_got_target == 0 {
        options::missing_target(args[0]);
    }
    search::run(args[0])
}

#[cfg(unix)]
fn main() -> ExitCode {
    use std::os::unix::ffi::OsStringExt;
    let mut strings: Vec<_> = std::env::args_os()
        .map(|arg| {
            let mut bytes = arg.into_vec();
            bytes.push(0);
            bytes
        })
        .collect();
    let args: Vec<_> = strings.iter_mut().map(|s| s.as_mut_ptr().cast()).collect();
    ExitCode::from(unsafe { run(&args) } as u8)
}

#[cfg(windows)]
fn main() -> ExitCode {
    // RIES profile filenames use the executable's native narrow CRT encoding.
    extern "C" {
        fn __p___argc() -> *mut c_int;
        fn __p___argv() -> *mut *mut *mut c_char;
    }
    unsafe {
        let args = *__p___argv();
        let count = *__p___argc();
        ExitCode::from(run(std::slice::from_raw_parts(args, count as usize)) as u8)
    }
}
