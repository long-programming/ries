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
use libc::c_int;
use settings::Settings;
use std::ffi::CString;
use std::process::ExitCode;

fn parse(mut args: impl Iterator<Item = CString> + 'static) -> Settings {
    let program = args.next().unwrap_or_else(|| c"ries".to_owned());
    let mut settings = Settings::new(&program);
    let mut args = args.peekable();
    if args.peek().is_none() {
        unsafe { settings.missing_target() };
    }
    for command in Cli::new(args) {
        if !settings.apply(&command) && !settings.apply_symbol(&command) {
            unsafe { settings.apply_option(&command) };
        }
    }
    settings
}

fn run(args: impl Iterator<Item = CString> + 'static) -> c_int {
    let mut settings = parse(args);
    let registry = unsafe { settings.finish() };
    if settings.show_symbols {
        unsafe { settings.show() };
        return 0;
    }
    if settings.eval_expr && !settings.expressions.is_empty() {
        settings.evaluate();
        return 0;
    }
    if settings.target.is_none() {
        unsafe { settings.missing_target() };
    }
    settings.search(&registry)
}

#[cfg(unix)]
fn main() -> ExitCode {
    use std::os::unix::ffi::OsStringExt;
    let args = std::env::args_os().map(|arg| CString::new(arg.into_vec()).unwrap());
    ExitCode::from(run(args) as u8)
}

#[cfg(windows)]
fn main() -> ExitCode {
    use std::ffi::{c_char, CStr};
    // RIES profile filenames use the executable's native narrow CRT encoding.
    extern "C" {
        fn __p___argc() -> *mut c_int;
        fn __p___argv() -> *mut *mut *mut c_char;
    }
    unsafe {
        let args = *__p___argv();
        let count = *__p___argc();
        let words = std::slice::from_raw_parts(args, count as usize)
            .iter()
            .map(|&arg| CStr::from_ptr(arg).to_owned())
            .collect::<Vec<_>>();
        ExitCode::from(run(words.into_iter()) as u8)
    }
}
