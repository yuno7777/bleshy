fn main() {
    println!("cargo:rerun-if-changed=assets/bleshy.ico");
    println!("cargo:rerun-if-changed=assets/app.rc");
    if std::env::var("TARGET").unwrap().ends_with("windows-msvc") {
        let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("app.res");
        let kits =
            std::path::PathBuf::from(std::env::var_os("ProgramFiles(x86)").unwrap_or_default())
                .join("Windows Kits/10/bin");
        let rc = std::fs::read_dir(kits)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path().join("x64/rc.exe"))
            .filter(|p| p.is_file())
            .max()
            .unwrap_or_else(|| "rc.exe".into());
        assert!(
            std::process::Command::new(rc)
                .args(["/nologo", "/fo"])
                .arg(&out)
                .arg("assets/app.rc")
                .status()
                .expect("Install Windows SDK resource compiler")
                .success()
        );
        println!("cargo:rustc-link-arg-bin=bleshy-desktop={}", out.display());
    }
}
