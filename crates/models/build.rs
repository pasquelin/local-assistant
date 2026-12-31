use std::{error::Error, process::Command};

/// llama.cpp asks the system for its version before it uses a recent function of Metal.
/// Rust links without the library of the compiler that answers.
fn main() -> Result<(), Box<dyn Error>> {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return Ok(());
    }
    let output = Command::new("clang").arg("--print-runtime-dir").output()?;
    let folder = String::from_utf8(output.stdout)?;
    println!("cargo:rustc-link-search=native={}", folder.trim());
    println!("cargo:rustc-link-lib=clang_rt.osx");
    Ok(())
}
