// RIES — Find Algebraic Equations, Given Their Solution
// Copyright (C) 2000-2026 Robert P. Munafo
// Rust port by long-programming, December 2026, based on the May 6 release.
// Free software under GPL-3.0-or-later, without warranty. See COPYING.
//! RIES process entry and search-mode dispatch.
mod catalog;
mod cli;
mod options;
mod profile;

use cli::Cli;
use libc::c_int;
use options::Options;
use ries_verify::{SearchError, Settings};
use std::ffi::CString;
use std::process::ExitCode;

fn parse(mut args: impl Iterator<Item = CString> + 'static) -> Options {
    let program = args.next().unwrap_or_else(|| c"ries".to_owned());
    let mut settings = Options {
        program,
        catalog: catalog::Selection::default(),
        settings: Settings::new(cfg!(feature = "double")),
    };
    let mut args = args.peekable();
    if args.peek().is_none() {
        settings.missing_target();
    }
    for command in Cli::new(args) {
        use cli::OptionId::*;
        match command.option {
            Level => settings.catalog.level = Some(command.number),
            Threads | Constants | Relations | RelationsTsv => (),
            _ => settings.catalog.other_options = true,
        }
        if !settings.apply(&command) && !settings.apply_symbol(&command) {
            settings.apply_option(&command);
        }
    }
    settings
}

fn run(args: impl Iterator<Item = CString> + 'static) -> c_int {
    let mut options = parse(args);
    if options.catalog.relations {
        return match options.catalog.search(options.settings.threads) {
            Ok(()) => 0,
            Err(e) => {
                eprintln!("{e}");
                1
            }
        };
    }
    for &c in &options.catalog.entries {
        if let Err(e) = options.settings.enable_constant(c) {
            eprintln!("{e}");
            return 1;
        }
    }
    let registry = options.finish();
    let settings = &mut options.settings;
    if settings.show_symbols {
        settings.show(&options.program);
        return 0;
    }
    if settings.eval_expr && !settings.expressions.is_empty() {
        settings.evaluate();
        return 0;
    }
    if settings.target.is_none() {
        options.missing_target();
    }
    match settings.run(
        &registry,
        ries_verify::Destination::Console(&options.program),
    ) {
        Ok(_) => 0,
        Err(SearchError::TargetOutOfRange) => options.print_end(-1),
        Err(e @ SearchError::WorkerUnavailable) => {
            eprintln!("{}: {e}", options.program.to_string_lossy());
            1
        }
        Err(SearchError::Allocation) => {
            eprintln!("{}: Out of memory", options.program.to_string_lossy());
            1
        }
        Err(_) => {
            use std::io::Write;
            let mut err = std::io::stderr().lock();
            let _ = err.write_all(options.program.to_bytes());
            let _ = err.write_all(b": invalid decimal target for verification: ");
            let _ = err.write_all(settings.target.as_ref().unwrap().as_bytes());
            let _ = err.write_all(b"\n");
            1
        }
    }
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

#[cfg(test)]
mod tests {
    use super::*;
    fn parsed(args: &[&str]) -> Options {
        let words: Vec<_> = args
            .iter()
            .map(|arg| std::ffi::CString::new(*arg).unwrap())
            .collect();
        crate::parse(words.into_iter())
    }

    #[test]
    fn consecutive_searches_own_their_options_and_results() {
        let restricted = parsed(&[
            "ries",
            "-p",
            "3.688",
            "-l-3",
            "-Sx2r",
            "--symbol-names",
            ":x:t",
        ]);
        let regular = parsed(&["ries", "-p", "3.688", "-l-3"]);
        for (mut opts, name, count) in [(restricted, b"t", 0), (regular, b"x", 5)] {
            let registry = opts.finish();
            assert_eq!(opts.settings.display().infix[b'x' as usize], name);
            let run = opts
                .settings
                .run(&registry, ries_verify::Destination::Collect)
                .unwrap();
            assert_eq!(run.matches.len(), count);
        }
    }
}
