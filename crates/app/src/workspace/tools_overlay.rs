//! The tools panel (Run and the file query, `tools/panel.rs`) over the window: what a choice
//! does, and how the panel comes and goes.
//!
//! Run: the command line runs in the folder on screen, as one typed into the path bar does
//! (`Explorer::run_command_line`). File query: Enter opens the hit (a folder here, a file with its
//! program, PhotoView when the setting asks for it), Ctrl+Enter shows it in its folder. The
//! process viewer beside Arke opens from the panel's own button, as a separate program.

use std::path::Path;
use std::sync::Arc;

use gpui::{
    AnyElement, Context, Entity, Focusable as _, MouseButton, MouseDownEvent, Window, div,
    prelude::*,
};

use super::{OpenFileQuery, OpenRunBox, StopSearchIndex, ViewProcesses, Workspace};
use crate::theme;
use crate::tools::panel::{Mode, ToolsEvent, ToolsPanel};

impl Workspace {
    /// Ctrl+Alt+R and the tools panel's first mode: the run box.
    pub(super) fn open_run_box(
        &mut self,
        _: &OpenRunBox,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_tools(Mode::Run, window, cx);
    }

    /// Ctrl+Alt+F: the file query.
    pub(super) fn open_file_query(
        &mut self,
        _: &OpenFileQuery,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_tools(Mode::Find, window, cx);
    }

    fn open_tools(&mut self, mode: Mode, window: &mut Window, cx: &mut Context<Self>) {
        // One box over the window at a time.
        if self.palette.open.is_some() {
            self.dismiss_palette(window, cx);
        }
        if let Some((panel, _)) = &self.tools.open {
            panel.update(cx, |panel, cx| panel.set_mode(mode, cx));
            let focus = panel.read(cx).focus_handle(cx);
            window.focus(&focus, cx);
            cx.notify();
            return;
        }
        let panel = cx.new(|cx| ToolsPanel::new(mode, window, cx));
        let subscription = cx.subscribe_in(&panel, window, Self::on_tools_event);
        self.tools.open = Some((panel, subscription));
        cx.notify();
    }

    /// Esc, a click outside: the panel fades out and the folder gets the keyboard back.
    pub(super) fn dismiss_tools(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((panel, _)) = self.tools.open.take() {
            crate::motion::Leaving::start(self, panel, |this| &mut this.tools.closing, cx);
        }
        self.focus_active(window, cx);
        cx.notify();
    }

    /// A choice was made: the panel goes at once, then what it asked for runs where the keyboard
    /// returns to (the folder on screen).
    fn close_tools(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.tools.open = None;
        self.focus_active(window, cx);
        cx.notify();
    }

    /// The View processes command: the viewer beside Arke, from anywhere.
    #[expect(
        clippy::unused_self,
        reason = "an action handler GPUI calls as a method, though it only starts a program"
    )]
    pub(super) fn view_processes(
        &mut self,
        _: &ViewProcesses,
        _: &mut Window,
        _: &mut Context<Self>,
    ) {
        open_processes();
    }

    /// Ends the rust-search servers, from the command palette: one administrator prompt. They
    /// otherwise run until the PC restarts.
    #[expect(
        clippy::unused_self,
        reason = "an action handler GPUI calls as a method, though it only starts a program"
    )]
    pub(super) fn stop_search_index(
        &mut self,
        _: &StopSearchIndex,
        _: &mut Window,
        _: &mut Context<Self>,
    ) {
        crate::platform::spawn_thread("rust-search-stop", || {
            if let Err(err) = crate::tools::search::stop_servers() {
                log::warn!("stopping the rust-search servers: {err}");
            }
        });
    }

    fn on_tools_event(
        &mut self,
        _: &Entity<ToolsPanel>,
        event: &ToolsEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if matches!(event, ToolsEvent::Dismissed) {
            self.dismiss_tools(window, cx);
            return;
        }
        self.close_tools(window, cx);
        match event {
            ToolsEvent::Run(line) => {
                let view = self.active_view().clone();
                let line = line.clone();
                view.update(cx, |explorer, cx| explorer.run_command_line(line, cx));
            }
            ToolsEvent::Open { path, dir } => {
                // A page over the tab (Home, Settings...) gives way to the folder the hit is in,
                // as it does when the sidebar opens one.
                if *dir {
                    self.drop_shown_page();
                }
                let view = self.active_view().clone();
                let (path, dir) = (path.clone(), *dir);
                view.update(cx, |explorer, cx| explorer.open_tool_hit(path, dir, cx));
            }
            ToolsEvent::Reveal(path) => {
                self.drop_shown_page();
                self.reveal_tool_hit(path, cx);
            }
            ToolsEvent::ViewProcesses => open_processes(),
            ToolsEvent::Dismissed => {}
        }
    }

    /// The tools panel's veil, or the ghost of a dismissed one fading out: `None` when closed.
    pub(super) fn render_tools_overlay(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if let Some((panel, _)) = &self.tools.open {
            let veil = div()
                .id("tools-veil")
                .absolute()
                .inset_0()
                .flex()
                .flex_col()
                .items_center()
                .pt(crate::theme::scaled_px(96.))
                .occlude()
                .bg(theme::scrim())
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _: &MouseDownEvent, window, cx| {
                        this.dismiss_tools(window, cx);
                    }),
                )
                .child(crate::motion::appear(
                    div().child(panel.clone()),
                    "tools-appear",
                    0.,
                    -crate::motion::SLIDE,
                ));
            return Some(
                crate::motion::appear(veil, "tools-veil-appear", 0., 0.).into_any_element(),
            );
        }
        self.tools.closing.as_ref().map(|ghost| {
            gpui::AnimationExt::with_animation(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .flex_col()
                    .items_center()
                    .pt(crate::theme::scaled_px(96.))
                    .bg(theme::scrim())
                    .child(crate::motion::inert(div().child(ghost.value.clone()))),
                ghost.id("tools-leave"),
                crate::motion::exit(),
                |el, t| crate::motion::slide_out(el, t, 0., 0.),
            )
            .into_any_element()
        })
    }

    /// Shows a hit in its folder, selected: the file query's Ctrl+Enter.
    fn reveal_tool_hit(&mut self, path: &Path, cx: &mut Context<Self>) {
        let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
            return;
        };
        let name: Arc<str> = name.to_string_lossy().into_owned().into();
        let view = self.active_view().clone();
        let parent = parent.to_path_buf();
        view.update(cx, |explorer, cx| {
            explorer.navigate_selecting(parent, arke_core::NavKind::New, Some(name), cx);
        });
    }
}

/// Starts the process viewer beside Arke off the UI thread: a separate program, so nothing waits
/// for it, and no console flashes.
fn open_processes() {
    crate::platform::spawn_thread("task-manager", || {
        if let Err(err) = crate::platform::open_process_viewer() {
            log::warn!("opening the process viewer: {err}");
        }
    });
}
