use std::{env, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=assets/windows.rc");
    println!("cargo:rerun-if-changed=assets/gitrill.ico");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let target = env::var("TARGET").unwrap();
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let version = format!(
        "{},{},{},0",
        env!("CARGO_PKG_VERSION_MAJOR"),
        env!("CARGO_PKG_VERSION_MINOR"),
        env!("CARGO_PKG_VERSION_PATCH"),
    );
    let script = out.join("windows.rc");
    let rc = include_str!("assets/windows.rc")
        .replace("GITRILL_VERSION_NUM", &version)
        .replace("GITRILL_VERSION_STR", env!("CARGO_PKG_VERSION"));
    std::fs::write(&script, rc).expect("write Windows resource script");
    let (mut compiler, resource) = if target.ends_with("msvc") {
        let mut rc =
            find_msvc_tools::find(&target, "rc.exe").unwrap_or_else(|| Command::new("rc.exe"));
        let res = out.join("icon.res");
        rc.args(["/nologo", "/fo"]).arg(&res).arg(&script);
        (rc, res)
    } else {
        println!("cargo:rerun-if-env-changed=WINDRES");
        let arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap();
        let prefix = if arch == "x86" { "i686" } else { &arch };
        let tool = env::var_os("WINDRES")
            .unwrap_or_else(|| format!("{prefix}-w64-mingw32-windres").into());
        let mut windres = Command::new(tool);
        let obj = out.join("icon.o");
        windres
            .arg("-i")
            .arg(&script)
            .args(["-O", "coff", "-o"])
            .arg(&obj);
        (windres, obj)
    };
    let status = compiler
        .status()
        .unwrap_or_else(|err| panic!("Cannot run {compiler:?}: {err}"));
    assert!(status.success(), "Windows icon compilation failed");
    println!("cargo:rustc-link-arg-bin=gitrill={}", resource.display());
}
