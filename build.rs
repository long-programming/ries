use std::{env, fs};

fn main() {
    let mut build = cc::Build::new();
    build.file("ries.c").warnings(false).opt_level(2);
    let _ = build.try_flags_from_environment("CPPFLAGS");
    if env::var_os("CARGO_FEATURE_DOUBLE").is_none() {
        build.define("RIES_WANT_LDBL", None);
    } else {
        build.flag("-URIES_WANT_LDBL");
    }
    for entry in fs::read_dir("verify").unwrap() {
        let path = entry.unwrap().path();
        if matches!(path.extension().and_then(|s| s.to_str()), Some("h" | "inc")) {
            println!("cargo:rerun-if-changed={}", path.display());
        }
    }
    println!("cargo:rerun-if-changed=ries.c");
    if std::path::Path::new("msal_math64.c").exists() {
        println!("cargo:rerun-if-changed=msal_math64.c");
    }
    build.compile("ries_engine");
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
