//! The Tools section of the sidebar: Run, the global query and the process viewer, each a row
//! that opens the tool and shows the key it is bound to. Its right-click menu sets that key in
//! Settings › Keyboard shortcuts, recording it at once (the commands are `commands.rs`'s, so the
//! keys also work outside the sidebar and are listed there).

use std::rc::Rc;

use gpui::{
    AnyElement, App, ClickEvent, Context, MouseButton, MouseDownEvent, SharedString, Window, div,
    prelude::*,
};
use rust_i18n::t;

use super::{Sidebar, SidebarAction, SidebarRow, row};
use crate::a11y::A11yExt as _;
use crate::assets::Icon;
#[cfg(windows)]
use crate::commands;
#[cfg(windows)]
use crate::settings::SettingsStore;
use crate::theme;
use crate::workspace::TooltipBelowExt as _;
use crate::workspace::sidebar_keys::NavRow;

/// Opens a tool for a row's click and for the keyboard's Enter.
type ToolOpen =
    fn(&mut crate::workspace::Workspace, &mut Window, &mut Context<crate::workspace::Workspace>);

/// One row of the Tools section.
pub(crate) struct ToolSpec {
    /// Its element id and what tests find it by (`tools-row-<id>`).
    pub(crate) id: &'static str,
    /// The command whose shortcut it shows and whose keys the row's menu records.
    pub(crate) command: &'static str,
    pub(crate) label: String,
    pub(crate) icon: Icon,
    pub(crate) open: ToolOpen,
    /// The key the command has now, as shown ("Ctrl+Alt+R"), when it has one.
    pub(crate) shortcut: Option<String>,
}

/// The tools there are, in the section's order: the process viewer (only when it is beside
/// Arke, as the panel's button requires), Run and the global query. Run works without
/// rust-search (the typed line is the only row); the query's row stays to open the panel's
/// explanation.
pub(crate) fn tool_specs(cx: &App) -> Vec<ToolSpec> {
    // The WinRust programs and the tools panel are Windows-only: other builds have no section.
    #[cfg(not(windows))]
    {
        let _ = cx;
        Vec::new()
    }
    #[cfg(windows)]
    {
        let shortcuts = SettingsStore::try_global(cx)
            .map_or_default(|store| store.read(cx).settings.shortcuts.clone());
        let shortcut = |id: &str| {
            commands::find(id).and_then(|command| commands::shown_key(command, &shortcuts, cx))
        };
        let mut tools = Vec::new();
        if crate::platform::has_process_viewer() {
            tools.push(ToolSpec {
                id: "view-processes",
                command: "view_processes",
                label: t!("tools.processes").into_owned(),
                icon: Icon::Activity,
                open: open_processes,
                shortcut: shortcut("view_processes"),
            });
        }
        tools.push(ToolSpec {
            id: "run",
            command: "tools_run",
            label: t!("tools.mode_run").into_owned(),
            icon: Icon::Terminal,
            open: open_run,
            shortcut: shortcut("tools_run"),
        });
        tools.push(ToolSpec {
            id: "query",
            command: "tools_find",
            label: t!("tools.mode_find").into_owned(),
            icon: Icon::Search,
            open: open_query,
            shortcut: shortcut("tools_find"),
        });
        tools
    }
}

#[cfg(windows)]
fn open_processes(
    workspace: &mut crate::workspace::Workspace,
    window: &mut Window,
    cx: &mut Context<crate::workspace::Workspace>,
) {
    workspace.view_processes(&crate::workspace::ViewProcesses, window, cx);
}

#[cfg(windows)]
fn open_run(
    workspace: &mut crate::workspace::Workspace,
    window: &mut Window,
    cx: &mut Context<crate::workspace::Workspace>,
) {
    workspace.open_run_box(&crate::workspace::OpenRunBox, window, cx);
}

#[cfg(windows)]
fn open_query(
    workspace: &mut crate::workspace::Workspace,
    window: &mut Window,
    cx: &mut Context<crate::workspace::Workspace>,
) {
    workspace.open_file_query(&crate::workspace::OpenFileQuery, window, cx);
}

impl Sidebar {
    /// The rows of the Tools section, in its order.
    pub(super) fn render_tools(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        tool_specs(cx)
            .into_iter()
            .map(|spec| self.tool_row(spec))
            .collect()
    }

    fn tool_row(&self, spec: ToolSpec) -> AnyElement {
        let menu: Rc<Vec<SidebarRow>> = Rc::new(vec![row(
            t!("sidebar.set_shortcut"),
            SidebarAction::OpenShortcut(spec.command),
        )]);
        let open: Rc<ToolOpen> = Rc::new(spec.open);
        let (click_open, nav_open, nav_menu) =
            (Rc::clone(&open), Rc::clone(&open), Rc::clone(&menu));
        // The tooltip tells the full name and key, for a name the keycap would squeeze and for a
        // key left out below.
        let tip = spec.shortcut.as_ref().map_or_else(
            || spec.label.clone(),
            |key| format!("{} ({key})", spec.label),
        );
        // A keycap doesn't shrink: at the narrowest sidebar, or with a long chord, it would leave
        // the name a character or two, so the key moves to the tooltip alone.
        let keycap = spec.shortcut.clone().filter(|key| {
            theme::sidebar_full_width() >= theme::scaled_px(220.) && key.chars().count() <= 12
        });
        let id = spec.id;
        let row = div()
            .id(id)
            .debug_selector(move || format!("tools-row-{id}"))
            .a11y(gpui::Role::TreeItem, spec.label.clone())
            .when_some(
                spec.shortcut.clone(),
                gpui::StatefulInteractiveElement::aria_keyshortcuts,
            )
            .h(theme::h_row_side())
            .flex()
            .flex_none()
            .items_center()
            .gap(theme::s_4())
            .pl(theme::s_4())
            .pr(theme::s_8())
            .rounded(theme::r_8())
            .cursor_pointer()
            .hover(|s| s.bg(theme::wash()))
            // Same indent as a tree chevron, so the icons line up with the places above.
            .child(div().size(theme::s_20()).flex_none())
            .child(
                gpui::svg()
                    .path(spec.icon.path())
                    .size(theme::icon())
                    .flex_none()
                    .text_color(theme::text_muted()),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .pl(theme::s_4())
                    .child(spec.label.clone()),
            )
            .children(keycap.map(crate::components::Keycap::new))
            .tooltip_below(tip)
            .on_click(self.on_window(move |this, _: &ClickEvent, window, cx| {
                click_open(this, window, cx);
            }))
            .on_mouse_down(
                MouseButton::Right,
                self.on_window(move |this, e: &MouseDownEvent, _, cx| {
                    this.open_sidebar_menu(e.position, (*nav_menu).clone(), cx);
                }),
            );
        self.nav_row(
            row,
            SharedString::from(format!("tool-{id}")),
            false,
            move || NavRow {
                // Under the Tools heading: Right on the heading steps in here, Left steps out.
                depth: 1,
                expanded: None,
                open: Rc::new(move |this, window, cx| nav_open(this, window, cx)),
                expand: None,
                menu: Some(Rc::new(move |_, _| (*menu).clone())),
                pin: None,
                section: None,
            },
            self.workspace.clone(),
        )
        .into_any_element()
    }
}
