//! `cargo xtask winrust [--profile debug|release] [--target <triple>] [--dest <dir>]`: builds the
//! WinRust programs Arke ships beside its exe (`third_party/winrust`, MIT OR Apache-2.0) and
//! copies them where Arke looks for them.
//!
//! ```text
//! cargo xtask winrust                       debug builds into target\debug\
//! cargo xtask winrust --profile release     release builds into target\release\
//! cargo xtask winrust --profile release --dest target\release-fast
//!                                           the release tools beside a release-fast Arke
//! cargo xtask winrust --target aarch64-pc-windows-msvc --dest dist-arm64\tools
//! ```
//!
//! `rs.exe` (rust-search) is a separate workspace with its own lock file and `panic = "unwind"`,
//! so it takes a second cargo run; the binaries keep the names Arke looks for
//! (`crates/platform/src/windows/winrust.rs`): `rs.exe`, `rtaskmgr-win32.exe`, `photoview.exe`.
//! Nothing is installed with Windows: they are plain files beside `arke.exe`.

use std::path::Path;
use std::process::Command;

use anyhow::{Context as _, Result, bail, ensure};

/// The programs and the name each is shipped under.
const PROGRAMS: [(&str, &str); 3] = [
    ("rtaskmgr-win32.exe", "rtaskmgr-win32.exe"),
    ("photoview.exe", "photoview.exe"),
    ("rs.exe", "rs.exe"),
];

pub(crate) fn run(root: &Path, args: &[String]) -> Result<()> {
    let profile = value_of(args, "--profile").unwrap_or_else(|| "debug".to_owned());
    let release = match profile.as_str() {
        "debug" => false,
        "release" => true,
        other => bail!("unknown profile {other:?}: use debug or release"),
    };
    let target = value_of(args, "--target");
    let dest = value_of(args, "--dest").map_or_else(
        || {
            root.join("target")
                .join(if release { "release" } else { "debug" })
        },
        |dir| root.join(dir),
    );
    std::fs::create_dir_all(&dest).with_context(|| format!("creating {}", dest.display()))?;

    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let winrust_dir = root.join("third_party").join("winrust");
    ensure!(
        winrust_dir.join("Cargo.toml").is_file(),
        "{} is missing",
        winrust_dir.join("Cargo.toml").display()
    );

    // The task manager and the picture viewer, from the vendored workspace.
    let winrust_target = root.join("target").join("winrust");
    let mut command = Command::new(&cargo);
    command.args([
        "build",
        "--locked",
        "-p",
        "rtaskmgr-win32",
        "-p",
        "photoview",
    ]);
    if release {
        command.arg("--release");
    }
    add_target(&mut command, target.as_deref());
    run_cargo(
        command,
        &winrust_dir,
        &winrust_target,
        "building rtaskmgr and photoview",
    )?;

    // rust-search: a workspace of its own, excluded from the vendored one.
    let rs_dir = winrust_dir.join("plugins").join("rust-search");
    ensure!(
        rs_dir.join("Cargo.toml").is_file(),
        "{} is missing",
        rs_dir.join("Cargo.toml").display()
    );
    let rs_target = root.join("target").join("winrust-rs");
    let mut command = Command::new(&cargo);
    command.args(["build", "--locked", "--bin", "rs"]);
    if release {
        command.arg("--release");
    }
    add_target(&mut command, target.as_deref());
    run_cargo(command, &rs_dir, &rs_target, "building rust-search")?;

    let profile_dir = if release { "release" } else { "debug" };
    let built_dir = |target_dir: &Path| {
        let mut path = target_dir.to_path_buf();
        if let Some(target) = &target {
            path.push(target);
        }
        path.join(profile_dir)
    };
    let (winrust_built, rs_built) = (built_dir(&winrust_target), built_dir(&rs_target));
    for (name, shipped) in PROGRAMS {
        let from = if name == "rs.exe" {
            rs_built.join(name)
        } else {
            winrust_built.join(name)
        };
        ensure!(from.is_file(), "{} was not built", from.display());
        let to = dest.join(shipped);
        std::fs::copy(&from, &to)
            .with_context(|| format!("copying {} to {}", from.display(), to.display()))?;
        println!("{} -> {}", from.display(), to.display());
    }
    // The programs' license texts go with them (MIT OR Apache-2.0).
    for name in ["LICENSE-MIT", "LICENSE-APACHE"] {
        let from = winrust_dir.join(name);
        ensure!(from.is_file(), "{} is missing", from.display());
        let to = dest.join(name);
        std::fs::copy(&from, &to)
            .with_context(|| format!("copying {} to {}", from.display(), to.display()))?;
        println!("{} -> {}", from.display(), to.display());
    }
    Ok(())
}

/// `--target <triple>` as cargo's argument.
fn add_target(command: &mut Command, target: Option<&str>) {
    if let Some(target) = target {
        command.args(["--target", target]);
    }
}

fn run_cargo(mut command: Command, dir: &Path, target_dir: &Path, what: &str) -> Result<()> {
    let status = command
        .env("CARGO_TARGET_DIR", target_dir)
        .current_dir(dir)
        .status()
        .with_context(|| format!("{what} in {}", dir.display()))?;
    ensure!(status.success(), "{what} failed");
    Ok(())
}

/// The value after `flag`, if it is there.
fn value_of(args: &[String], flag: &str) -> Option<String> {
    args.iter()
        .position(|arg| arg == flag)
        .and_then(|ix| args.get(ix + 1))
        .cloned()
}
