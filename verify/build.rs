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
}
