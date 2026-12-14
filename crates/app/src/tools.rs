//! Arke's own tools, from the WinRust programs beside its exe: `rs.exe`'s search server behind the
//! run box and the file query, and the picture viewer that can open pictures instead of the
//! system's program. Nothing is installed with Windows and nothing is registered. The run box runs
//! a line as typed without rust-search; the file query and the process button appear only when
//! their program is beside the exe, and the PhotoView setting only then.

pub(crate) mod cli;
pub(crate) mod panel;
pub(crate) mod search;
