use std::env;

fn main() {
    for key in ["LDFLAGS", "LDLIBS"] {
        println!("cargo:rerun-if-env-changed={key}");
        for flag in shlex::split(&env::var(key).unwrap_or_default())
            .expect("invalid quoting in linker flags")
        {
            println!("cargo:rustc-link-arg-bin=ries={flag}");
        }
    }
    if env::var("CARGO_CFG_TARGET_FAMILY").unwrap() == "unix" {
        println!("cargo:rustc-link-lib=m");
    }
}
