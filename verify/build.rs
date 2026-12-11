use std::{env, fs, path::PathBuf};

fn main() {
    // The native dispatcher and Rust decoder use the same set of option IDs.
    let variants = include_str!("cli-options.inc");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("cli-options.rs");
    fs::write(
        out,
        format!("#[derive(Clone, Copy)] #[repr(C)] pub enum OptionId {{ {variants} }}"),
    )
    .unwrap();
    println!("cargo:rerun-if-changed=cli-options.inc");
}
