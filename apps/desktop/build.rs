use std::{env, fs, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=../../assets/brand/ico/briskmic.ico");
    println!("cargo:rerun-if-changed=build.rs");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let root = manifest.parent().unwrap().parent().unwrap();
    let icon = root.join("assets/brand/ico/briskmic.ico");
    if !icon.exists() {
        println!("cargo:warning=brand icon missing; executable icon not embedded");
        return;
    }
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    let rc_path = out.join("briskmic.rc");
    let icon_str = icon.to_string_lossy().replace('\\', "\\\\");
    let rc = format!(
        "1 ICON \"{}\"\r\n1 VERSIONINFO\r\nFILEVERSION 0,1,0,0\r\nPRODUCTVERSION 0,1,0,0\r\nFILEFLAGSMASK 0x3fL\r\nFILEFLAGS 0x0L\r\nFILEOS 0x40004L\r\nFILETYPE 0x1L\r\nFILESUBTYPE 0x0L\r\nBEGIN\r\n  BLOCK \"StringFileInfo\"\r\n  BEGIN\r\n    BLOCK \"040904b0\"\r\n    BEGIN\r\n      VALUE \"CompanyName\", \"briskmic\"\r\n      VALUE \"FileDescription\", \"briskmic desktop client\"\r\n      VALUE \"FileVersion\", \"0.1.0\"\r\n      VALUE \"InternalName\", \"briskmic\"\r\n      VALUE \"OriginalFilename\", \"briskmic.exe\"\r\n      VALUE \"ProductName\", \"briskmic\"\r\n      VALUE \"ProductVersion\", \"0.1.0\"\r\n    END\r\n  END\r\n  BLOCK \"VarFileInfo\"\r\n  BEGIN\r\n    VALUE \"Translation\", 0x409, 1200\r\n  END\r\nEND\r\n",
        icon_str
    );
    if fs::write(&rc_path, rc).is_err() {
        return;
    }
    let candidates = [
        r"C:\Program Files (x86)\Windows Kits\10\bin\10.0.26100.0\x64\rc.exe",
        r"C:\Program Files (x86)\Windows Kits\10\bin\x64\rc.exe",
    ];
    let Some(rc_exe) = candidates.iter().find(|p| std::path::Path::new(p).exists()) else {
        println!("cargo:warning=rc.exe not found; executable icon not embedded");
        return;
    };
    let res = out.join("briskmic.res");
    let status = Command::new(rc_exe)
        .args(["/nologo", "/fo"])
        .arg(&res)
        .arg(&rc_path)
        .status();
    match status {
        Ok(s) if s.success() => {
            println!("cargo:rustc-link-arg={}", res.display());
        }
        _ => println!("cargo:warning=rc.exe failed; executable icon not embedded"),
    }
}
