use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=res/geminardo.rc");
    println!("cargo:rerun-if-changed=res/geminardo.ico");

    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let res_path = out_dir.join("geminardo.res");

    // Locate rc.exe in Windows Kits
    let rc_exe = find_rc_exe().unwrap_or_else(|| PathBuf::from("rc.exe"));
    let status = Command::new(rc_exe)
        .args([
            "/nologo",
            "/fo",
            res_path.to_str().unwrap(),
            "res/geminardo.rc",
        ])
        .status();

    if let Ok(s) = status {
        if s.success() {
            println!("cargo:rustc-link-arg={}", res_path.display());
        }
    }
}

fn find_rc_exe() -> Option<PathBuf> {
    let kits = PathBuf::from(r"C:\Program Files (x86)\Windows Kits\10\bin");
    if let Ok(entries) = std::fs::read_dir(kits) {
        let mut versions: Vec<PathBuf> = entries
            .filter_map(|e| e.ok())
            .map(|e| e.path().join("x64").join("rc.exe"))
            .filter(|p| p.exists())
            .collect();
        versions.sort();
        return versions.pop();
    }
    None
}
