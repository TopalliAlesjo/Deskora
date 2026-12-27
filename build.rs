//! Embeds icon, version and manifest in `deskora.exe` with Microsoft's own `rc.exe`.
//!
//! No build dependencies on purpose: every build script is one more unsigned executable
//! that an antivirus has to inspect, and helper crates bring several of them.
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

fn main() {
    for path in ["build.rs", "assets/deskora.ico", "assets/deskora.manifest"] {
        println!("cargo:rerun-if-changed={path}");
    }
    println!("cargo:rerun-if-env-changed=DESKORA_RC");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows")
        || env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc")
    {
        return;
    }
    if let Err(error) = embed_resources() {
        // A release without icon and version must not be published by mistake.
        assert!(
            env::var("PROFILE").as_deref() != Ok("release"),
            "Windows resources: {error}"
        );
        println!("cargo:warning=Windows resources not embedded: {error}");
    }
}

fn embed_resources() -> Result<(), String> {
    let root = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").ok_or("no manifest dir")?);
    let out = PathBuf::from(env::var_os("OUT_DIR").ok_or("no output dir")?);
    let script = out.join("deskora.rc");
    let resource = out.join("deskora.res");
    fs::write(&script, resource_script()).map_err(|e| e.to_string())?;
    let compiler = resource_compiler().ok_or("rc.exe not found: install the Windows SDK")?;
    let output = Command::new(&compiler)
        .current_dir(&root)
        .args(["/nologo", "/fo"])
        .arg(&resource)
        .arg(&script)
        .output()
        .map_err(|e| format!("{}: {e}", compiler.display()))?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stdout).into_owned());
    }
    println!(
        "cargo:rustc-link-arg-bin=deskora={}",
        resource.to_string_lossy()
    );
    Ok(())
}

/// The version always comes from Cargo.toml. Numbers replace the names of `windows.h`.
fn resource_script() -> String {
    let part = |name: &str| env::var(name).unwrap_or_else(|_| "0".into());
    let version = part("CARGO_PKG_VERSION");
    let numbers = format!(
        "{},{},{},0",
        part("CARGO_PKG_VERSION_MAJOR"),
        part("CARGO_PKG_VERSION_MINOR"),
        part("CARGO_PKG_VERSION_PATCH")
    );
    format!(
        r#"1 ICON "assets/deskora.ico"
1 24 "assets/deskora.manifest"
1 VERSIONINFO
FILEVERSION {numbers}
PRODUCTVERSION {numbers}
FILEFLAGSMASK 0x3fL
FILEFLAGS 0x0L
FILEOS 0x40004L
FILETYPE 0x1L
FILESUBTYPE 0x0L
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "040904b0"
        BEGIN
            VALUE "CompanyName", "Deskora"
            VALUE "FileDescription", "Deskora - VNC viewer"
            VALUE "FileVersion", "{version}"
            VALUE "InternalName", "deskora"
            VALUE "OriginalFilename", "Deskora.exe"
            VALUE "ProductName", "Deskora"
            VALUE "ProductVersion", "{version}"
        END
    END
    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x0409, 1200
    END
END
"#
    )
}

/// `DESKORA_RC`, or the newest Windows 10/11 SDK in its standard folder.
fn resource_compiler() -> Option<PathBuf> {
    if let Some(path) = env::var_os("DESKORA_RC") {
        return Some(path.into());
    }
    let kits = env::var_os("WindowsSdkDir")
        .map(PathBuf::from)
        .or_else(|| {
            Some(
                Path::new(&env::var_os("ProgramFiles(x86)")?)
                    .join("Windows Kits")
                    .join("10"),
            )
        })?;
    let version = |path: &Path| -> Option<Vec<u32>> {
        path.file_name()?
            .to_str()?
            .split('.')
            .map(|n| n.parse().ok())
            .collect()
    };
    fs::read_dir(kits.join("bin"))
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .filter_map(|dir| Some((version(&dir)?, dir.join("x64").join("rc.exe"))))
        .filter(|(_, compiler)| compiler.is_file())
        .max()
        .map(|(_, compiler)| compiler)
}
