use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

fn compiler() -> PathBuf {
    let program_files = env::var_os("ProgramFiles(x86)")
        .or_else(|| env::var_os("ProgramFiles"))
        .expect("Windows SDK path unavailable");
    let sdk = PathBuf::from(program_files)
        .join("Windows Kits")
        .join("10")
        .join("bin");
    let mut candidates: Vec<((u32, u32, u32, u32), PathBuf)> = fs::read_dir(&sdk)
        .expect("Windows 10/11 SDK is required to build Prism Player")
        .filter_map(|entry| {
            let path = entry.ok()?.path();
            let name = path.file_name()?.to_str()?;
            let parts: Vec<u32> = name
                .split('.')
                .map(str::parse)
                .collect::<Result<_, _>>()
                .ok()?;
            if parts.len() != 4 {
                return None;
            }
            let compiler = path.join("x64").join("rc.exe");
            if compiler.is_file() {
                Some(((parts[0], parts[1], parts[2], parts[3]), compiler))
            } else {
                None
            }
        })
        .collect();
    candidates.sort_by_key(|c| c.0);
    candidates
        .pop()
        .map(|c| c.1)
        .expect("Windows SDK x64 resource compiler is required")
}

fn main() {
    println!("cargo:rerun-if-changed=assets/prism.ico");
    println!("cargo:rerun-if-changed=assets/prism.rc");
    println!("cargo:rerun-if-changed=assets/prism.manifest");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    assert_eq!(
        env::var("CARGO_CFG_TARGET_ENV").as_deref(),
        Ok("msvc"),
        "Prism Player requires the Windows MSVC toolchain"
    );
    let manifest = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let rc = compiler();
    let resource = out.join("prism.res");
    let output_arg = format!("/fo{}", resource.display());
    let status = Command::new(rc)
        .current_dir(&manifest)
        .arg("/nologo")
        .arg(output_arg)
        .arg(Path::new("assets").join("prism.rc"))
        .status()
        .expect("Could not run Windows resource compiler");
    assert!(
        status.success() && resource.is_file(),
        "Prism resource compilation failed"
    );
    println!("cargo:rustc-link-arg={}", resource.display());
}
