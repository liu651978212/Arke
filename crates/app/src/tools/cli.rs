//! `arke --rust-search-start <file> [sid]` and `--rust-search-stop <file>`: what an elevated copy
//! of Arke does about the rust-search servers. It starts `rs --serve` for the fixed NTFS drives
//! that have no server yet, waits until each server answers on its pipe, and keeps their pids in
//! `<file>`; or ends the pids that file lists.
//!
//! Nothing else runs for these: no window, no residency, no settings, and nothing is installed with
//! Windows.

use std::fmt::Write as _;
use std::path::Path;
use std::time::{Duration, Instant};

use crate::platform::winrust;

/// Starts a server for every drive that has none.
pub(crate) const START: &str = "--rust-search-start";
/// Ends the servers `<file>` lists.
pub(crate) const STOP: &str = "--rust-search-stop";
/// How long just-started servers may take to open their pipes, all together: a big drive scans
/// its MFT before it answers. The parent waits a little longer than this (`search.rs`).
const START_TIMEOUT: Duration = Duration::from_secs(240);

/// The command line that asks for `flag` with `file`. `sid`, for START, is the interactive user's
/// SID, which the server's pipe admits (the elevated copy may run as another administrator).
pub(crate) fn arguments(flag: &str, file: &Path, sid: Option<&str>) -> String {
    let mut line = format!("{flag} \"{}\"", file.display());
    if let Some(sid) = sid {
        let _ = write!(line, " \"{sid}\"");
    }
    line
}

/// The exit code when the command line asks for the servers to be started or stopped, `None` for
/// every other command line.
pub(crate) fn run(args: &[String]) -> Option<std::process::ExitCode> {
    let flag = args.get(1)?.as_str();
    if flag != START && flag != STOP {
        return None;
    }
    let Some(file) = args.get(2) else {
        return Some(std::process::ExitCode::FAILURE);
    };
    // The elevated copy takes no path but Arke's own pid file: a command line can't aim its write
    // or its kill anywhere else.
    let file = Path::new(file);
    if !winrust::is_state_file(file) {
        log::warn!("{flag}: not Arke's rust-search pid file");
        return Some(std::process::ExitCode::FAILURE);
    }
    let sid = (flag == START)
        .then(|| args.get(3))
        .flatten()
        .map(String::as_str);
    Some(match apply(flag, file, sid) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(err) => {
            log::warn!("{flag}: {err}");
            std::process::ExitCode::FAILURE
        }
    })
}

fn apply(flag: &str, file: &Path, sid: Option<&str>) -> std::io::Result<()> {
    let mut servers = winrust::read_pids(file)?;
    if flag == STOP {
        // The image each server was started from says which process is ours. A file from before
        // the image was kept has none: the current rs.exe is the best guess, and if there is
        // none the server is kept rather than killed blindly.
        let current = winrust::program(winrust::SEARCH);
        let mut to_stop = Vec::new();
        let mut left = Vec::new();
        for (pid, image) in &servers {
            let image = if image.as_os_str().is_empty() {
                let Some(current) = &current else {
                    left.push((*pid, image.clone()));
                    continue;
                };
                current.clone()
            } else {
                image.clone()
            };
            to_stop.push((*pid, image));
        }
        let mut still = winrust::stop_servers(&to_stop);
        still.extend(left);
        log::info!(
            "rust-search: {} server(s) stopped, {} left",
            servers.len() - still.len(),
            still.len()
        );
        if still.is_empty() {
            return std::fs::remove_file(file).or_else(|err| match err.kind() {
                std::io::ErrorKind::NotFound => Ok(()),
                _ => Err(err),
            });
        }
        // The ones that couldn't be ended stay for a later try.
        winrust::write_pids(file, &still)?;
        return Err(std::io::Error::other(format!(
            "{} server(s) could not be stopped",
            still.len()
        )));
    }
    let rs = winrust::program(winrust::SEARCH)
        .ok_or_else(|| std::io::Error::other("rs.exe is not beside Arke"))?;
    // Start every drive first so their MFT scans run together, then wait for the pipes with one
    // deadline for all: a big drive loads its index before it answers.
    let (mut started, mut failed) = (0usize, 0usize);
    let mut waiting: Vec<(char, u32)> = Vec::new();
    for drive in winrust::drives() {
        if winrust::serves(drive) {
            started += 1;
            continue;
        }
        match winrust::start_server(&rs, drive, sid) {
            Ok(pid) => {
                log::info!("rust-search: {drive}: started, pid {pid}");
                servers.push((pid, rs.clone()));
                waiting.push((drive, pid));
            }
            // One drive that can't be indexed (a volume Windows keeps to itself) leaves the others.
            Err(err) => {
                log::warn!("rust-search: {drive}: {err}");
                failed += 1;
            }
        }
    }
    let deadline = Instant::now() + START_TIMEOUT;
    while !waiting.is_empty() && Instant::now() < deadline {
        waiting.retain(|(drive, pid)| {
            if winrust::serves(*drive) {
                started += 1;
                false
            } else if !winrust::alive(*pid) {
                failed += 1;
                false
            } else {
                true
            }
        });
        if !waiting.is_empty() {
            std::thread::sleep(Duration::from_millis(250));
        }
    }
    for (drive, pid) in &waiting {
        if winrust::alive(*pid) {
            // Still preparing: the server is kept, and may answer later.
            started += 1;
            log::warn!("rust-search: {drive}: still preparing after {START_TIMEOUT:?}");
        } else {
            failed += 1;
        }
    }
    // A server that exited while another started is no pid to keep.
    servers.retain(|(pid, _)| winrust::alive(*pid));
    winrust::write_pids(file, &servers)?;
    if started == 0 && failed > 0 {
        return Err(std::io::Error::other("no search server started"));
    }
    Ok(())
}
