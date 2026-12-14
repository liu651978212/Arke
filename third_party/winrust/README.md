# WinRust, vendored

Source: <https://github.com/Lemxy/WinRust> (MIT OR Apache-2.0). Arke builds three of its programs
and ships them beside `arke.exe`, or in a `tools\` folder beside it:

| Program | Built from | Arke uses it for |
| --- | --- | --- |
| `rs.exe` | `plugins/rust-search` | Run box and file query: a per-drive Named Pipe server (`\\.\pipe\rs-search-<drive>`) that answers from the NTFS MFT |
| `rtaskmgr-win32.exe` | `plugins/rtaskmgr-win32` | The tools panel's "View processes" button |
| `photoview.exe` | `plugins/photoview` | Opening pictures, when Settings › Integration › Other programs says so |

`third_party/winrust` keeps the common library and those three plugins, byte for byte from upstream
(commit `92bdf064a72f9332487d6403fb8e2da7196d98f9`, 2026-12-13). Everything else in upstream is
left out: the other plugins, Payload.txt, the installer and the localizations Arke does not build.
`rust-search` stays a workspace of its own, as upstream has it, so it keeps its `Cargo.lock` and
its `panic = "unwind"` profile: one panicking search thread must not abort the server.

Nothing here is installed with Windows. Arke starts the programs as plain child processes and
registers no shell extension, file association, service or scheduled task. The search server reads
a volume's MFT, so it needs administrator rights: Arke asks once through an elevated copy of
itself (`arke.exe --rust-search-start <file>`) and records the server pids in
`%APPDATA%\Arke\rust-search-servers.txt`. The servers keep running until they are stopped or the
PC restarts; the `--rust-search-stop <file>` command line ends them.

## Building

`cargo xtask winrust` builds all three and copies them where Arke looks:

```text
cargo xtask winrust                                   target\debug\
cargo xtask winrust --profile release                 target\release\
cargo xtask winrust --profile release --dest target\release-fast
cargo xtask winrust --target aarch64-pc-windows-msvc --dest dist-arm64\tools
```

It runs cargo twice: once in this folder (`rtaskmgr-win32`, `photoview`) and once in
`plugins/rust-search` (the `rs` binary). Both need the MSVC C++ build tools (for `rc.exe`, which
embeds the icons and manifests) and the Rust toolchain the repository's `rust-toolchain.toml`
pins.

`build.bat` runs it after a debug, release or release-fast build. `cargo xtask build` (the release
packaging) builds the release binaries for each architecture and passes them to the installer,
which puts them in `tools\` under the install folder.

## License

MIT OR Apache-2.0, as upstream. The texts are in `LICENSE-MIT` and `LICENSE-APACHE` here; they are
installed with the programs. See `THIRD_PARTY_NOTICES.md` at the repository root.
