use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let assets_dir = manifest_dir.join("..").join("..").join("assets");
    let rc_path = assets_dir.join("celestia.rc");
    let ico_path = assets_dir.join("celestia.ico");

    println!("cargo:rerun-if-changed={}", rc_path.display());
    println!("cargo:rerun-if-changed={}", ico_path.display());

    if !ico_path.exists() {
        return;
    }

    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let obj_path = out_dir.join("celestia_icon.o");

    let windres = ["windres", r"E:\Dev\Qt\Tools\mingw1310_64\bin\windres.exe"]
        .into_iter()
        .find(|bin| Command::new(bin).arg("--version").output().is_ok());

    if let Some(bin) = windres {
        let status = Command::new(bin)
            .current_dir(&assets_dir)
            .args([
                "-i",
                "celestia.rc",
                "-o",
                obj_path.to_str().unwrap(),
                "-O",
                "coff",
                "-F",
                "pe-x86-64",
            ])
            .status()
            .expect("failed to invoke windres");
        assert!(status.success(), "windres failed compiling celestia.rc");
        println!("cargo:rustc-link-arg={}", obj_path.display());
    } else {
        println!("cargo:warning=windres not found; skipping Windows icon embedding");
    }
}
