use std::env;

fn main() {
    // Honor projects that still pass the original preprocessor setting.
    println!("cargo:rerun-if-env-changed=RIES_MAX_EXPRESSION_LENGTH");
    for key in ["CPPFLAGS", "CFLAGS"] {
        println!("cargo:rerun-if-env-changed={key}");
        if env::var_os("RIES_MAX_EXPRESSION_LENGTH").is_none() {
            for flag in env::var(key).unwrap_or_default().split_whitespace() {
                if let Some(limit) = flag.strip_prefix("-DRIES_MAX_EXPRESSION_LENGTH=") {
                    println!("cargo:rustc-env=RIES_MAX_EXPRESSION_LENGTH={limit}");
                }
            }
        }
    }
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
