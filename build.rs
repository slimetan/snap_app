use std::{env, fs, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=res");
    let kits = PathBuf::from(env::var("ProgramFiles(x86)").unwrap()).join("Windows Kits/10/bin");
    let rc = fs::read_dir(&kits)
        .expect("chưa cài Windows SDK")
        .map(|d| d.unwrap().path().join("x64/rc.exe"))
        .filter(|p| p.exists())
        .max()
        .expect("không thấy rc.exe trong Windows SDK");
    let sdk = rc.ancestors().nth(4).unwrap().join("Include").join(rc.ancestors().nth(2).unwrap().file_name().unwrap());
    let res = PathBuf::from(env::var("OUT_DIR").unwrap()).join("app.res");
    let ok = Command::new(rc)
        .args(["/nologo", "/I"]).arg(sdk.join("um"))
        .arg("/I").arg(sdk.join("shared"))
        .arg("/fo").arg(&res).arg("res/app.rc")
        .status().unwrap().success();
    assert!(ok, "rc.exe lỗi");
    println!("cargo:rustc-link-arg-bins={}", res.display());
    // gộp thư viện C vào exe để chạy được trên máy chưa cài Visual C++ Redistributable
    println!("cargo:rustc-link-arg-bins=/NODEFAULTLIB:msvcrt.lib");
    println!("cargo:rustc-link-arg-bins=/DEFAULTLIB:libcmt.lib");
}
