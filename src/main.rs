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
use settings::Settings;
use std::process::ExitCode;

// The program name and arguments must point to live, writable, NUL-terminated
// strings during parsing. Settings owns all bytes retained from argv or profiles.
unsafe fn parse(args: &[*mut c_char]) -> Settings {
    let mut settings = Settings::new(std::ffi::CStr::from_ptr(args[0]));
    if args.len() < 2 {
        settings.missing_target();
    }
    let mut cli = Cli::new(&args[1..]);
    while let Some(command) = cli.next_command() {
        if !settings.apply(&command) && !settings.apply_symbol(&command) {
            settings.apply_option(&command);
        }
    }
    settings
}

unsafe fn run(args: &[*mut c_char]) -> c_int {
    let mut settings = parse(args);
    let registry = settings.finish();
    if settings.show_symbols {
        settings.show();
        return 0;
    }
    if settings.eval_expr && !settings.expressions.is_empty() {
        settings.evaluate();
        return 0;
    }
    if settings.target.is_none() {
        settings.missing_target();
    }
    settings.search(&registry)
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
