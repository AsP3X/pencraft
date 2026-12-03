//! Transition (old name): remove in the cleanup release.
//!
//! The gate: Quill doesn't continue while an older version is installed.

// Human: at every start of a window, Quill looks for installed copies of older versions. While it finds one,
// the window shows only the prompt to remove it, with no way past it: the user removes the copies, checks
// again, or quits Quill. Removing a copy never opens the gate by itself; only a search that comes back empty
// does. The search runs on a thread, so the window stays responsive, and no document shows before it is done.
// Agent: `Keeper` SPAWNS a thread for each search and each removal (`legacy::leftovers::find` and `remove` in
// the app, fakes in tests) and WAKES the window when one is done; the window polls it with `tick` every frame.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError};

use egui::RichText;

use super::{App, dialog_button, dialog_primary, window_buttons};
use crate::legacy::leftovers::{Copy, How};
use crate::theme;

/// What the window may show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Gate {
    /// The first search hasn't come back yet.
    Checking,
    /// These copies of older versions are installed: only the prompt to remove them shows.
    Blocked(Vec<Copy>),
    /// No older version is installed, or this run doesn't look: the app works.
    Open,
}

/// Looks for the copies of older versions.
type Find = Arc<dyn Fn() -> Vec<Copy> + Send + Sync>;
/// Removes one copy, or says why it couldn't.
type Remove = Arc<dyn Fn(&Copy) -> Result<(), String> + Send + Sync>;
/// Gets the window's attention when a search or a removal is done.
type Wake = Arc<dyn Fn() + Send + Sync>;

/// A search or a removal on its thread.
enum Job {
    Finding(Receiver<Vec<Copy>>),
    Removing(PathBuf, Receiver<Result<(), String>>),
}

/// The gate, and the searches and removals that decide it.
pub struct Keeper {
    /// What the window may show.
    pub gate: Gate,
    find: Option<Find>,
    remove: Option<Remove>,
    wake: Option<Wake>,
    /// The search or removal under way.
    job: Option<Job>,
    /// What the last removal of a copy said, by the copy's place, until the copy is gone.
    said: Vec<(PathBuf, String)>,
    /// Whether the window had the focus at the last frame.
    focused: bool,
}

impl Keeper {
    /// A gate that is open from the start, for a run that doesn't look (a picture, a private run).
    #[must_use]
    pub fn open() -> Keeper {
        Keeper { gate: Gate::Open, find: None, remove: None, wake: None, job: None, said: Vec::new(), focused: true }
    }

    /// A gate that is closed until the first search, which starts now, comes back empty.
    #[must_use]
    pub fn start(find: Find, remove: Remove, wake: Wake) -> Keeper {
        let mut keeper = Keeper { gate: Gate::Checking, find: Some(find), remove: Some(remove), wake: Some(wake), ..Keeper::open() };
        keeper.check();
        keeper
    }

    /// Whether the app works.
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.gate == Gate::Open
    }

    /// Whether copies of older versions were found, so that tool calls are refused.
    #[must_use]
    pub fn is_blocked(&self) -> bool {
        matches!(self.gate, Gate::Blocked(_))
    }

    /// Whether a search or a removal is under way.
    #[must_use]
    pub fn busy(&self) -> bool {
        self.job.is_some()
    }

    /// What the last removal of the copy at `at` said, while it is still there.
    #[must_use]
    pub fn said(&self, at: &Path) -> Option<&str> {
        self.said.iter().find(|(place, _)| place == at).map(|(_, said)| said.as_str())
    }

    /// Looks for the copies again, unless the gate is open or something is under way.
    pub fn check(&mut self) {
        if self.is_open() || self.busy() {
            return;
        }
        let (Some(find), Some(wake)) = (self.find.clone(), self.wake.clone()) else { return };
        let (send, receive) = std::sync::mpsc::channel();
        let started = std::thread::Builder::new().name("older-versions".to_owned()).spawn(move || {
            // The window may have closed meanwhile; then nobody waits for the answer.
            let _ = send.send(find());
            wake();
        });
        match started {
            Ok(_) => self.job = Some(Job::Finding(receive)),
            Err(error) => log::warn!("couldn't look for older versions: {error}"),
        }
    }

    /// Removes `copy`, unless something is under way; a search follows.
    pub fn remove(&mut self, copy: &Copy) {
        if self.is_open() || self.busy() {
            return;
        }
        let (Some(remove), Some(wake)) = (self.remove.clone(), self.wake.clone()) else { return };
        let (send, receive) = std::sync::mpsc::channel();
        let job = copy.clone();
        let started = std::thread::Builder::new().name("older-version-removal".to_owned()).spawn(move || {
            // The window may have closed meanwhile; then nobody waits for the answer.
            let _ = send.send(remove(&job));
            wake();
        });
        match started {
            Ok(_) => self.job = Some(Job::Removing(copy.at.clone(), receive)),
            Err(error) => self.tell(&copy.at, format!("Quill couldn't start removing it: {error}")),
        }
    }

    /// Notes whether the window has the focus; when it gets it while the gate is closed, the copies are looked
    /// for again (the user may have removed one meanwhile).
    pub fn focus(&mut self, focused: bool) {
        let got = focused && !self.focused;
        self.focused = focused;
        if got && matches!(self.gate, Gate::Blocked(_)) {
            self.check();
        }
    }

    /// Takes what a finished search or removal came to; `true` when the gate has just opened.
    pub fn tick(&mut self) -> bool {
        match self.job.take() {
            Some(Job::Finding(receive)) => match receive.try_recv() {
                Ok(found) => {
                    self.said.retain(|(at, _)| found.iter().any(|copy| &copy.at == at));
                    let opened = found.is_empty();
                    self.gate = if opened { Gate::Open } else { Gate::Blocked(found) };
                    return opened;
                }
                Err(TryRecvError::Empty) => self.job = Some(Job::Finding(receive)),
                Err(TryRecvError::Disconnected) => log::warn!("the search for older versions stopped before it was done"),
            },
            Some(Job::Removing(at, receive)) => match receive.try_recv() {
                Ok(done) => {
                    self.said.retain(|(place, _)| place != &at);
                    if let Err(why) = done {
                        self.tell(&at, why);
                    }
                    self.check();
                }
                Err(TryRecvError::Empty) => self.job = Some(Job::Removing(at, receive)),
                Err(TryRecvError::Disconnected) => {
                    self.tell(&at, "The removal stopped before it was done.".to_owned());
                    self.check();
                }
            },
            None => {}
        }
        false
    }

    fn tell(&mut self, at: &Path, why: String) {
        self.said.retain(|(place, _)| place != at);
        self.said.push((at.to_owned(), why));
    }
}

/// A gate that looks for the installed copies of older versions now, and removes them as the user asks.
pub fn looking(ctx: &egui::Context) -> Keeper {
    let ctx = ctx.clone();
    Keeper::start(Arc::new(crate::legacy::leftovers::find), Arc::new(crate::legacy::leftovers::remove), Arc::new(move || ctx.request_repaint()))
}

/// What the user chose in the prompt.
enum Choice {
    Remove(Copy),
    Show(PathBuf),
    Check,
    Quit,
}

impl App {
    /// Takes what the gate's searches and removals came to, and looks again when the window gets the focus;
    /// opens the files that waited once the gate opens.
    pub(super) fn tend_gate(&mut self, ctx: &egui::Context) {
        if self.gate.is_open() {
            return;
        }
        self.gate.focus(ctx.input(|i| i.focused));
        let opened = self.gate.tick();
        // Human: the server refuses tool calls only once copies were found; while the first search runs, the
        // calls wait for it here (`serve_tools`), so a client that just started Quill isn't turned away.
        if let Some(server) = &self.link {
            server.blocked.store(self.gate.is_blocked(), std::sync::atomic::Ordering::Relaxed);
        }
        if opened {
            for path in std::mem::take(&mut self.held) {
                self.open_path(&path);
            }
            ctx.request_repaint();
        }
    }

    /// The whole window while the gate is closed: the prompt to remove the older versions, and nothing else.
    // Human: no other part of the window, no menu item and no shortcut works meanwhile, and Escape does nothing.
    // Closing the window quits Quill. On Windows the top strip still moves the window and has its three buttons.
    pub(super) fn gate_window(&mut self, ui: &mut egui::Ui, frame: &eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.hold_menus(&ctx);
        let palette = theme::palette(self.dark());
        egui::Panel::top("gate-bar")
            .exact_size(theme::TAB_BAR_HEIGHT)
            .show_separator_line(false)
            .frame(egui::Frame::new().fill(palette.background))
            .show(ui, |ui| {
                let bar = ui.max_rect();
                let drag = ui.interact(bar, ui.scope_id().with("gate-drag"), egui::Sense::click_and_drag());
                if drag.drag_started() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
                }
                if cfg!(windows) {
                    ui.scope_builder(egui::UiBuilder::new().max_rect(bar).layout(egui::Layout::right_to_left(egui::Align::Center)), |ui| {
                        window_buttons(ui, palette);
                    });
                }
            });
        frame.set_traffic_lights_position(&ctx, egui::Rangef::new(0.0, theme::TAB_BAR_HEIGHT), theme::TRAFFIC_LIGHT_LEFT);
        let mut choice = None;
        egui::CentralPanel::default().frame(egui::Frame::new().fill(palette.background)).show(ui, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(theme::GATE_TOP);
                ui.set_max_width(theme::GATE_WIDTH);
                ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| choice = self.gate_prompt(ui, palette));
            });
        });
        let title = "Quill";
        if ctx.input(|i| i.viewport().title.as_deref() != Some(title)) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.to_owned()));
        }
        match choice {
            Some(Choice::Remove(copy)) => self.gate.remove(&copy),
            Some(Choice::Show(path)) => crate::legacy::leftovers::show(&path),
            Some(Choice::Check) => self.gate.check(),
            Some(Choice::Quit) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            None => {}
        }
        if self.gate.busy() {
            // Human: the spinner turns while a search or a removal runs.
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
    }

    /// The prompt's words, its rows and its buttons; what was chosen.
    fn gate_prompt(&self, ui: &mut egui::Ui, palette: theme::Palette) -> Option<Choice> {
        let mut choice = None;
        let busy = self.gate.busy();
        let Gate::Blocked(copies) = &self.gate.gate else {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Looking for older versions of Quill…");
            });
            // Human: a search that stopped before it was done can be tried again.
            if !busy {
                ui.add_space(theme::DIALOG_BUTTONS_GAP);
                choice = gate_buttons(ui, palette, false);
            }
            return choice;
        };
        ui.label(RichText::new("Remove the older version of Quill").strong().size(theme::DIALOG_TITLE_SIZE));
        ui.add_space(theme::DIALOG_LIST_GAP);
        ui.label("Quill continues once the older version is gone. Your designs, settings and keys are already in Quill.");
        ui.add_space(theme::DIALOG_GAP);
        for copy in copies {
            ui.horizontal(|ui| {
                let (text, show) = match copy.how {
                    How::Program if cfg!(windows) => ("Show in Explorer", true),
                    How::Program => ("Show in Finder", true),
                    How::Bundle | How::Uninstall { .. } => ("Remove", false),
                };
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add_enabled(!busy, dialog_button(text)).clicked() {
                        choice = Some(if show { Choice::Show(copy.at.clone()) } else { Choice::Remove(copy.clone()) });
                    }
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.add(egui::Label::new(copy.at.display().to_string()).truncate());
                    });
                });
            });
            if let Some(said) = self.gate.said(&copy.at) {
                ui.label(RichText::new(said).color(theme::PROBLEM));
            }
            ui.add_space(theme::DIALOG_LIST_GAP);
        }
        ui.add_space(theme::DIALOG_BUTTONS_GAP);
        if let Some(chosen) = gate_buttons(ui, palette, busy) {
            choice = Some(chosen);
        }
        choice
    }

    /// Lets the menu bar's clicks go by unanswered while the gate is closed; Quit still quits (craft-quit).
    #[cfg_attr(not(target_os = "macos"), expect(clippy::unused_self, clippy::needless_pass_by_ref_mut, reason = "only macOS has a menu bar"))]
    fn hold_menus(&mut self, ctx: &egui::Context) {
        #[cfg(target_os = "macos")]
        if let Some(menu) = &mut self.native_menu {
            menu.set_gate(craft_menu::Gate { modal: true, recording_shortcut: false, text_editing: false });
            drop(menu.take_clicks(ctx));
        }
        #[cfg(not(target_os = "macos"))]
        let _ = ctx;
    }
}

/// **Check again** and **Quit Quill**, with a spinner while something is under way.
fn gate_buttons(ui: &mut egui::Ui, palette: theme::Palette, busy: bool) -> Option<Choice> {
    let mut choice = None;
    ui.horizontal(|ui| {
        if ui.add_enabled(!busy, dialog_primary("Check again", palette)).clicked() {
            choice = Some(Choice::Check);
        }
        if ui.add(dialog_button("Quit Quill")).clicked() {
            choice = Some(Choice::Quit);
        }
        if busy {
            ui.spinner();
        }
    });
    choice
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    fn old() -> Copy {
        Copy { at: PathBuf::from("/Applications").join(crate::legacy::OLD_BUNDLE), how: How::Bundle, running: false }
    }

    /// Ticks `keeper` until its search or removal is done.
    fn settle(keeper: &mut Keeper) {
        let started = std::time::Instant::now();
        while keeper.busy() {
            assert!(started.elapsed() < std::time::Duration::from_secs(5), "the keeper never finished");
            keeper.tick();
            std::thread::yield_now();
        }
    }

    #[test]
    fn gate_opens_only_on_an_empty_find() {
        // Human: the searches answer in turn: the copy, the copy again after it was removed, then nothing.
        let answers = Arc::new(Mutex::new(vec![vec![], vec![old()], vec![old()]]));
        let removed = Arc::new(Mutex::new(Vec::new()));
        let find = {
            let answers = answers.clone();
            move || answers.lock().unwrap().pop().unwrap_or_default()
        };
        let remove = {
            let removed = removed.clone();
            move |copy: &Copy| {
                removed.lock().unwrap().push(copy.at.clone());
                Ok(())
            }
        };
        let mut keeper = Keeper::start(Arc::new(find), Arc::new(remove), Arc::new(|| {}));
        assert_eq!(keeper.gate, Gate::Checking);
        settle(&mut keeper);
        assert_eq!(keeper.gate, Gate::Blocked(vec![old()]));
        keeper.remove(&old());
        settle(&mut keeper);
        assert_eq!(*removed.lock().unwrap(), vec![old().at]);
        assert_eq!(keeper.gate, Gate::Blocked(vec![old()]));
        keeper.check();
        settle(&mut keeper);
        assert_eq!(keeper.gate, Gate::Open);
    }

    #[test]
    fn what_a_removal_said_stays_with_its_row() {
        let answers = Arc::new(Mutex::new(vec![vec![old()], vec![old()]]));
        let find = move || answers.lock().unwrap().pop().unwrap_or_default();
        let mut keeper = Keeper::start(Arc::new(find), Arc::new(|_: &Copy| Err("Quit the older version first.".to_owned())), Arc::new(|| {}));
        settle(&mut keeper);
        keeper.remove(&old());
        settle(&mut keeper);
        assert_eq!(keeper.gate, Gate::Blocked(vec![old()]));
        assert_eq!(keeper.said(&old().at), Some("Quit the older version first."));
    }

    #[test]
    fn focus_looks_again_only_while_blocked() {
        let looked = Arc::new(Mutex::new(0));
        let find = {
            let looked = looked.clone();
            move || {
                *looked.lock().unwrap() += 1;
                vec![old()]
            }
        };
        let mut keeper = Keeper::start(Arc::new(find), Arc::new(|_: &Copy| Ok(())), Arc::new(|| {}));
        settle(&mut keeper);
        keeper.focus(false);
        keeper.focus(true);
        settle(&mut keeper);
        keeper.focus(true);
        settle(&mut keeper);
        assert_eq!(*looked.lock().unwrap(), 2);
        assert!(Keeper::open().gate == Gate::Open && !Keeper::open().busy());
    }
}
