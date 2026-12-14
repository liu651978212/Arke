//! What Arke asks rust-search (`rs.exe`): a query's hits across the drives whose server answers,
//! and the servers themselves. A server reads a volume's MFT, so it needs administrator rights: it
//! is started by an elevated copy of Arke (`tools/cli.rs`), one prompt for all the drives, and it
//! lives until it is stopped or the PC restarts.

use std::path::{Path, PathBuf};
use std::time::Duration;

use super::cli;
use crate::platform::winrust;

/// How long the elevated copy may take to start the servers: its own waits are bounded by
/// `cli::START_TIMEOUT`, and it is one process more than that.
const START_WAIT: Duration = Duration::from_secs(330);
/// How long ending them may take.
const STOP_WAIT: Duration = Duration::from_secs(120);

/// One file a query found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Hit {
    pub(crate) path: PathBuf,
    /// Whether it is a folder: rust-search matches the MFT's folders too.
    pub(crate) dir: bool,
}

/// What a query found.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Hits {
    /// The files the servers sent, in their order.
    pub(crate) paths: Vec<Hit>,
    /// How many more they have than they send (rust-search sends the best 100 of each drive).
    pub(crate) more: usize,
    /// Whether a server answered at all: `false` offers to start the index.
    pub(crate) served: bool,
    /// The fixed NTFS drives whose server didn't answer: the panel offers to start them.
    pub(crate) unserved: Vec<char>,
}

/// One drive's reply, as read.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Reply {
    pub(crate) paths: Vec<PathBuf>,
    pub(crate) more: usize,
}

/// Whether `rs.exe` is beside Arke: without it, what uses rust-search stays hidden.
pub(crate) fn available() -> bool {
    winrust::program(winrust::SEARCH).is_some()
}

/// The drives whose rust-search server answers now.
pub(crate) fn serving() -> Vec<char> {
    winrust::serving()
}

/// Asks every drive whose server answers for the files whose name holds every word of `text`.
/// Blocking: a background thread.
pub(crate) fn query(text: &str) -> Hits {
    let text = text.trim();
    if text.is_empty() {
        return Hits::default();
    }
    let mut hits = Hits::default();
    // Every fixed NTFS drive a server can index. Asking is what tells whether one answers; the
    // drives that don't are offered to be started.
    for drive in winrust::drives() {
        let Some(reply) = winrust::ask(drive, text) else {
            hits.unserved.push(drive);
            continue;
        };
        // A server answered, even if its reply failed to arrive: starting another won't help.
        hits.served = true;
        let Ok(reply) = reply else {
            continue;
        };
        let found = parse(&reply);
        hits.more += found.more;
        for path in found.paths {
            // Whether it is a folder: asked here, off the UI thread, so the list can open it.
            let dir = path.is_dir();
            hits.paths.push(Hit { path, dir });
        }
    }
    hits
}

/// One drive's reply: a path a line, then `"... N more"` when it has more hits than it sends.
pub(crate) fn parse(reply: &str) -> Reply {
    let mut hits = Reply::default();
    for line in reply.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix("...") {
            hits.more += rest
                .split_whitespace()
                .next()
                .and_then(|count| count.parse::<usize>().ok())
                .unwrap_or_default();
        } else {
            hits.paths.push(PathBuf::from(line));
        }
    }
    hits
}

/// Whether `path` names something the run box can start.
pub(crate) fn is_program(path: &Path) -> bool {
    path.extension().is_some_and(|ext| {
        ["exe", "lnk", "bat", "cmd", "com", "msc"]
            .iter()
            .any(|wanted| ext.eq_ignore_ascii_case(wanted))
    })
}

/// Starts a server for every drive that has none, from one elevated copy of Arke (a single UAC
/// prompt). Blocking: a background thread.
pub(crate) fn start_servers() -> std::io::Result<()> {
    let file = winrust::state_file().ok_or_else(no_settings_folder)?;
    // The pipe admits this user even when the elevated copy runs as another administrator (UAC
    // over someone else's session).
    let sid = crate::platform::sys::current_user_sid();
    let code = winrust::run_elevated(
        &cli::arguments(cli::START, &file, sid.as_deref()),
        START_WAIT,
    )?;
    if code != 0 {
        return Err(std::io::Error::other(format!(
            "the elevated copy exited with {code}"
        )));
    }
    Ok(())
}

/// Ends the servers an earlier start left running. Blocking: a background thread.
pub(crate) fn stop_servers() -> std::io::Result<()> {
    let file = winrust::state_file().ok_or_else(no_settings_folder)?;
    let code = winrust::run_elevated(&cli::arguments(cli::STOP, &file, None), STOP_WAIT)?;
    if code != 0 {
        return Err(std::io::Error::other(format!(
            "the elevated copy exited with {code}"
        )));
    }
    Ok(())
}

/// Why there is nowhere to keep the servers' pids.
fn no_settings_folder() -> std::io::Error {
    std::io::Error::other("Arke has no settings folder")
}

#[cfg(test)]
mod tests {
    use super::parse;

    #[test]
    fn a_reply_is_paths_then_how_many_more() {
        let reply = "C:\\Program Files\\Arke\\arke.exe\r\nC:\\Tools\\arke.cmd\r\n... 2553 more\r\n";
        let hits = parse(reply);
        assert_eq!(hits.paths.len(), 2);
        assert_eq!(
            hits.paths.first().map(|p| p.display().to_string()),
            Some("C:\\Program Files\\Arke\\arke.exe".to_owned())
        );
        assert_eq!(hits.more, 2553);
    }

    #[test]
    fn a_reply_with_nothing_is_empty() {
        assert_eq!(parse("").paths.len(), 0);
        assert_eq!(parse("\r\n\r\n").more, 0);
    }
}
