//! The keys, and the window to see and change them, opened with F1.

use super::*;

/// What a key of the user's choice can do. The rest are fixed, as every app has them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Action {
    Select,
    SelectArea,
    Pen,
    Text,
    Eraser,
    Stamp,
    Dropper,
    Note,
    Area,
    Lamp,
    Duck,
    Write,
    Fit,
    Status,
    Checklist,
    Branch,
}

use Action::*;

/// The action, its name in the settings file, what it is called, and its usual key.
/// Keep the usual keys in step with the table in README.md.
const ACTIONS: [(Action, &str, &str, Key); 16] = [
    (Select, "select", "Select", Key::V),
    (SelectArea, "select-area", "Select area", Key::M),
    (Pen, "pen", "Pen", Key::B),
    (Text, "text", "Text", Key::T),
    (Eraser, "eraser", "Eraser", Key::E),
    (Stamp, "stamp", "Stamps", Key::K),
    (Dropper, "dropper", "Pick colour", Key::I),
    (Note, "note", "New note", Key::N),
    (Area, "area", "Named area", Key::A),
    (Lamp, "lamp", "Lamp", Key::L),
    (Duck, "duck", "Rubber duck", Key::Q),
    (Write, "write", "Write panel", Key::W),
    (Fit, "fit", "Show the whole board", Key::F),
    (Status, "status", "Next status", Key::S),
    (Checklist, "checklist", "Checklist", Key::C),
    (Branch, "branch", "Add a branch", Key::G),
];
const TOOLS: &[Action] = &[Select, SelectArea, Pen, Text, Eraser, Stamp, Dropper];
const BOARD: &[Action] = &[Note, Area, Lamp, Duck, Write, Fit];
const NOTE: &[Action] = &[Status, Checklist, Branch];
const FIXED: [(&str, &str); 10] = [
    ("Ctrl+S", "Save"),
    ("Ctrl+O", "Open"),
    ("Ctrl+N", "New board"),
    ("Ctrl+F", "Find"),
    ("Ctrl+A", "Select everything"),
    ("Ctrl+D", "Duplicate"),
    ("Ctrl+Z", "Undo"),
    ("Ctrl+Y", "Redo"),
    ("Del", "Delete"),
    ("Esc", "Back to Select"),
];

/// Which key does what, in the order of `ACTIONS`.
#[derive(Clone, PartialEq)]
pub(super) struct Keys([KeyboardShortcut; ACTIONS.len()]);

impl Default for Keys {
    fn default() -> Self {
        Self(ACTIONS.map(|(.., key)| KeyboardShortcut::new(Modifiers::NONE, key)))
    }
}

impl Keys {
    fn get(&self, action: Action) -> KeyboardShortcut {
        self.0[action as usize]
    }

    /// The key as it is written on buttons and in hints.
    pub(super) fn name(&self, action: Action) -> String {
        name(self.get(action), Key::symbol_or_name)
    }

    /// An action whose key was just pressed.
    pub(super) fn pressed(&self, ctx: &egui::Context) -> Option<Action> {
        let found = ctx.input_mut(|i| take_key(i, |keys| self.0.contains(&keys)))?;
        let position = self.0.iter().position(|k| *k == found)?;
        Some(ACTIONS[position].0)
    }

    /// Whatever had the key before gets the old one of this action, so that no two
    /// share one. Returns that other action.
    fn set(&mut self, action: Action, keys: KeyboardShortcut) -> Option<Action> {
        let old = std::mem::replace(&mut self.0[action as usize], keys);
        let taken = |(i, k): (usize, &KeyboardShortcut)| *k == keys && i != action as usize;
        let other = self.0.iter().enumerate().position(|(i, k)| taken((i, k)))?;
        self.0[other] = old;
        Some(ACTIONS[other].0)
    }

    pub(super) fn to_text(&self) -> String {
        let lines = ACTIONS.iter().zip(&self.0);
        let lines = lines.map(|((_, id, ..), keys)| format!("{id}={}\n", name(*keys, Key::name)));
        lines.collect()
    }

    /// Anything it doesn't understand keeps its usual key.
    pub(super) fn from_text(text: &str) -> Self {
        let mut all = Self::default();
        for line in text.lines() {
            if let Some((id, keys)) = line.split_once('=')
                && let Some((action, ..)) = ACTIONS.iter().find(|a| a.1 == id)
                && let Some(keys) = parse(keys)
            {
                all.set(*action, keys);
            }
        }
        all
    }
}

fn name(keys: KeyboardShortcut, key: impl Fn(Key) -> &'static str) -> String {
    let m = keys.modifiers;
    let mut name = String::new();
    for (held, word) in [(m.command, "Ctrl+"), (m.alt, "Alt+"), (m.shift, "Shift+")] {
        if held {
            name += word;
        }
    }
    name + key(keys.logical_key)
}

fn parse(text: &str) -> Option<KeyboardShortcut> {
    let mut modifiers = Modifiers::NONE;
    let mut rest = text;
    for (word, held) in [
        ("Ctrl+", Modifiers::COMMAND),
        ("Alt+", Modifiers::ALT),
        ("Shift+", Modifiers::SHIFT),
    ] {
        if let Some(after) = rest.strip_prefix(word) {
            modifiers = modifiers.plus(held);
            rest = after;
        }
    }
    let keys = KeyboardShortcut::new(modifiers, Key::from_name(rest)?);
    is_free(keys).then_some(keys)
}

/// Whether a key doesn't already do something that can't be changed.
fn is_free(keys: KeyboardShortcut) -> bool {
    use Key::*;
    let never = [Escape, Delete, Backspace, Enter, Tab, F1, Copy, Cut, Paste];
    let with_ctrl = [S, O, N, F, A, D, Z, Y, C, X, V, Plus, Minus, Equals, Num0];
    let key = keys.logical_key;
    !never.contains(&key) && !(keys.modifiers.command && with_ctrl.contains(&key))
}

/// Takes the first pressed key that is `wanted` out of the input. Unlike egui's own
/// shortcuts, B and Shift+B are different keys.
fn take_key(
    input: &mut egui::InputState,
    wanted: impl Fn(KeyboardShortcut) -> bool,
) -> Option<KeyboardShortcut> {
    let mut found = None;
    input.events.retain(|event| {
        if let egui::Event::Key {
            key,
            pressed: true,
            modifiers,
            ..
        } = event
            && found.is_none()
        {
            let held = Modifiers {
                alt: modifiers.alt,
                shift: modifiers.shift,
                command: modifiers.command,
                ..Modifiers::NONE
            };
            let keys = KeyboardShortcut::new(held, *key);
            if wanted(keys) {
                found = Some(keys);
                return false;
            }
        }
        true
    });
    found
}

/// The window with the keys, while it is open.
#[derive(Default)]
pub(super) struct Window {
    /// Waiting for a new key for this.
    changing: Option<Action>,
    /// What came of the last change.
    message: String,
}

impl App {
    /// A hint for a button, with the key that does the same.
    pub(super) fn hint(&self, words: &str, action: Action) -> String {
        format!("{words} ({})", self.keys.name(action))
    }

    pub(super) fn keys_button(&mut self, ui: &mut Ui) {
        let label = icons::label(ui, icons::KEYBOARD, "Keys");
        let hint = "See and change the keys (F1)";
        if ui.button(label).on_hover_text(hint).clicked() {
            self.show_keys = Some(Window::default());
        }
    }

    pub(super) fn keys_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut window) = self.show_keys.take() else {
            return;
        };
        self.choose_key(ctx, &mut window);
        let frame = egui::Frame::popup(&ctx.global_style()).inner_margin(22.0);
        let modal = egui::Modal::new(egui::Id::unique("keys")).frame(frame);
        let modal = modal.show(ctx, |ui| {
            ui.set_width(470.0);
            ui.label("Click a key to change it.");
            ui.add_space(12.0);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 56.0;
                ui.vertical(|ui| {
                    self.own_keys(ui, "Tools", TOOLS, &mut window);
                    ui.add_space(12.0);
                    self.own_keys(ui, "On the board", BOARD, &mut window);
                });
                ui.vertical(|ui| {
                    self.own_keys(ui, "Selected note", NOTE, &mut window);
                    ui.add_space(12.0);
                    fixed_keys(ui);
                });
            });
            ui.add_space(12.0);
            // Always there, so that the window doesn't change size.
            ui.label(match window.message.as_str() {
                "" => " ",
                message => message,
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let changed = self.keys != Keys::default();
                let close = ui.button("Close").clicked();
                let reset = ui.add_enabled(changed, Button::new("Use the usual keys"));
                if reset.clicked() {
                    self.keys = Keys::default();
                    window = Window {
                        message: "All keys are back to the usual ones.".into(),
                        ..Default::default()
                    };
                }
                close
            })
            .inner
        });
        let again = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F1));
        if !(modal.inner || modal.should_close() || again) {
            self.show_keys = Some(window);
        }
    }

    /// Takes the next key for the action that waits for one.
    fn choose_key(&mut self, ctx: &egui::Context, window: &mut Window) {
        let Some(action) = window.changing else {
            return;
        };
        let Some(keys) = ctx.input_mut(|i| take_key(i, |_| true)) else {
            return;
        };
        if keys.logical_key == Key::Escape {
            *window = Window::default();
            return;
        }
        let pressed = name(keys, Key::symbol_or_name);
        if !is_free(keys) {
            window.message = format!("{pressed} is always the same. Press another key, or Esc.");
            return;
        }
        let words = ACTIONS[action as usize].2;
        window.changing = None;
        window.message = match self.keys.set(action, keys) {
            None => format!("{words} is now {pressed}."),
            Some(other) => {
                let old = self.keys.name(other);
                let other = ACTIONS[other as usize].2;
                format!("{words} is now {pressed}, and {other} is {old} instead.")
            }
        };
    }

    fn own_keys(&self, ui: &mut Ui, title: &str, actions: &[Action], window: &mut Window) {
        grid(ui, title, |ui| {
            for action in actions {
                let waiting = window.changing == Some(*action);
                let key = match waiting {
                    true => "…".into(),
                    false => self.keys.name(*action),
                };
                let words = ACTIONS[*action as usize].2;
                let button = Button::new(egui::RichText::new(key).monospace()).selected(waiting);
                let button = ui.add(button).on_hover_text("Change this key");
                if button.clicked() {
                    window.changing = (!waiting).then_some(*action);
                    window.message = match waiting {
                        true => String::new(),
                        false => format!("Press the new key for {words}, or Esc to keep it."),
                    };
                }
                ui.label(words);
                ui.end_row();
            }
        });
    }
}

fn fixed_keys(ui: &mut Ui) {
    grid(ui, "Always the same", |ui| {
        for (key, does) in FIXED {
            ui.monospace(key);
            ui.label(does);
            ui.end_row();
        }
    });
}

fn grid(ui: &mut Ui, title: &str, rows: impl FnOnce(&mut Ui)) {
    ui.strong(title);
    ui.add_space(2.0);
    egui::Grid::new(title)
        .num_columns(2)
        .min_col_width(24.0)
        .spacing(vec2(14.0, 5.0))
        .show(ui, rows);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_survive_being_saved() {
        assert!((0..ACTIONS.len()).all(|i| ACTIONS[i].0 as usize == i));
        let mut keys = Keys::default();
        let ctrl_shift_p = Modifiers::COMMAND.plus(Modifiers::SHIFT);
        keys.set(Pen, KeyboardShortcut::new(ctrl_shift_p, Key::P));
        keys.set(
            Lamp,
            KeyboardShortcut::new(Modifiers::ALT, Key::OpenBracket),
        );
        // The lamp's own key was freed, and the eraser swaps with text.
        keys.set(Eraser, KeyboardShortcut::new(Modifiers::NONE, Key::T));
        assert_eq!(keys.name(Pen), "Ctrl+Shift+P");
        assert_eq!(
            (keys.name(Eraser), keys.name(Text)),
            ("T".into(), "E".into())
        );
        assert!(Keys::from_text(&keys.to_text()) == keys);
        // Nonsense and keys that can't be changed are left alone.
        let odd = Keys::from_text("pen=Ctrl+S\nlamp=Escape\nhat=B\nduck\ntext=Blah");
        assert!(odd == Keys::default());
    }
}
