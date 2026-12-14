//! GPUI tests for the tools panel (`tools/panel.rs`, `workspace/tools_overlay.rs`): the run box's
//! typed line, the two modes, and closing. The file query itself talks to rust-search over a
//! Named Pipe, which a test machine has no server for; the keys, the command line and the panel
//! are what these tests check.

use super::*;
use crate::tools::panel::{Mode, ToolsPanel};

fn open_tools(cx: &mut VisualTestContext, ws: &Entity<Workspace>) -> Entity<ToolsPanel> {
    ws.update(cx, |ws, _| {
        ws.tools.open.as_ref().map(|(panel, _)| panel.clone())
    })
    .expect("the tools panel should be open")
}

#[gpui::test]
fn ctrl_alt_r_runs_the_typed_line_in_the_folder(cx: &mut TestAppContext) {
    let fs = FakeFs::new();
    fs.insert_many(r"C:\tools", 1);
    let shell = Arc::new(FakeShell::default());
    let (ws, cx) = setup_workspace_with(cx, fs, Arc::clone(&shell), r"C:\tools");
    let view = ws.update(cx, |ws, _| ws.active_view().clone());
    wait_until(cx, &view, "load", loaded(r"C:\tools"));

    cx.simulate_keystrokes("ctrl-alt-r");
    cx.run_until_parked();
    let panel = open_tools(cx, &ws);
    assert_eq!(panel.read_with(cx, |panel, _| panel.mode()), Mode::Run);

    cx.simulate_input("notepad");
    cx.simulate_keystrokes("enter");
    wait_shell_in(cx, "run notepad", || !shell.ran.lock().is_empty());
    assert_eq!(
        shell.ran.lock().clone(),
        [("notepad".to_string(), PathBuf::from(r"C:\tools"))]
    );
    assert!(
        ws.update(cx, |ws, _| ws.tools.open.is_none()),
        "the panel closes when its line runs"
    );
}

#[gpui::test]
fn ctrl_alt_f_opens_the_file_query_and_escape_closes_it(cx: &mut TestAppContext) {
    let fs = FakeFs::new();
    fs.insert_many(r"C:\tools", 1);
    let (ws, cx) = setup_workspace(cx, fs, r"C:\tools");
    let view = ws.update(cx, |ws, _| ws.active_view().clone());
    wait_until(cx, &view, "load", loaded(r"C:\tools"));

    cx.simulate_keystrokes("ctrl-alt-f");
    cx.run_until_parked();
    let panel = open_tools(cx, &ws);
    assert_eq!(panel.read_with(cx, |panel, _| panel.mode()), Mode::Find);
    // Esc gives the folder its keyboard back and closes the panel.
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(ws.update(cx, |ws, _| ws.tools.open.is_none()));
}

#[gpui::test]
fn the_run_box_still_runs_without_rust_search(cx: &mut TestAppContext) {
    // No rs.exe beside the test exe: the typed line is the only row, and Enter runs it.
    let fs = FakeFs::new();
    fs.insert_many(r"C:\tools", 1);
    let shell = Arc::new(FakeShell::default());
    let (ws, cx) = setup_workspace_with(cx, fs, Arc::clone(&shell), r"C:\tools");
    let view = ws.update(cx, |ws, _| ws.active_view().clone());
    wait_until(cx, &view, "load", loaded(r"C:\tools"));

    cx.simulate_keystrokes("ctrl-alt-r");
    cx.run_until_parked();
    let panel = open_tools(cx, &ws);
    cx.simulate_input("cmd /c echo hello");
    cx.run_until_parked();
    assert_eq!(
        panel.read_with(cx, |panel, _| panel.row_texts()),
        ["cmd /c echo hello".to_string()]
    );
    cx.simulate_keystrokes("enter");
    wait_shell_in(cx, "run cmd", || !shell.ran.lock().is_empty());
    assert_eq!(shell.ran.lock()[0].0, "cmd /c echo hello");
}
