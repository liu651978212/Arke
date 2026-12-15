//! The tools panel: the run box and the file query, answered by rust-search when its server runs
//! (`tools/search.rs`), drawn over the window like the Ctrl+T palette.
//!
//! Run: the text is a command line, as in Win+R. Its first row runs the line as typed (the shell
//! resolves the program on PATH, as the path bar does); the rows under it are the programs
//! rust-search found for the first word, so `note` lists `notepad.exe` and Enter starts it.
//!
//! File query: every word has to be part of a file's name (rust-search's own rule). Enter opens the
//! hit, Ctrl+Enter shows it in its folder, and Esc closes. Without a server the panel offers to
//! start one: a single administrator prompt, since rust-search reads the volumes' MFT. Nothing is
//! installed with Windows, and the servers end when they are stopped or the PC restarts.

use std::path::PathBuf;
use std::time::Duration;

use gpui::{
    AnyElement, App, ClickEvent, Context, Entity, EventEmitter, Focusable, KeyBinding, MouseButton,
    Subscription, Task, Window, actions, div, prelude::*, svg,
};
use rust_i18n::t;

use super::search;
use crate::a11y::A11yExt as _;
use crate::assets::Icon;
use crate::text_input::{InputEvent, TextInput};
use crate::theme::{self, UiFont as _};
use crate::workspace::TooltipBelowExt as _;

actions!(tools, [ToolsUp, ToolsDown, ToolsReveal]);

const CONTEXT: &str = "Tools";
/// How many rows besides the run box's own line.
const MAX_ROWS: usize = 9;
/// A pause in typing before the query goes to rust-search: a burst of keys is one query, and the
/// body says "Searching…" instead of flashing "Nothing found" between them.
const DEBOUNCE: Duration = Duration::from_millis(120);

pub(crate) fn bind_keys(cx: &mut App) {
    let ctx = Some(CONTEXT);
    cx.bind_keys([
        KeyBinding::new("up", ToolsUp, ctx),
        KeyBinding::new("down", ToolsDown, ctx),
        KeyBinding::new("ctrl-enter", ToolsReveal, ctx),
    ]);
}

/// What the panel is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mode {
    /// A command line to run, and the programs it may mean.
    Run,
    /// Files whose names hold every word typed.
    Find,
}

impl Mode {
    const fn id(self) -> &'static str {
        match self {
            Self::Run => "tools-mode-run",
            Self::Find => "tools-mode-find",
        }
    }

    const fn icon(self) -> Icon {
        match self {
            Self::Run => Icon::Terminal,
            Self::Find => Icon::Search,
        }
    }

    fn label(self) -> String {
        match self {
            Self::Run => t!("tools.mode_run").into_owned(),
            Self::Find => t!("tools.mode_find").into_owned(),
        }
    }

    /// What the empty box says.
    fn placeholder(self) -> String {
        match self {
            Self::Run => t!("tools.placeholder_run").into_owned(),
            Self::Find => t!("tools.placeholder_find").into_owned(),
        }
    }

    /// What the list says before anything is typed.
    fn empty(self) -> String {
        match self {
            Self::Run => t!("tools.empty_run").into_owned(),
            Self::Find => t!("tools.empty_find").into_owned(),
        }
    }
}

/// What a choice of the panel asks of the window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ToolsEvent {
    /// Run this command line.
    Run(String),
    /// Open this path: a folder in a tab, a file with its program.
    Open {
        path: PathBuf,
        dir: bool,
    },
    /// Show this path in its folder.
    Reveal(PathBuf),
    /// Open the process viewer beside Arke (`rtaskmgr-win32.exe`).
    ViewProcesses,
    Dismissed,
}

impl EventEmitter<ToolsEvent> for ToolsPanel {}

/// What a row is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// The line as typed, run as it is.
    Typed,
    /// A program rust-search found for the first word.
    Program,
    /// A file (or folder) a file query found.
    File,
    /// "Start the index": asks for an administrator prompt.
    StartServers,
}

#[derive(Clone, Debug)]
struct Row {
    /// The whole path, or the command line.
    text: String,
    kind: Kind,
    /// A hit that is a folder (the run box's rows never are).
    dir: bool,
}

/// What the panel says under the list, right of the key hints.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
enum Status {
    #[default]
    Idle,
    /// No server answers on any drive, and none was asked for yet.
    NoServer,
    /// The administrator prompt is open, or was a moment ago.
    Starting,
    /// The prompt was declined, or the servers didn't start.
    Failed,
    /// The file query needs rust-search, which isn't beside Arke.
    NoProgram,
}

pub(crate) struct ToolsPanel {
    mode: Mode,
    input: Entity<TextInput>,
    rows: Vec<Row>,
    /// The mode the kept rows belong to: a mode switch replaces them.
    rows_mode: Mode,
    pub(crate) highlighted: usize,
    /// How many more hits the servers have than they sent.
    more: usize,
    status: Status,
    /// The query the rows belong to: an answer to an older one is dropped.
    serial: u64,
    querying: bool,
    /// The query waiting out the debounce; a new keystroke drops it.
    pending: Option<Task<()>>,
    /// Whether the process viewer is beside Arke: its button is hidden when it isn't.
    processes: bool,
    _subscriptions: Vec<Subscription>,
}

impl ToolsPanel {
    pub(crate) fn new(mode: Mode, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| TextInput::new(mode.placeholder(), cx));
        let subscription =
            cx.subscribe_in(&input, window, |this, _, event, window, cx| match event {
                InputEvent::Changed => this.refresh(cx),
                InputEvent::Confirm => this.choose(false, window, cx),
                InputEvent::Cancel => cx.emit(ToolsEvent::Dismissed),
            });
        let focus = input.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        let mut this = Self {
            mode,
            input,
            rows: Vec::new(),
            rows_mode: mode,
            highlighted: 0,
            more: 0,
            status: Status::Idle,
            serial: 0,
            querying: false,
            pending: None,
            processes: crate::platform::has_process_viewer(),
            _subscriptions: vec![subscription],
        };
        this.refresh(cx);
        this
    }

    /// The mode it opened in.
    #[cfg(test)]
    pub(crate) const fn mode(&self) -> Mode {
        self.mode
    }

    /// The rows' texts, as a test reads them.
    #[cfg(test)]
    pub(crate) fn row_texts(&self) -> Vec<String> {
        self.rows.iter().map(|row| row.text.clone()).collect()
    }

    /// Whether the body says rust-search is missing, as a test reads it.
    #[cfg(test)]
    pub(crate) fn says_no_program(&self) -> bool {
        self.status == Status::NoProgram
    }

    pub(crate) fn set_mode(&mut self, mode: Mode, cx: &mut Context<Self>) {
        if self.mode == mode {
            return;
        }
        self.mode = mode;
        self.input.update(cx, |input, cx| {
            input.set_placeholder(mode.placeholder(), cx);
        });
        self.refresh(cx);
    }

    /// The rows for the text in the box, and the query for them.
    #[expect(
        clippy::too_many_lines,
        reason = "one pass over the text: the kept rows, the typed line, and the query"
    )]
    fn refresh(&mut self, cx: &mut Context<Self>) {
        let text = self.input.read(cx).committed_text().trim().to_owned();
        self.serial += 1;
        let serial = self.serial;
        self.highlighted = 0;
        self.more = 0;
        self.querying = false;
        // A query still waiting is for text that changed: drop it.
        let _ = self.pending.take();
        // The rows from the last answer stay while the new one is prepared: a keystroke must not
        // collapse the list (its height would jump on every key). The typed line follows the
        // text; stale program and file rows are dimmed and Enter passes them by.
        let same_mode = self.rows_mode == self.mode;
        self.rows_mode = self.mode;
        if text.is_empty() || !same_mode {
            self.rows.clear();
        }
        if text.is_empty() {
            // The file query says why it cannot search before anything is typed, not only after.
            self.status = if self.mode == Mode::Find && !search::available() {
                Status::NoProgram
            } else {
                Status::Idle
            };
            cx.notify();
            return;
        }
        // The line as typed comes first in the run box: it works without rust-search at all.
        if self.mode == Mode::Run {
            if let Some(row) = self.rows.first_mut()
                && row.kind == Kind::Typed
            {
                row.text.clone_from(&text);
            } else {
                self.rows.insert(
                    0,
                    Row {
                        text: text.clone(),
                        kind: Kind::Typed,
                        dir: false,
                    },
                );
            }
        }
        if !search::available() {
            // The run box still runs its typed line; a file query has nothing to ask.
            self.rows.retain(|row| row.kind == Kind::Typed);
            self.status = if self.mode == Mode::Find {
                Status::NoProgram
            } else {
                Status::Idle
            };
            cx.notify();
            return;
        }
        self.status = Status::Idle;
        // rust-search matches words against a file's name; the run box asks for what its first
        // word may be.
        let typed_text = text.clone();
        let query = match self.mode {
            Mode::Run => first_word(&text).to_owned(),
            Mode::Find => text,
        };
        // A lone quote (or text whose first word is empty) asks nothing: don't offer to start an
        // index for it.
        if query.is_empty() {
            self.rows.retain(|row| row.kind == Kind::Typed);
            cx.notify();
            return;
        }
        self.querying = true;
        let mode = self.mode;
        // A new keystroke drops this task (`pending` takes its place), so a burst of typing is
        // one query; the body says "Searching…" meanwhile.
        let task = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(DEBOUNCE).await;
            let current = this
                .update(cx, |this, _| this.serial == serial)
                .unwrap_or(false);
            if !current {
                return;
            }
            let (tx, rx) = flume::bounded(1);
            crate::platform::spawn_thread("tools-search", move || {
                let _ = tx.send(search::query(&query));
            });
            let Ok(hits) = rx.recv_async().await else {
                let _ = this.update(cx, |this, cx| {
                    if this.serial == serial {
                        this.querying = false;
                        cx.notify();
                    }
                });
                return;
            };
            let _ = this.update(cx, |this, cx| {
                if this.serial != serial {
                    return;
                }
                this.querying = false;
                this.status = if hits.served {
                    Status::Idle
                } else {
                    Status::NoServer
                };
                let missing = !hits.unserved.is_empty();
                this.more = hits.more;
                // The new answer replaces the stale rows; the run box's line is the current
                // text, not the one those rows were found for.
                this.rows.clear();
                if mode == Mode::Run {
                    this.rows.push(Row {
                        text: typed_text,
                        kind: Kind::Typed,
                        dir: false,
                    });
                }
                for hit in hits.paths {
                    if mode == Mode::Run && !search::is_program(&hit.path) {
                        continue;
                    }
                    let text = hit.path.display().to_string();
                    if this.rows.iter().any(|row| row.text == text) {
                        continue;
                    }
                    this.rows.push(Row {
                        text,
                        kind: if mode == Mode::Run {
                            Kind::Program
                        } else {
                            Kind::File
                        },
                        dir: hit.dir,
                    });
                }
                this.rows.truncate(MAX_ROWS + 1);
                // Some fixed drives have no server yet: offer to complete the index. The typed
                // line stays above it in the run box and runs as it is.
                if missing {
                    this.rows.push(Row {
                        text: String::new(),
                        kind: Kind::StartServers,
                        dir: false,
                    });
                }
                cx.notify();
            });
        });
        self.pending = Some(task);
        cx.notify();
    }

    /// Starts the servers for the drives that have none: one administrator prompt, in the
    /// background, then the query runs again.
    fn start_servers(&mut self, cx: &mut Context<Self>) {
        // Enter on the row while the prompt is already open must not open another.
        if self.status == Status::Starting {
            return;
        }
        self.status = Status::Starting;
        cx.notify();
        let (tx, rx) = flume::bounded(1);
        crate::platform::spawn_thread("rust-search-start", move || {
            // The pipes are checked here too: the UI thread does no pipe I/O.
            let started = search::start_servers();
            let serving = search::serving();
            let _ = tx.send((started, serving));
        });
        cx.spawn(async move |this, cx| {
            let Ok((started, serving)) = rx.recv_async().await else {
                let _ = this.update(cx, |this, cx| {
                    this.status = Status::Failed;
                    cx.notify();
                });
                return;
            };
            let _ = this.update(cx, |this, cx| {
                match started {
                    Ok(()) if serving.is_empty() => {
                        // The row stays, so Enter asks again; the message says it didn't start.
                        this.status = Status::Failed;
                        cx.notify();
                    }
                    Ok(()) => this.refresh(cx),
                    Err(err) => {
                        log::warn!("starting the rust-search servers: {err}");
                        this.status = Status::Failed;
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    fn choose(&mut self, reveal: bool, _: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = self.rows.get(self.highlighted).cloned() else {
            return;
        };
        // A program or file row still belongs to the previous query while the new answer is
        // prepared; only the typed line, which is the current text, may run then.
        if self.querying && row.kind != Kind::Typed {
            return;
        }
        match row.kind {
            Kind::StartServers => self.start_servers(cx),
            Kind::Typed => cx.emit(ToolsEvent::Run(row.text)),
            Kind::Program | Kind::File => {
                let path = PathBuf::from(row.text);
                if reveal {
                    cx.emit(ToolsEvent::Reveal(path));
                } else {
                    cx.emit(ToolsEvent::Open { path, dir: row.dir });
                }
            }
        }
    }

    fn up(&mut self, _: &ToolsUp, _: &mut Window, cx: &mut Context<Self>) {
        self.highlighted = self.highlighted.saturating_sub(1);
        cx.notify();
    }

    fn down(&mut self, _: &ToolsDown, _: &mut Window, cx: &mut Context<Self>) {
        self.highlighted = (self.highlighted + 1).min(self.rows.len().saturating_sub(1));
        cx.notify();
    }

    fn reveal(&mut self, _: &ToolsReveal, window: &mut Window, cx: &mut Context<Self>) {
        self.choose(true, window, cx);
    }

    /// The words a row shows: its name, and the folder it is in.
    fn row_text(row: &Row) -> (String, Option<String>) {
        match row.kind {
            Kind::StartServers => (
                t!("tools.start_servers").into_owned(),
                Some(t!("tools.start_servers_desc").into_owned()),
            ),
            Kind::Typed => (row.text.clone(), None),
            Kind::Program | Kind::File => {
                let (name_at, parent_end) = split_label(&row.text);
                let parent = (parent_end > 0).then(|| {
                    let mut parent = row.text[..parent_end].to_owned();
                    // A drive root reads "C:": put its separator back.
                    if parent.ends_with(':') {
                        parent.push(std::path::MAIN_SEPARATOR);
                    }
                    parent
                });
                (row.text[name_at..].to_owned(), parent)
            }
        }
    }

    /// What the footer says of the query.
    fn status_text(&self) -> String {
        match self.status {
            Status::Starting => t!("tools.starting").into_owned(),
            Status::Failed => t!("tools.start_failed").into_owned(),
            Status::NoServer => t!("tools.no_server").into_owned(),
            Status::Idle if self.querying => t!("tools.searching").into_owned(),
            Status::Idle if self.more > 0 => tn!("tools.more", self.more).into_owned(),
            // The body says why there is no query under the box; the footer would repeat it.
            Status::NoProgram | Status::Idle => String::new(),
        }
    }

    fn render_row(&self, ix: usize, row: &Row, cx: &mut Context<Self>) -> impl IntoElement {
        let on = ix == self.highlighted;
        let (icon, tag) = match row.kind {
            // The line as typed: a command, not a program it found.
            Kind::Typed => (Icon::Terminal, t!("tools.tag_command")),
            Kind::Program => (Icon::Bolt, t!("tools.tag_program")),
            Kind::File if row.dir => (Icon::Folder, t!("tools.tag_folder")),
            Kind::File => (Icon::FileExt, t!("tools.tag_file")),
            Kind::StartServers => (Icon::Power, t!("tools.tag_action")),
        };
        let (name, parent) = Self::row_text(row);
        let mut details: Vec<&str> = vec![tag.as_ref()];
        if let Some(parent) = &parent {
            details.push(parent);
        }
        let spoken = crate::a11y::item_label(&name, &details);
        div()
            .id(("tools-row", ix))
            .a11y_lazy(gpui::Role::ListBoxOption, move || spoken)
            .aria_selected(on)
            .aria_position_in_set(ix)
            .relative()
            .h(theme::s_32() + theme::s_4())
            .mx(theme::s_4())
            .px(theme::s_12())
            .flex()
            .items_center()
            .gap(theme::s_12())
            .rounded(theme::r_8())
            .cursor_pointer()
            // The last answer's program and file rows are stale while the new query waits.
            .opacity(if self.querying && row.kind != Kind::Typed {
                0.55
            } else {
                1.0
            })
            .when(on, |d| d.bg(theme::list_selection(true)))
            .when(!on, |d| d.hover(|s| s.bg(theme::wash())))
            // The full path, where the row shows only its tail before the name.
            .when(matches!(row.kind, Kind::Program | Kind::File), |d| {
                d.tooltip_below(row.text.clone())
            })
            .child(crate::assets::tinted(
                icon,
                theme::icon(),
                theme::text_muted(),
            ))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_baseline()
                    .gap(theme::s_8())
                    .child(
                        div()
                            .flex_shrink(1.)
                            .min_w_0()
                            .truncate()
                            .font_weight(theme::FW_STRONG)
                            .child(name),
                    )
                    .children(parent.map(|parent| {
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis_start()
                            .text_size(theme::fs_12())
                            .text_color(theme::text_muted())
                            .child(parent)
                    })),
            )
            .child(
                div()
                    .flex_none()
                    // Room for the longest tag (命令行 / 文件夹): the paths end in one column.
                    .min_w(crate::theme::scaled_px(44.))
                    .text_size(theme::fs_12())
                    .text_color(theme::text_muted())
                    .text_right()
                    .child(tag.to_string()),
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.highlighted = ix;
                this.choose(false, window, cx);
            }))
    }
}

impl Focusable for ToolsPanel {
    fn focus_handle(&self, cx: &App) -> gpui::FocusHandle {
        self.input.read(cx).focus_handle(cx)
    }
}

impl Render for ToolsPanel {
    #[expect(
        clippy::too_many_lines,
        reason = "one element tree: the header, the rows and their empty state, the footer"
    )]
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rows: Vec<AnyElement> = self
            .rows
            .iter()
            .enumerate()
            .map(|(ix, row)| self.render_row(ix, row, cx).into_any_element())
            .collect();
        let count = self.rows.len();
        let empty = self.input.read(cx).committed_text().trim().is_empty();
        let modes = crate::components::Segmented::new()
            .into_div()
            .flex_none()
            .child(self.mode_tab(Mode::Run, cx))
            .child(self.mode_tab(Mode::Find, cx));
        let hint = |key: &'static str, text: String| {
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap(theme::s_6())
                .child(crate::components::Keycap::new(key))
                .child(text)
        };
        // What Enter does for the highlighted row; nothing at all without rows.
        let enter_hint = self.rows.get(self.highlighted).and_then(|row| {
            // A stale row can't be chosen while the new answer is prepared.
            if self.querying && row.kind != Kind::Typed {
                return None;
            }
            Some(match row.kind {
                Kind::StartServers => t!("tools.hint_start").into_owned(),
                Kind::Typed => t!("tools.hint_run").into_owned(),
                Kind::Program | Kind::File => t!("tools.hint_open").into_owned(),
            })
        });
        // "Nothing found" only once a served query came back empty; meanwhile the body says it
        // is searching, or why it can't (also before the first keystroke in the file query).
        let body_text = if self.status == Status::NoProgram {
            t!("tools.no_program").into_owned()
        } else if empty {
            self.mode.empty()
        } else if self.querying {
            t!("tools.searching").into_owned()
        } else if self.status == Status::Failed {
            t!("tools.start_failed").into_owned()
        } else {
            t!("tools.no_match").into_owned()
        };
        div()
            .id("tools-panel")
            .a11y(gpui::Role::Dialog, t!("tools.run_and_find"))
            .key_context(CONTEXT)
            .on_action(cx.listener(Self::up))
            .on_action(cx.listener(Self::down))
            .on_action(cx.listener(Self::reveal))
            .w(crate::theme::scaled_px(680.))
            .flex()
            .flex_col()
            .rounded(theme::r_12())
            .bg(theme::overlay())
            .shadow(theme::elev_3())
            .overflow_hidden()
            .ui_font()
            .text_size(theme::fs_14())
            .text_color(theme::text())
            // Clicks on the panel don't close it (only the backdrop does).
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .h(crate::theme::scaled_px(52.))
                    .px(theme::s_16())
                    .flex()
                    .items_center()
                    .gap(theme::s_12())
                    .border_b_1()
                    .border_color(theme::line())
                    .child(modes)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(theme::fs_15())
                            .child(self.input.clone()),
                    )
                    .when(self.processes, |d| {
                        d.child(
                            crate::components::Button::new(
                                "tools-processes",
                                t!("tools.processes"),
                            )
                            .icon(Icon::Activity)
                            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                                cx.emit(ToolsEvent::ViewProcesses);
                            })),
                        )
                    }),
            )
            .child(
                div()
                    .id("tools-results")
                    .role(gpui::Role::ListBox)
                    .aria_label(t!("a11y.results"))
                    .aria_size_of_set(count)
                    .py(theme::s_4())
                    .flex()
                    .flex_col()
                    .when(rows.is_empty(), |d| {
                        d.child(
                            div()
                                .h(theme::s_32() + theme::s_4())
                                .px(theme::s_16())
                                .flex()
                                .items_center()
                                .text_color(theme::text_subtle_raised())
                                .child(body_text),
                        )
                    })
                    .children(rows),
            )
            .child(
                div()
                    .h(theme::s_32() + theme::s_4())
                    .px(theme::s_16())
                    .flex()
                    .items_center()
                    .gap(theme::s_16())
                    .border_t_1()
                    .border_color(theme::line())
                    .text_size(theme::fs_12())
                    .text_color(theme::text_subtle_raised())
                    .children(enter_hint.map(|text| hint("Enter", text)))
                    .when(
                        !self.querying
                            && self
                                .rows
                                .get(self.highlighted)
                                .is_some_and(|row| row.kind == Kind::File),
                        |d| d.child(hint("Ctrl+Enter", t!("tools.hint_reveal").to_string())),
                    )
                    .child(hint("Esc", t!("tools.hint_close").to_string()))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_right()
                            .child(self.status_text()),
                    ),
            )
    }
}

impl ToolsPanel {
    /// One of the panel's two modes, as a segment of its track.
    fn mode_tab(&self, mode: Mode, cx: &Context<Self>) -> impl IntoElement {
        let on = self.mode == mode;
        let label = mode.label();
        div()
            .id(mode.id())
            .h(theme::h_ctl_sm())
            .px(theme::s_8())
            .flex()
            .items_center()
            .gap(theme::s_6())
            .cursor_pointer()
            .a11y_lazy(gpui::Role::RadioButton, || label.clone())
            .aria_selected(on)
            .map(|el| crate::components::segment(el, on, theme::text_muted()))
            .child(
                svg()
                    .path(mode.icon().path())
                    .size(theme::icon())
                    .flex_none()
                    .text_color(if on {
                        theme::text()
                    } else {
                        theme::text_muted()
                    }),
            )
            .child(
                div()
                    .text_size(theme::fs_12())
                    .text_color(if on {
                        theme::text()
                    } else {
                        theme::text_muted()
                    })
                    .child(label),
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.set_mode(mode, cx)))
    }
}

/// The first word of a command line, without the quotes a path may be in: a quoted program path
/// with spaces is one word, up to its closing quote.
fn first_word(text: &str) -> &str {
    let text = text.trim_start();
    if let Some(rest) = text.strip_prefix('"') {
        return rest.split('"').next().unwrap_or_default();
    }
    text.split_whitespace().next().unwrap_or_default()
}

/// Byte offset where the name starts and where the parent ends (separator excluded). A drive root
/// and single-segment text are all name.
fn split_label(label: &str) -> (usize, usize) {
    let trimmed = label.trim_end_matches(['\\', '/']);
    match trimmed.rfind(['\\', '/']) {
        Some(ix) if ix + 1 < trimmed.len() => (ix + 1, ix),
        _ => (0, 0),
    }
}

#[cfg(test)]
mod tests {
    use super::{first_word, split_label};

    #[test]
    fn the_first_word_is_the_program() {
        assert_eq!(first_word("notepad"), "notepad");
        assert_eq!(first_word("  code .  "), "code");
        assert_eq!(first_word(""), "");
        // A quoted program path with spaces is one word, up to its closing quote.
        assert_eq!(
            first_word(r#""C:\Program Files\App\app.exe" --fast"#),
            r"C:\Program Files\App\app.exe"
        );
    }

    #[test]
    fn a_path_splits_into_name_and_folder() {
        let label = "C:\\Users\\alex\\report.txt";
        let (name, parent) = split_label(label);
        assert_eq!(&label[name..], "report.txt");
        assert_eq!(&label[..parent], "C:\\Users\\alex");
        assert_eq!(split_label("report.txt"), (0, 0));
    }
}
