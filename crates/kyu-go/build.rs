//! Builds the bundled Go `cuelang.org/go` `c-archive` from source.

use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

fn main() -> Result<(), String> {
    println!("cargo:rustc-check-cfg=cfg(kyu_go_stub)");
    println!("cargo:rerun-if-env-changed=DOCS_RS");
    println!("cargo:rerun-if-env-changed=KYU_GO_STUB");
    println!("cargo:rerun-if-env-changed=KYU_GO_BIN");

    if env::var_os("DOCS_RS").is_some() || env::var_os("KYU_GO_STUB").is_some() {
        println!("cargo:rustc-cfg=kyu_go_stub");
        return Ok(());
    }

    build_go_archive()
}

fn build_go_archive() -> Result<(), String> {
    let manifest_dir = env::var_os("CARGO_MANIFEST_DIR")
        .map(PathBuf::from)
        .ok_or_else(|| String::from("CARGO_MANIFEST_DIR is not set"))?;
    let out_dir = env::var_os("OUT_DIR")
        .map(PathBuf::from)
        .ok_or_else(|| String::from("OUT_DIR is not set"))?;
    let extractor_dir = manifest_dir.join("extractor");

    emit_rerun_markers(&extractor_dir)?;

    let archive_path = out_dir.join("libkyu_go_extractor.a");
    let go_bin = env::var_os("KYU_GO_BIN").unwrap_or_else(|| "go".into());
    let mut cmd = Command::new(&go_bin);
    cmd.current_dir(&extractor_dir)
        .arg("build")
        .arg("-buildmode=c-archive")
        .arg("-trimpath")
        .arg("-o")
        .arg(&archive_path)
        .arg(".");

    configure_go_target(&mut cmd);

    let output = cmd.output().map_err(|err| {
        format!(
            "failed to launch Go compiler `{}` (install Go or set `KYU_GO_STUB=1`): {err}",
            Path::new(&go_bin).display()
        )
    })?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        return Err(format!(
            "`go build -buildmode=c-archive` failed ({}): {} {}",
            output.status,
            stdout.trim(),
            stderr.trim(),
        ));
    }

    println!("cargo:rustc-link-search=native={}", out_dir.display());
    println!("cargo:rustc-link-lib=static=kyu_go_extractor");
    emit_platform_links();
    Ok(())
}

fn configure_go_target(cmd: &mut Command) {
    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
    let goos = match target_os.as_str() {
        "linux" => Some("linux"),
        "macos" => Some("darwin"),
        "windows" => Some("windows"),
        _ => None,
    };
    let goarch = match target_arch.as_str() {
        "x86_64" => Some("amd64"),
        "aarch64" => Some("arm64"),
        _ => None,
    };
    cmd.env("CGO_ENABLED", "1");
    if let Some(os) = goos {
        cmd.env("GOOS", os);
    }
    if let Some(arch) = goarch {
        cmd.env("GOARCH", arch);
    }
}

fn emit_platform_links() {
    match env::var("CARGO_CFG_TARGET_OS").as_deref() {
        Ok("macos") => {
            println!("cargo:rustc-link-lib=framework=CoreFoundation");
            println!("cargo:rustc-link-lib=framework=Security");
            println!("cargo:rustc-link-lib=resolv");
        }
        Ok("linux") => {
            println!("cargo:rustc-link-lib=pthread");
            println!("cargo:rustc-link-lib=dl");
            println!("cargo:rustc-link-lib=m");
        }
        Ok("windows") => {
            println!("cargo:rustc-link-lib=ws2_32");
            println!("cargo:rustc-link-lib=ntdll");
            println!("cargo:rustc-link-lib=userenv");
        }
        _ => {}
    }
}

fn emit_rerun_markers(dir: &Path) -> Result<(), String> {
    let entries =
        fs::read_dir(dir).map_err(|err| format!("failed to read `{}`: {err}", dir.display()))?;
    for entry in entries {
        let entry = entry.map_err(|err| format!("failed to read directory entry: {err}"))?;
        let path = entry.path();
        if path.is_dir() {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if name != "testdata" {
                emit_rerun_markers(&path)?;
            }
            continue;
        }
        let is_watched = matches!(
            path.extension().and_then(|ext| ext.to_str()),
            Some("go" | "mod" | "sum")
        );
        if is_watched {
            println!("cargo:rerun-if-changed={}", path.display());
        }
    }
    Ok(())
}
