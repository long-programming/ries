//! RIES process entry and search-mode dispatch.
mod settings;
use libc::{c_char, c_int};
use ries_verify::cli::{ries_cli_free, ries_cli_new, ries_cli_next, Cli, Command};
use std::{mem::MaybeUninit, process::ExitCode, ptr};

extern "C" {
    fn ries_engine_begin(program: *mut c_char);
    fn ries_missing_target();
    fn ries_apply_option(option: *const Command);
    fn init2();
    fn ries_show_symbols();
    fn ries_prepare_target_tags();
    fn ries_evaluate_argument(expression: *mut u8);
    fn ries_engine_search() -> c_int;
}

// Some native operations exit immediately. Release loaded profiles on those
// paths as well as after a completed search.
static mut CLI: *mut Cli = ptr::null_mut();
extern "C" fn close_cli() {
    unsafe {
        ries_cli_free(CLI);
    }
}

unsafe fn run(args: &[*mut c_char]) -> c_int {
    ries_engine_begin(args[0]);
    if args.len() < 2 {
        ries_missing_target();
        return 1;
    }
    CLI = ries_cli_new(args.len() - 1, args[1..].as_ptr());
    libc::atexit(close_cli);
    let mut command = MaybeUninit::uninit();
    while ries_cli_next(&mut *CLI, command.as_mut_ptr()) != 0 {
        let command = command.assume_init_ref();
        if !settings::apply(command) {
            ries_apply_option(command);
        }
    }
    init2();
    if settings::g_show_ss != 0 {
        ries_show_symbols();
        return 0;
    }
    ries_prepare_target_tags();
    if settings::g_eval_expr != 0 && settings::g_num_find_expr > 0 {
        for i in 0..settings::g_num_find_expr as usize {
            ries_evaluate_argument(settings::g_find_expr[i]);
        }
        return 0;
    }
    if settings::g_got_target == 0 {
        ries_missing_target();
        return 1;
    }
    ries_engine_search()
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
        fn ries_windows_arguments(count: *mut c_int, args: *mut *mut *mut c_char);
    }
    let mut args = ptr::null_mut();
    let mut count = 0;
    unsafe {
        ries_windows_arguments(&mut count, &mut args);
        ExitCode::from(run(std::slice::from_raw_parts(args, count as usize)) as u8)
    }
}
