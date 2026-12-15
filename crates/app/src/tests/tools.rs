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

/// Without rust-search beside Arke, the file query says so before a key is typed, not only after
/// a query comes back empty.
#[gpui::test]
fn the_file_query_says_when_rust_search_is_missing(cx: &mut TestAppContext) {
    let fs = FakeFs::new();
    fs.insert_many(r"C:\tools", 1);
    let (ws, cx) = setup_workspace(cx, fs, r"C:\tools");
    let view = ws.update(cx, |ws, _| ws.active_view().clone());
    wait_until(cx, &view, "load", loaded(r"C:\tools"));

    cx.simulate_keystrokes("ctrl-alt-f");
    cx.run_until_parked();
    let panel = open_tools(cx, &ws);
    assert!(panel.read_with(cx, |panel, _| panel.says_no_program()));
    assert!(panel.read_with(cx, |panel, _| panel.row_texts()).is_empty());
}

/// The sidebar's Tools section: its heading and the rows the user asked for (the process viewer
/// only while it is beside Arke, as in the tools panel), the Run row opening the tools panel in
/// Run mode (the rows' keys come from the command shortcuts).
#[gpui::test]
fn the_sidebar_tools_section_opens_run_query_and_processes(cx: &mut TestAppContext) {
    let fs = FakeFs::new();
    fs.insert_many(r"C:\tools", 1);
    let (ws, cx) = setup_workspace(cx, fs, r"C:\tools");
    let view = ws.update(cx, |ws, _| ws.active_view().clone());
    wait_until(cx, &view, "load", loaded(r"C:\tools"));

    assert!(
        cx.debug_bounds("tools-header").is_some(),
        "the Tools heading"
    );
    assert_eq!(
        cx.debug_bounds("tools-row-view-processes").is_some(),
        crate::platform::has_process_viewer(),
        "the process viewer's row follows its program"
    );
    for row in ["tools-row-run", "tools-row-query"] {
        let bounds = cx
            .debug_bounds(row)
            .unwrap_or_else(|| panic!("{row} should be drawn"));
        assert!(bounds.size.width > gpui::px(0.), "{row}");
    }

    // The heading collapses the rows to itself, and expands them again.
    let header = cx.debug_bounds("tools-header").unwrap().center();
    cx.simulate_click(header, gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(
        cx.debug_bounds("tools-row-run").is_none(),
        "the rows are collapsed"
    );
    cx.simulate_click(header, gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("tools-row-run").is_some(), "back");

    let run = cx.debug_bounds("tools-row-run").unwrap().center();
    cx.simulate_click(run, gpui::Modifiers::none());
    cx.run_until_parked();
    let panel = open_tools(cx, &ws);
    assert_eq!(panel.read_with(cx, |panel, _| panel.mode()), Mode::Run);
}

/// The Tools rows are the heading's children for the arrow keys: Right on the heading steps into
/// the first row, Left comes back out to the heading.
#[gpui::test]
fn the_tools_heading_steps_into_its_rows(cx: &mut TestAppContext) {
    let fs = FakeFs::new();
    fs.insert_many(r"C:\tools", 1);
    let (ws, cx) = setup_workspace(cx, fs, r"C:\tools");
    let view = ws.update(cx, |ws, _| ws.active_view().clone());
    wait_until(cx, &view, "load", loaded(r"C:\tools"));

    let cursor = |ws: &Entity<Workspace>, cx: &mut VisualTestContext| {
        ws.update(cx, |ws, cx| ws.sidebar().read(cx).cursor())
    };
    cx.simulate_keystrokes("f6");
    cx.run_until_parked();
    cx.simulate_keystrokes("home");
    cx.run_until_parked();
    let mut at = cursor(&ws, cx);
    for _ in 0..40 {
        if at.as_deref() == Some("section-tools-header") {
            break;
        }
        cx.simulate_keystrokes("down");
        cx.run_until_parked();
        at = cursor(&ws, cx);
    }
    assert_eq!(at.as_deref(), Some("section-tools-header"), "the heading");

    cx.simulate_keystrokes("right");
    cx.run_until_parked();
    let first = if crate::platform::has_process_viewer() {
        "tool-view-processes"
    } else {
        "tool-run"
    };
    assert_eq!(cursor(&ws, cx).as_deref(), Some(first), "into the rows");

    cx.simulate_keystrokes("left");
    cx.run_until_parked();
    assert_eq!(
        cursor(&ws, cx).as_deref(),
        Some("section-tools-header"),
        "back to the heading"
    );
}

/// The shortcut flow also works with Settings already open on another category: the page
/// switches to Keyboard shortcuts, narrowed to the row's command and recording.
#[gpui::test]
fn a_tools_row_menu_switches_an_open_settings_page(cx: &mut TestAppContext) {
    let fs = FakeFs::new();
    fs.insert_many(r"C:\tools", 1);
    let (ws, cx) = setup_workspace(cx, fs, r"C:\tools");
    let view = ws.update(cx, |ws, _| ws.active_view().clone());
    wait_until(cx, &view, "load", loaded(r"C:\tools"));

    cx.dispatch_action(crate::workspace::OpenSettings);
    cx.run_until_parked();
    super::settings_category(cx, &t!("settings.page_general"));
    cx.run_until_parked();

    super::side_menus::right_click(cx, "tools-row-run");
    let row = ws
        .update(cx, |ws, _| ws.menu_row_for_test(0))
        .expect("the row");
    ws.update_in(cx, |ws, window, cx| {
        ws.run_menu_row_for_test(row, window, cx);
    });
    cx.run_until_parked();
    assert_eq!(
        super::tests_commands::recording(cx),
        Some(("tools_run", false))
    );
}

/// A Tools row's menu sets that tool's own key: it opens Settings › Keyboard shortcuts narrowed
/// to the row's command and records the next key there.
#[gpui::test]
fn a_tools_row_menu_records_its_shortcut(cx: &mut TestAppContext) {
    let fs = FakeFs::new();
    fs.insert_many(r"C:\tools", 1);
    let (ws, cx) = setup_workspace(cx, fs, r"C:\tools");
    let view = ws.update(cx, |ws, _| ws.active_view().clone());
    wait_until(cx, &view, "load", loaded(r"C:\tools"));

    super::side_menus::right_click(cx, "tools-row-run");
    assert_eq!(
        ws.update(cx, |ws, _| ws.menu_labels()),
        Some(vec![t!("sidebar.set_shortcut").into_owned()])
    );
    let row = ws
        .update(cx, |ws, _| ws.menu_row_for_test(0))
        .expect("the row");
    ws.update_in(cx, |ws, window, cx| {
        ws.run_menu_row_for_test(row, window, cx);
    });
    cx.run_until_parked();

    // Settings › Keyboard shortcuts, on Run's row, waiting for a key.
    assert_eq!(
        super::tests_commands::recording(cx),
        Some(("tools_run", false))
    );
}
