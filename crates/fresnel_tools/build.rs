//! Links the C++ runtime on Linux: the prebuilt ISPC Texture Compressor that `intel_tex_2` binds (ADR 0041) is
//! C++ code, and the crate does not link its runtime itself. Windows' runtime comes with the MSVC toolchain.

fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux") {
        println!("cargo:rustc-link-lib=stdc++");
    }
}
