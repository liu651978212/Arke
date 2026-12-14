//! The WinRust programs Arke ships beside its own exe (`third_party/winrust`), under names that
//! don't say which system they come from: where they are, what Arke asks of them, and how the
//! rust-search servers come and go.
//!
//! Nothing here installs anything with Windows. The programs are plain child processes, and the
//! rust-search servers (which read a volume's MFT and so need administrator rights) are started by
//! an elevated copy of Arke itself, never by a service or a scheduled task.

use std::fmt::Write as _;
use std::io;
use std::path::{Path, PathBuf};

use super::paths;

/// rust-search's program.
pub(crate) const SEARCH: &str = "rs.exe";
/// The task manager "View processes" opens.
pub(crate) const TASK_MANAGER: &str = "rtaskmgr-win32.exe";
/// The picture viewer Arke can open pictures with.
pub(crate) const PHOTO_VIEWER: &str = "photoview.exe";

/// The file that keeps the rust-search servers' pids: an elevated process can't be ended by one
/// that isn't, so the elevated copy of Arke that started them records here which to end.
const STATE_FILE: &str = "rust-search-servers.txt";

/// `name` beside Arke's own exe, or in a `tools` folder beside it. `None` when it isn't there, and
/// what needs it stays hidden.
pub(crate) fn program(name: &str) -> Option<PathBuf> {
    arke_platform::windows::winrust::program(name)
}

/// The fixed NTFS drives: what a rust-search server can index.
pub(crate) fn drives() -> Vec<char> {
    arke_platform::windows::winrust::fixed_ntfs_drives()
}

/// Whether a rust-search server answers on `drive` now.
pub(crate) fn serves(drive: char) -> bool {
    arke_platform::windows::winrust::serves(drive)
}

/// The drives whose rust-search server answers now. Only the mounted drive letters are looked at:
/// checking each pipe is cheap, while asking the volumes their file system is not. Blocking: a
/// background thread.
pub(crate) fn serving() -> Vec<char> {
    arke_platform::windows::winrust::drive_letters()
        .into_iter()
        .filter(|drive| serves(*drive))
        .collect()
}

/// Asks `drive`'s server for the files whose name holds every word of `query`: its reply, or
/// `None` when no server answers there. Blocking: a background thread.
pub(crate) fn ask(drive: char, query: &str) -> Option<io::Result<String>> {
    arke_platform::windows::winrust::ask(drive, query)
}

/// Starts `rs --serve` for `drive` as a process of its own, which outlives this one, and returns
/// its pid. `allow` is the interactive user's SID, admitted by the server's pipe. Needs
/// administrator rights: `rs` reads the volume's MFT.
pub(crate) fn start_server(rs: &Path, drive: char, allow: Option<&str>) -> io::Result<u32> {
    arke_platform::windows::winrust::start_server(rs, drive, allow)
}

/// Ends these servers, each with the `rs.exe` it was started from, returning the ones that are
/// still running (one that could not be ended, or whose pid now belongs to another program).
pub(crate) fn stop_servers(servers: &[(u32, PathBuf)]) -> Vec<(u32, PathBuf)> {
    arke_platform::windows::winrust::stop_servers(servers)
}

/// Whether process `pid` is still running.
pub(crate) fn alive(pid: u32) -> bool {
    arke_platform::windows::winrust::alive(pid)
}

/// Starts the process viewer beside Arke (`rtaskmgr-win32.exe`); `Ok` once it has started. A
/// separate program, as a child process: nothing is installed with Windows.
pub(crate) fn open_process_viewer() -> io::Result<()> {
    let program = program(TASK_MANAGER)
        .ok_or_else(|| io::Error::other("rtaskmgr-win32.exe is not beside Arke"))?;
    arke_platform::windows::winrust::start_detached(&program, &[])
}

/// Opens `path` with the picture viewer beside Arke (`photoview.exe`); `Ok` once it has started.
/// A separate program, as a child process: Windows' file associations stay as they are.
pub(crate) fn open_photo_viewer(path: &Path) -> io::Result<()> {
    let program = program(PHOTO_VIEWER)
        .ok_or_else(|| io::Error::other("photoview.exe is not beside Arke"))?;
    arke_platform::windows::winrust::start_detached(&program, &[path.as_os_str()])
}

/// The picture types `photoview.exe` decodes (its own list, `third_party/winrust`).
pub(crate) fn is_photo(path: &Path) -> bool {
    const EXTS: [&str; 11] = [
        "jpg", "jpeg", "jfif", "png", "bmp", "gif", "tif", "tiff", "webp", "heic", "avif",
    ];
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| EXTS.iter().any(|known| ext.eq_ignore_ascii_case(known)))
}

/// Where the servers' pids are kept.
pub(crate) fn state_file() -> Option<PathBuf> {
    paths::roaming_file(STATE_FILE)
}

/// The servers in `file`, one `<pid>⇥<image>` a line; empty when it isn't there. A file that
/// can't be read (other than by being absent) is an error: its servers are the only record of
/// the elevated processes.
pub(crate) fn read_pids(file: &Path) -> io::Result<Vec<(u32, PathBuf)>> {
    match std::fs::read_to_string(file) {
        Ok(text) => Ok(text
            .lines()
            .filter_map(|line| {
                let line = line.trim();
                if line.is_empty() {
                    return None;
                }
                // A file from before the image was kept: no path, the current one is used.
                let (pid, image) = line.split_once('\t').unwrap_or((line, ""));
                Some((pid.parse().ok()?, PathBuf::from(image)))
            })
            .collect()),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(err) => Err(err),
    }
}

/// Writes the servers to `file`, one `<pid>⇥<image>` a line, oldest first and without repeats;
/// the folder is made when it isn't there yet (a first run may not have saved settings). The file
/// is replaced as a whole (written beside, then renamed), so a crash can't leave it half written.
pub(crate) fn write_pids(file: &Path, servers: &[(u32, PathBuf)]) -> io::Result<()> {
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let unique: std::collections::BTreeSet<(u32, PathBuf)> = servers.iter().cloned().collect();
    let mut text = String::new();
    for (pid, image) in &unique {
        let _ = writeln!(text, "{pid}\t{}", image.display());
    }
    let temp = file.with_extension(format!("{}.tmp", std::process::id()));
    std::fs::write(&temp, text)?;
    std::fs::rename(&temp, file)
}

/// Whether `path` is the server pid file (`rust-search-servers.txt`): the elevated copy takes no
/// other name, so its write or kill can't be aimed at an arbitrary file.
pub(crate) fn is_state_file(path: &Path) -> bool {
    path.file_name()
        .is_some_and(|name| name.to_string_lossy() == STATE_FILE)
}

/// Runs this copy of Arke with `args` as administrator (one UAC prompt) and waits up to
/// `timeout` for it: its exit code, or why it didn't run. Blocking: a background thread.
pub(crate) fn run_elevated(args: &str, timeout: std::time::Duration) -> io::Result<u32> {
    let exe = std::env::current_exe()?;
    arke_platform::windows::run_elevated_within(&exe, args, timeout)
        .map_err(|err| io::Error::other(format!("{err:?}")))
}
