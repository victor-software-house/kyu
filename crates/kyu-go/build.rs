//! Builds the bundled Go `cuelang.org/go` `c-archive` from source.

use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

fn main() -> Result<(), String> {
    println!("cargo:rustc-check-cfg=cfg(kyu_go_stub)");
    println!("cargo:rustc-check-cfg=cfg(kyu_go_musl_init)");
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
        .arg("-trimpath");

    configure_go_target(&mut cmd);

    cmd.arg("-o").arg(&archive_path).arg(".");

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

    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if target_os == "linux" && target_env == "musl" {
        let target_arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
        repack_musl_go_archive(&archive_path, &out_dir, &target_arch)?;
        println!("cargo:rustc-cfg=kyu_go_musl_init");
    }

    println!("cargo:rustc-link-search=native={}", out_dir.display());
    println!("cargo:rustc-link-lib=static=kyu_go_extractor");
    emit_platform_links();
    Ok(())
}

/// Strips Go's `.init_array` on `musl` and exports `_rt0_*_linux_lib` as
/// `__kyu_go_rt0_lib` so Rust calls it once with valid `(argc, argv, envp)`.
///
/// `musl` runs `.init_array` with no args, while Go reads `(argc, argv)` from
/// registers and faults in `runtime.sysargs`.
fn repack_musl_go_archive(
    archive_path: &Path,
    out_dir: &Path,
    target_arch: &str,
) -> Result<(), String> {
    let rt0_sym = match target_arch {
        "x86_64" => "_rt0_amd64_linux_lib",
        "aarch64" => "_rt0_arm64_linux_lib",
        other => {
            return Err(format!(
                "unsupported Linux musl architecture `{other}` for Go `c-archive` init shim"
            ));
        }
    };

    let ar_bin = resolve_tool_bin("AR", "ar");
    let objcopy_bin = resolve_tool_bin("OBJCOPY", "objcopy");

    let repack_dir = out_dir.join("musl_repack");
    if repack_dir.exists() {
        fs::remove_dir_all(&repack_dir)
            .map_err(|err| format!("failed to clear `{}`: {err}", repack_dir.display()))?;
    }
    fs::create_dir_all(&repack_dir)
        .map_err(|err| format!("failed to create `{}`: {err}", repack_dir.display()))?;

    run_tool(
        Command::new(&ar_bin)
            .current_dir(&repack_dir)
            .arg("x")
            .arg(archive_path),
        "ar x",
    )?;

    let go_obj = repack_dir.join("go.o");
    if !go_obj.is_file() {
        return Err(format!(
            "Go `c-archive` `{}` did not contain expected `go.o` member",
            archive_path.display()
        ));
    }

    run_tool(
        Command::new(&objcopy_bin)
            .current_dir(&repack_dir)
            .arg(format!("--globalize-symbol={rt0_sym}"))
            .arg("--remove-section=.init_array")
            .arg(&go_obj),
        "objcopy --globalize-symbol",
    )?;
    run_tool(
        Command::new(&objcopy_bin)
            .current_dir(&repack_dir)
            .arg("--redefine-sym")
            .arg(format!("{rt0_sym}=__kyu_go_rt0_lib"))
            .arg(&go_obj),
        "objcopy --redefine-sym",
    )?;

    let mut members = Vec::new();
    let entries = fs::read_dir(&repack_dir)
        .map_err(|err| format!("failed to read `{}`: {err}", repack_dir.display()))?;
    for entry in entries {
        let entry = entry.map_err(|err| format!("failed to read repack entry: {err}"))?;
        let path = entry.path();
        if path.extension().and_then(|ext| ext.to_str()) == Some("o") {
            members.push(path);
        }
    }
    members.sort();
    if members.is_empty() {
        return Err(String::from(
            "repacked Go `c-archive` contained no `.o` files",
        ));
    }

    fs::remove_file(archive_path)
        .map_err(|err| format!("failed to replace `{}`: {err}", archive_path.display()))?;
    let mut ar_cmd = Command::new(&ar_bin);
    ar_cmd.arg("rcs").arg(archive_path);
    for member in &members {
        ar_cmd.arg(member);
    }
    run_tool(&mut ar_cmd, "ar rcs")?;
    Ok(())
}

fn resolve_tool_bin(env_key: &str, default_bin: &str) -> String {
    println!("cargo:rerun-if-env-changed={env_key}");
    env::var(env_key)
        .ok()
        .filter(|val| !val.trim().is_empty())
        .unwrap_or_else(|| String::from(default_bin))
}

fn run_tool(cmd: &mut Command, label: &str) -> Result<(), String> {
    let output = cmd
        .output()
        .map_err(|err| format!("failed to launch `{label}`: {err}"))?;
    if !output.status.success() {
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "`{label}` failed ({}): {} {}",
            output.status,
            stdout.trim(),
            stderr.trim(),
        ));
    }
    Ok(())
}

fn configure_go_target(cmd: &mut Command) {
    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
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
    if let Some(cc) = resolve_target_cc() {
        cmd.env("CC", cc);
    }
    if target_env == "musl" {
        cmd.args(["-tags", "netgo,osusergo"]);
    }
}

fn resolve_target_cc() -> Option<String> {
    let mut keys = Vec::with_capacity(4);
    if let Ok(target) = env::var("TARGET") {
        let underscored = target.replace('-', "_");
        keys.push(format!("CC_{target}"));
        if underscored != target {
            keys.push(format!("CC_{underscored}"));
        }
    }
    keys.push(String::from("TARGET_CC"));
    keys.push(String::from("CC"));

    for key in &keys {
        println!("cargo:rerun-if-env-changed={key}");
    }
    keys.into_iter()
        .find_map(|key| env::var(&key).ok().filter(|val| !val.trim().is_empty()))
}

fn emit_platform_links() {
    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    match target_os.as_str() {
        "macos" => {
            println!("cargo:rustc-link-lib=framework=CoreFoundation");
            println!("cargo:rustc-link-lib=framework=Security");
            println!("cargo:rustc-link-lib=resolv");
        }
        "linux" if target_env != "musl" => {
            println!("cargo:rustc-link-lib=pthread");
            println!("cargo:rustc-link-lib=dl");
            println!("cargo:rustc-link-lib=m");
        }
        "windows" => {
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
