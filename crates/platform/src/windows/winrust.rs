//! The WinRust programs Arke ships beside its own exe (`third_party/winrust`): where they are,
//! and rust-search's named-pipe protocol (`\\.\pipe\rs-search-<drive>`).
//!
//! Nothing here registers anything with Windows. The programs are started as plain child
//! processes. `rs --serve` needs administrator rights (it reads the NTFS MFT), so Arke starts it
//! through an elevated copy of itself (`--rust-search-start`), never as a service or a scheduled
//! task; the server is detached and keeps running until it is stopped or the PC restarts.

use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::Duration;

use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW};
use windows::Win32::System::Threading::{
    GetExitCodeProcess, OpenProcess, PROCESS_NAME_FORMAT, PROCESS_QUERY_LIMITED_INFORMATION,
    PROCESS_TERMINATE, QueryFullProcessImageNameW, TerminateProcess,
};
use windows::core::{PCWSTR, PWSTR};

/// `ERROR_PIPE_BUSY`: the server's one pipe instance is taken by another client.
const ERROR_PIPE_BUSY: i32 = 231;
/// How long to wait for a busy pipe: the server answers a query in milliseconds, so a few short
/// waits are enough.
const PIPE_RETRY_ATTEMPTS: usize = 25;
const PIPE_RETRY_DELAY: Duration = Duration::from_millis(5);
/// The server reads a query with one `read` of 4096 bytes, so a longer one is cut here.
const QUERY_MAX: usize = 4000;
/// `GetDriveTypeW`: a fixed disk.
const DRIVE_FIXED: u32 = 3;

/// The program `name` (`rs.exe`, `rtaskmgr-win32.exe`, `photoview.exe`) beside Arke's own exe, or
/// in a `tools` folder beside it. `None` when it isn't there: the feature stays hidden.
pub fn program(name: &str) -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    [dir.join(name), dir.join("tools").join(name)]
        .into_iter()
        .find(|path| path.is_file())
}

/// The pipe `drive`'s rust-search server answers on.
pub fn pipe_name(drive: char) -> String {
    format!(r"\\.\pipe\rs-search-{}", drive.to_ascii_uppercase())
}

/// Asks `drive`'s rust-search server for the files whose name holds every word of `query`.
/// `None` means no server answers on that drive; the reply is its lines: paths first, then
/// `"... N more"` when the drive has more hits than it sends.
pub fn ask(drive: char, query: &str) -> Option<io::Result<String>> {
    let name = pipe_name(drive);
    let mut attempt = 0;
    let pipe = loop {
        match OpenOptions::new().read(true).write(true).open(&name) {
            Ok(pipe) => break pipe,
            Err(err) if err.kind() == io::ErrorKind::NotFound => return None,
            Err(err)
                if err.raw_os_error() == Some(ERROR_PIPE_BUSY) && attempt < PIPE_RETRY_ATTEMPTS =>
            {
                attempt += 1;
                thread::sleep(PIPE_RETRY_DELAY);
            }
            Err(err) => return Some(Err(err)),
        }
    };
    Some(reply(pipe, query))
}

/// Whether a rust-search server answers on `drive`.
pub fn serves(drive: char) -> bool {
    OpenOptions::new()
        .read(true)
        .write(true)
        .open(pipe_name(drive))
        .is_ok()
}

/// The letters of all mounted drives. Cheap: no volume is touched, so sleeping disks stay asleep.
pub fn drive_letters() -> Vec<char> {
    // SAFETY: plain Win32 call without arguments.
    let mask = unsafe { GetLogicalDrives() };
    (0..26)
        .filter(|bit| mask & (1 << bit) != 0)
        .map(|bit| (b'A' + bit as u8) as char)
        .collect()
}

/// The fixed NTFS drives: what a rust-search server can index.
pub fn fixed_ntfs_drives() -> Vec<char> {
    drive_letters()
        .into_iter()
        .filter(|drive| is_fixed_ntfs(*drive))
        .collect()
}

fn is_fixed_ntfs(drive: char) -> bool {
    let root = arke_core::wide(format!("{drive}:\\"));
    // SAFETY: root is a NUL-terminated "X:\" wide string; GetDriveTypeW reads local mount info.
    if unsafe { GetDriveTypeW(PCWSTR(root.as_ptr())) } != DRIVE_FIXED {
        return false;
    }
    let mut system = [0u16; 261];
    // SAFETY: as above; system is a valid buffer passed with its length.
    let read = unsafe {
        GetVolumeInformationW(
            PCWSTR(root.as_ptr()),
            None,
            None,
            None,
            None,
            Some(&mut system[..]),
        )
    };
    read.is_ok()
        && String::from_utf16_lossy(&system)
            .trim_end_matches('\0')
            .eq_ignore_ascii_case("NTFS")
}

/// `GetExitCodeProcess`: the process is still running.
const STILL_ACTIVE: u32 = 259;

/// Starts `rs --serve` for `drive` as a process of its own (no console, no window), which keeps
/// running after this process exits, and returns its pid. `allow` is the interactive user's SID,
/// which the server's pipe then admits (an administrator elevated over someone else's session
/// would otherwise own a pipe that user can't open). Needs administrator rights: `rs` reads the
/// volume's MFT.
pub fn start_server(rs: &Path, drive: char, allow: Option<&str>) -> io::Result<u32> {
    let letter = drive.to_ascii_uppercase().to_string();
    let mut command = Command::new(rs);
    command.args(["-d", letter.as_str(), "--serve"]);
    if let Some(sid) = allow {
        command.args(["--allow", sid]);
    }
    super::process::without_any_console(&mut command);
    Ok(command.spawn()?.id())
}

/// Whether process `pid` is still running. A pid that is gone, or reused by something that has
/// already exited, is not.
pub fn alive(pid: u32) -> bool {
    // SAFETY: plain Win32 call with a pid; a pid that is gone is an error, not a handle.
    let Ok(handle) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }) else {
        return false;
    };
    let mut code = 0u32;
    // SAFETY: handle is an open process handle; code is a valid out value.
    let read = unsafe { GetExitCodeProcess(handle, &raw mut code) };
    // SAFETY: handle was opened here and is not used again.
    let _ = unsafe { CloseHandle(handle) };
    read.is_ok() && code == STILL_ACTIVE
}

/// Starts `program` with `args` as a process of its own (no console window) and returns once it
/// has started. The WinRust programs beside Arke are plain child processes: nothing is installed
/// with Windows.
pub fn start_detached(program: &Path, args: &[&std::ffi::OsStr]) -> io::Result<()> {
    let mut command = Command::new(program);
    command.args(args);
    super::process::without_any_console(&mut command);
    command.spawn()?;
    Ok(())
}

/// Ends these rust-search servers, each with the `rs.exe` it was started from, and returns the
/// ones still running: a server that could not be ended, or whose pid now belongs to another
/// program. A pid whose image is gone, or is not an `rs.exe`, is dropped.
pub fn stop_servers(servers: &[(u32, PathBuf)]) -> Vec<(u32, PathBuf)> {
    servers
        .iter()
        .filter(|(pid, expected)| !stop_one(*pid, expected))
        .cloned()
        .collect()
}

/// Ends process `pid` when it is the `rs.exe` at `expected`; whether the server can be forgotten.
fn stop_one(pid: u32, expected: &Path) -> bool {
    if !alive(pid) {
        return true;
    }
    // SAFETY: plain Win32 call with a pid; a pid that is gone is an error, not a handle.
    let Ok(handle) = (unsafe {
        OpenProcess(
            PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION,
            false,
            pid,
        )
    }) else {
        // Still running and not ours to open: keep it to try again later.
        return false;
    };
    let Some(image) = image_path(handle) else {
        // Its image can't be read: not something to kill blindly.
        // SAFETY: handle was opened here and is not used again.
        let _ = unsafe { CloseHandle(handle) };
        return false;
    };
    // The path may have changed since the server started (an update, a moved install): the
    // recorded image is what says this is ours. Another `rs.exe` must not be killed in its place.
    let ours = same_image(&image, expected);
    let ended = ours && {
        // SAFETY: handle is an open process handle, valid until it is closed below.
        unsafe { TerminateProcess(handle, 1) }.is_ok()
    };
    // SAFETY: handle was opened here and is not used again.
    let _ = unsafe { CloseHandle(handle) };
    if ours {
        ended || !alive(pid)
    } else {
        // A reused number that is no longer `rs.exe` is no server; another `rs.exe` is kept.
        !ends_rs_exe(&image)
    }
}

/// Whether two image paths name the same file, ignoring case and the verbatim prefix.
fn same_image(image: &Path, expected: &Path) -> bool {
    normalize_image(image) == normalize_image(expected)
}

fn normalize_image(path: &Path) -> String {
    let path = path.to_string_lossy().to_ascii_lowercase();
    match path.strip_prefix(r"\\?\") {
        Some(rest) => rest.to_owned(),
        None => path,
    }
}

fn ends_rs_exe(path: &Path) -> bool {
    path.file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case("rs.exe"))
}

/// The image path of the process `handle`. The buffer grows: a deep install path can be longer
/// than MAX_PATH.
fn image_path(handle: HANDLE) -> Option<PathBuf> {
    let mut size = 512usize;
    loop {
        let mut path = vec![0u16; size];
        let mut len = size as u32;
        // SAFETY: handle is an open process handle; path and len are valid out values.
        let read = unsafe {
            QueryFullProcessImageNameW(
                handle,
                PROCESS_NAME_FORMAT(0),
                PWSTR(path.as_mut_ptr()),
                &raw mut len,
            )
        };
        if read.is_ok() {
            return Some(PathBuf::from(String::from_utf16_lossy(
                &path[..len as usize],
            )));
        }
        // A path longer than the buffer asks for another try; past any Windows path, give up.
        if size >= 32_768 {
            return None;
        }
        size *= 2;
    }
}

fn reply(mut pipe: File, query: &str) -> io::Result<String> {
    // The server reads the query with a single read, so it has to arrive in one write and fit in
    // it; a cut that would split a character is moved back to the character's start.
    let mut end = query.len().min(QUERY_MAX);
    while !query.is_char_boundary(end) {
        end -= 1;
    }
    pipe.write_all(&query.as_bytes()[..end])?;
    pipe.flush()?;
    let (mut out, mut chunk) = (Vec::new(), vec![0u8; 1 << 16]);
    loop {
        match pipe.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => out.extend_from_slice(&chunk[..n]),
            // The server ends its reply by hanging up: BROKEN_PIPE (109) / NOT_CONNECTED (233) is
            // the end of it.
            Err(err) if matches!(err.raw_os_error(), Some(109 | 233)) => break,
            Err(err) => return Err(err),
        }
    }
    Ok(String::from_utf8_lossy(&out).into_owned())
}

#[cfg(test)]
mod tests {
    use super::{drive_letters, fixed_ntfs_drives, pipe_name, program};

    #[test]
    fn a_pipe_is_named_after_its_drive() {
        assert_eq!(pipe_name('c'), r"\\.\pipe\rs-search-C");
    }

    #[test]
    fn the_system_drive_is_a_fixed_ntfs_drive() {
        let letters = drive_letters();
        assert!(letters.contains(&'C'), "{letters:?}");
        assert!(fixed_ntfs_drives().contains(&'C'));
    }

    #[test]
    fn a_program_that_is_not_there_is_not_found() {
        assert!(program("arke-no-such-program.exe").is_none());
    }
}
