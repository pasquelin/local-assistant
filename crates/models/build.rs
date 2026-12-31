use std::process::Command;

/// llama.cpp asks the system for its version before it uses a recent function of Metal.
/// Rust links without the library of the compiler that answers.
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }
    let output = Command::new("clang")
        .arg("--print-runtime-dir")
        .output()
        .expect("clang comes with the Xcode command line tools");
    let folder = String::from_utf8(output.stdout).expect("the path is text");
    println!("cargo:rustc-link-search=native={}", folder.trim());
    println!("cargo:rustc-link-lib=clang_rt.osx");
}
