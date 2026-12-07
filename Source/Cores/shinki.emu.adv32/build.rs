use std::{env, error::Error, path::PathBuf, process::Command};

fn main() -> Result<(), Box<dyn Error>> {
    let target = env::var("TARGET")?;
    if matches!(
        target.as_str(),
        "aarch64-apple-ios" | "aarch64-apple-ios-sim" | "x86_64-apple-ios"
    ) {
        println!(
            "cargo:rustc-link-arg-cdylib=-Wl,-install_name,@rpath/shinki.emu.adv32.framework/shinki.emu.adv32"
        );
        return Ok(());
    }
    if !matches!(
        target.as_str(),
        "aarch64-linux-android" | "x86_64-linux-android"
    ) {
        return Ok(());
    }

    // The final cdylib, not the runtime rlib, must resolve helpers used by
    // native archives against the NDK's compiler-rt as well as Rust's builtins.
    println!("cargo:rerun-if-env-changed=CARGO_NDK_SYSROOT_PATH");
    let sysroot = PathBuf::from(
        env::var_os("CARGO_NDK_SYSROOT_PATH").ok_or("build ADV32 with cargo ndk -P 28")?,
    );
    let clang = sysroot
        .join("../bin")
        .join(format!("clang{}", env::consts::EXE_SUFFIX));
    let output = Command::new(clang)
        .arg(format!("--target={target}28"))
        .arg("--print-libgcc-file-name")
        .output()?;
    if !output.status.success() {
        return Err(format!(
            "Android compiler-rt lookup failed: {}",
            String::from_utf8_lossy(&output.stderr)
        )
        .into());
    }
    let archive = PathBuf::from(std::str::from_utf8(&output.stdout)?.trim());
    if !archive.is_file() {
        return Err(format!(
            "Android compiler-rt archive not found: {}",
            archive.display()
        )
        .into());
    }
    println!("cargo:rerun-if-changed={}", archive.display());
    println!("cargo:rustc-link-arg-cdylib={}", archive.display());
    println!("cargo:rustc-link-arg-cdylib=-Wl,--no-undefined,-z,max-page-size=16384");
    Ok(())
}
