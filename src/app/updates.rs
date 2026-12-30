//! The version in the corner of the window, and updating to a newer one.

use super::*;
use crate::update::{self, Release, Version};
use std::sync::atomic::{AtomicU64, Ordering};

enum State {
    /// Nothing is known yet, or there is nothing newer.
    Quiet(&'static str),
    Checking(Receiver<Result<Option<Release>, String>>),
    Available(Release),
    Installing(Version, Arc<AtomicU64>, Receiver<Result<(), String>>),
    /// In place, and used from the next start on.
    Ready(Version),
    Failed(String),
}

pub(super) struct Updates {
    state: State,
    /// Whether to look for a new version whenever the app starts.
    pub(super) at_start: bool,
    /// Start the new version after closing.
    relaunch: bool,
}

impl Default for Updates {
    fn default() -> Self {
        Self {
            state: State::Quiet(""),
            at_start: true,
            relaunch: false,
        }
    }
}

impl Updates {
    #[cfg(test)]
    pub(super) fn found(release: Release) -> Self {
        Self {
            state: State::Available(release),
            ..Self::default()
        }
    }

    fn poll(&mut self) {
        let gone = || Err("It stopped unexpectedly".to_owned());
        let next = match &self.state {
            State::Checking(rx) => match rx.try_recv() {
                Err(TryRecvError::Empty) => return,
                answer => match answer.unwrap_or_else(|_| gone().map(|()| None)) {
                    Ok(Some(release)) => State::Available(release),
                    Ok(None) => State::Quiet("This is the latest version."),
                    Err(problem) => State::Failed(problem),
                },
            },
            State::Installing(version, _, rx) => match rx.try_recv() {
                Err(TryRecvError::Empty) => return,
                answer => match answer.unwrap_or_else(|_| gone()) {
                    Ok(()) => State::Ready(*version),
                    Err(problem) => State::Failed(problem),
                },
            },
            _ => return,
        };
        self.state = next;
    }
}

/// Does something slow on another thread and wakes the window when it is done.
fn in_background<T: Send + 'static>(
    ctx: &egui::Context,
    work: impl FnOnce() -> T + Send + 'static,
) -> Receiver<T> {
    let (tx, rx) = channel();
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let _ = tx.send(work());
        ctx.request_repaint();
    });
    rx
}

impl App {
    /// Looks for a newer version, unless that was turned off.
    pub fn check_at_start(&mut self, ctx: &egui::Context) {
        if self.updates.at_start {
            self.check_for_update(ctx);
        }
    }

    fn check_for_update(&mut self, ctx: &egui::Context) {
        let check = || update::check(Version::current());
        self.updates.state = State::Checking(in_background(ctx, check));
    }

    fn install_update(&mut self, ctx: &egui::Context, release: Release) {
        let Some(program) = update::program() else {
            self.updates.state = State::Failed("Couldn't find the program's own file".into());
            return;
        };
        let percent = Arc::new(AtomicU64::new(0));
        let (version, shown) = (release.version, percent.clone());
        let install = move || update::install(&release, program, &percent);
        self.updates.state = State::Installing(version, shown, in_background(ctx, install));
    }

    /// Closes the window, and has the new version open the same board.
    pub(super) fn restart(&mut self) {
        self.updates.relaunch = true;
    }

    /// Called once the window has closed.
    pub(super) fn relaunch(&self) {
        let Some(program) = update::program().filter(|_| self.updates.relaunch) else {
            return;
        };
        let mut command = std::process::Command::new(program);
        command.args(self.path.as_ref().and_then(|p| std::path::absolute(p).ok()));
        if let Err(e) = command.spawn() {
            eprintln!("Couldn't start {}: {e}", program.display());
        }
    }

    /// The version, or a bright button once there is a newer one.
    pub(super) fn update_menu(&mut self, ui: &mut Ui) {
        self.updates.poll();
        let ctx = ui.ctx().clone();
        let (icon, name) = match &self.updates.state {
            State::Available(release) => (
                icons::ARROW_CIRCLE_UP,
                format!("Update to {}", release.version),
            ),
            State::Installing(_, percent, _) => {
                // The other thread only wakes the window at the end.
                ctx.request_repaint_after(Duration::from_millis(100));
                let percent = percent.load(Ordering::Relaxed);
                (icons::DOWNLOAD_SIMPLE, format!("Updating: {percent}%"))
            }
            State::Ready(_) => (icons::ARROW_CLOCKWISE, "Restart to update".into()),
            _ => (icons::INFO, format!("Version {}", Version::current())),
        };
        let bright = matches!(self.updates.state, State::Available(_) | State::Ready(_));
        let button = match bright {
            true => Button::new(icons::colored(ui, icon, &name, Color32::WHITE)).fill(NEWS),
            false => Button::new(icons::label(ui, icon, &name)).frame(false),
        };
        let (mut check, mut install, mut restart) = (false, None, false);
        menu(ui, button, |ui| {
            ui.set_width(270.0);
            match &self.updates.state {
                State::Quiet(words) => {
                    ui.label(format!(
                        "Whiteboard Planner {}. {words}",
                        Version::current()
                    ));
                    check = ui.button("Check for updates").clicked();
                }
                State::Checking(_) => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Looking for a newer version");
                    });
                }
                State::Available(release) => {
                    ui.label(format!(
                        "Version {} is out. You have {}.",
                        release.version,
                        Version::current()
                    ));
                    let label = icons::label(ui, icons::DOWNLOAD_SIMPLE, "Download and install");
                    if ui.button(label).clicked() {
                        install = Some(release.clone());
                    }
                }
                State::Installing(version, percent, _) => {
                    ui.label(format!(
                        "Downloading version {version}. You can keep working."
                    ));
                    let done = percent.load(Ordering::Relaxed) as f32 / 100.0;
                    ui.add(egui::ProgressBar::new(done));
                }
                State::Ready(version) => {
                    ui.label(format!(
                        "Version {version} is installed and starts the next time you open the app."
                    ));
                    let label = icons::label(ui, icons::ARROW_CLOCKWISE, "Restart now");
                    restart = ui.button(label).clicked();
                }
                State::Failed(problem) => {
                    ui.label(problem);
                    check = ui.button("Try again").clicked();
                }
            }
            ui.separator();
            ui.hyperlink_to("What's new, and all downloads", update::PAGE);
            ui.checkbox(&mut self.updates.at_start, "Look for updates at the start");
        });
        if check {
            self.check_for_update(&ctx);
        }
        if let Some(release) = install {
            self.install_update(&ctx, release);
        }
        if restart {
            self.try_leave(&ctx, Leave::Restart);
        }
    }
}

/// Behind the button when there is something new.
const NEWS: Color32 = Color32::from_rgb(44, 98, 62);
