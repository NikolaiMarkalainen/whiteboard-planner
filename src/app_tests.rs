//! Drives the real UI with simulated mouse and keyboard input, without a window.

use super::*;
use eframe::egui::{Event, RawInput};

struct Harness {
    ctx: egui::Context,
    app: App,
    time: f64,
    modifiers: Modifiers,
    /// Only for drawing what the window would show.
    camera: Option<crate::picture::Camera>,
    shapes: Vec<egui::epaint::ClippedShape>,
}

impl Harness {
    fn new() -> Self {
        Self::filmed(None)
    }

    fn filmed(camera: Option<crate::picture::Camera>) -> Self {
        let mut h = Self {
            ctx: {
                let ctx = egui::Context::default();
                crate::icons::install(&ctx);
                ctx
            },
            app: App::default(),
            time: 0.0,
            modifiers: Modifiers::NONE,
            camera,
            shapes: vec![],
        };
        h.frame(vec![]);
        h.frame(vec![]);
        // Screen distances equal board distances, which keeps the tests simple.
        h.app.view = View {
            pan: h.app.canvas.center().to_vec2(),
            zoom: 1.0,
        };
        h
    }

    fn frame(&mut self, mut events: Vec<Event>) {
        events.insert(0, Event::ModifiersChanged(self.modifiers));
        self.time += 0.05;
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 800.0))),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        let app = &mut self.app;
        let mut output = self.ctx.run_ui(input, |ui| app.show(ui));
        match &mut self.camera {
            Some(camera) => self.shapes = camera.load(output),
            None => {
                output.textures_delta.clear();
                self.shapes = output.shapes;
            }
        }
    }

    fn clear_and_wait(&mut self) {
        self.app.clear_selection();
        for _ in 0..20 {
            self.frame(vec![]);
        }
    }

    fn shoot(&mut self, path: &Path) {
        for _ in 0..8 {
            self.frame(vec![]);
        }
        let camera = self.camera.as_mut().unwrap();
        let size = vec2(1200.0, 800.0);
        let image = camera.shoot(&self.ctx, self.shapes.clone(), size, 1.0);
        std::fs::write(path, photo::encode_png(&image.unwrap()).unwrap()).unwrap();
    }

    fn button(&self, pos: Pos2, pressed: bool) -> Event {
        let modifiers = self.modifiers;
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers,
        }
    }

    fn click(&mut self, p: Pos2) {
        self.frame(vec![Event::PointerMoved(p)]);
        self.frame(vec![self.button(p, true)]);
        self.frame(vec![self.button(p, false)]);
    }

    /// A separate click, not the second half of a double-click.
    fn single_click(&mut self, p: Pos2) {
        self.time += 2.0;
        self.click(p);
    }

    fn drag(&mut self, from: Pos2, to: Pos2) {
        self.time += 2.0;
        self.frame(vec![Event::PointerMoved(from)]);
        self.frame(vec![self.button(from, true)]);
        self.frame(vec![Event::PointerMoved(from.lerp(to, 0.5))]);
        self.frame(vec![Event::PointerMoved(to)]);
        self.frame(vec![self.button(to, false)]);
        self.frame(vec![]);
    }

    fn key(&mut self, key: Key, modifiers: Modifiers) {
        self.modifiers = modifiers;
        let event = |pressed| Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        };
        self.frame(vec![event(true)]);
        self.frame(vec![event(false)]);
        self.modifiers = Modifiers::NONE;
        self.frame(vec![]);
    }

    fn note(&mut self, p: Pos2, text: &str) -> CardId {
        self.time += 2.0;
        self.click(p);
        self.click(p);
        self.frame(vec![]);
        self.frame(vec![Event::Text(text.into())]);
        self.key(Key::Escape, Modifiers::NONE);
        assert!(self.app.editing.is_none());
        self.app.board.cards.last().unwrap().id
    }

    /// Waits for the strings to stop swinging.
    fn settle(&mut self) {
        for _ in 0..250 {
            self.frame(vec![]);
        }
    }

    fn pin(&self, id: CardId) -> Pos2 {
        self.app
            .view
            .to_screen(self.app.board.card(id).unwrap().pin())
    }
}

#[test]
fn write_move_undo_and_redo() {
    let mut h = Harness::new();
    let id = h.note(pos2(400.0, 300.0), "Suspect");
    assert_eq!(h.app.board.cards.len(), 1);
    assert_eq!(h.app.board.card(id).unwrap().text, "Suspect");
    let before = h.app.board.card(id).unwrap().pos;
    h.drag(pos2(400.0, 300.0), pos2(500.0, 340.0));
    let moved = h.app.board.card(id).unwrap().pos - before;
    assert!((moved - vec2(100.0, 40.0)).length() < 0.1, "{moved:?}");
    h.key(Key::Z, Modifiers::COMMAND);
    assert_eq!(h.app.board.card(id).unwrap().pos, before);
    h.key(Key::Z, Modifiers::COMMAND);
    assert!(h.app.board.cards.is_empty());
    h.key(Key::Y, Modifiers::COMMAND);
    h.key(Key::Y, Modifiers::COMMAND);
    assert_ne!(h.app.board.card(id).unwrap().pos, before);
}

#[test]
fn thread_colour_changes_all_strings_or_only_the_selected_one() {
    let mut h = Harness::new();
    let a = h.note(pos2(300.0, 200.0), "A");
    let b = h.note(pos2(800.0, 200.0), "B");
    let c = h.note(pos2(800.0, 500.0), "C");
    let d = h.note(pos2(300.0, 500.0), "D");
    for (from, to) in [(a, b), (b, c), (c, d)] {
        h.app.tie(from, to);
    }
    h.app.clear_selection();
    h.frame(vec![]);
    let colors = |h: &Harness| -> Vec<_> { h.app.board.links.iter().map(|l| l.color).collect() };
    let (blue, green) = (Color32::from_rgb(1, 2, 200), Color32::from_rgb(1, 200, 2));
    h.app.selected_link = Some((b, c));
    h.app.set_thread_color(green);
    assert_eq!(colors(&h), [None, Some(green), None]);
    // The string with its own colour keeps it, and new strings match the others.
    h.app.selected_link = None;
    h.app.set_thread_color(blue);
    h.app.tie(d, a);
    assert_eq!(
        colors(&h),
        [Some(blue), Some(green), Some(blue), Some(blue)]
    );
}

#[test]
fn the_board_or_the_selection_is_written_out() {
    let mut h = Harness::new();
    let a = h.note(pos2(200.0, 200.0), "Alpha");
    h.note(pos2(200.0, 500.0), "Beta");
    for card in &mut h.app.board.cards {
        card.status = Some(planning::Status::Todo);
    }
    h.app.clear_selection();
    h.key(Key::W, Modifiers::NONE);
    h.frame(vec![]);
    assert!(h.app.written().contains("- Alpha\n- Beta\n"));
    h.app.select_only(a);
    h.frame(vec![]);
    let text = h.app.written();
    assert!(
        text.contains("- Alpha\n") && !text.contains("Beta"),
        "{text}"
    );
    h.key(Key::Escape, Modifiers::NONE);
    assert!(h.app.write.is_none());
}

#[test]
#[cfg(unix)]
fn claude_answers_in_the_write_panel() {
    let mut h = Harness::new();
    h.note(pos2(200.0, 200.0), "Alpha");
    h.app.clear_selection();
    h.key(Key::W, Modifiers::NONE);
    h.frame(vec![]);
    let ctx = h.ctx.clone();
    h.app
        .ask_claude(&ctx, Some(crate::claude::tests::FAKE.into()));
    let start = std::time::Instant::now();
    while h.app.answer().is_none() {
        assert!(start.elapsed().as_secs() < 20);
        std::thread::sleep(Duration::from_millis(10));
        h.frame(vec![]);
    }
    let answer = h.app.answer().unwrap();
    assert!(answer.contains("status on"), "{answer}");
    h.app.place_answer(&ctx);
    h.frame(vec![]);
    let area = h.app.board.cards.iter().find(|c| c.is_area()).unwrap();
    let inside: Vec<_> = h.app.board.contents(area).collect();
    assert_eq!(inside.len(), h.app.board.cards.len() - 2);
    assert!(h.app.board.area.contains_rect(area.rect()));
    h.key(Key::Z, Modifiers::COMMAND);
    assert_eq!(h.app.board.cards.len(), 1);
    // Without Claude Code, it says what to do.
    h.key(Key::W, Modifiers::NONE);
    h.app.ask_claude(&ctx, None);
    assert!(h.app.answer().unwrap().contains("claude auth login"));
}

#[test]
fn notes_wait_until_what_blocks_them_is_done() {
    let mut h = Harness::new();
    let a = h.note(pos2(200.0, 200.0), "First");
    let b = h.note(pos2(600.0, 200.0), "Second");
    let c = h.note(pos2(600.0, 500.0), "[x] One\n[ ] Two");
    h.app.tie(a, b);
    h.app.tie(b, c);
    let waiting = |h: &Harness, id| -> Vec<CardId> {
        h.app.board.blockers(id).iter().map(|c| c.id).collect()
    };
    assert!(waiting(&h, b).is_empty());
    h.app.board.links[0].label = "Blocks ".into();
    h.app.board.links[1].label = "needs".into();
    assert_eq!(waiting(&h, b), [a, c]);
    assert_eq!((waiting(&h, a), waiting(&h, c)), (vec![], vec![]));
    h.frame(vec![]);
    h.app.board.card_mut(a).unwrap().status = Some(planning::Status::Done);
    h.app.board.card_mut(c).unwrap().text = "[x] One\n[x] Two".into();
    assert!(waiting(&h, b).is_empty());
}

#[test]
fn eyedropper_picks_up_colours_for_the_pen_or_the_selection() {
    let mut h = Harness::new();
    let mut pixels = vec![Color32::RED; 8 * 4];
    for (i, pixel) in pixels.iter_mut().enumerate() {
        if i % 8 >= 4 {
            *pixel = Color32::from_rgb(10, 20, 250);
        }
    }
    let png = photo::encode_png(&egui::ColorImage::new([8, 4], pixels)).unwrap();
    let at = h.app.view.to_world(pos2(800.0, 500.0));
    h.app.add_image(png, at).unwrap();
    let photo = h
        .app
        .view
        .rect(photo_rect(h.app.board.cards.last().unwrap()));
    let id = h.note(pos2(300.0, 300.0), "Note");
    h.app.clear_selection();

    // For the pen: the exact pixel of a photo, and then the pen is ready.
    h.key(Key::I, Modifiers::NONE);
    h.single_click(photo.lerp_inside(vec2(0.8, 0.5)));
    assert!(h.app.tool == Tool::Pen);
    assert_eq!(h.app.pen_color(), Color32::from_rgb(10, 20, 250));
    // From empty board, for the text tool, which stays in hand.
    h.key(Key::T, Modifiers::NONE);
    h.key(Key::I, Modifiers::NONE);
    h.single_click(pos2(560.0, 650.0));
    assert!(h.app.tool == Tool::Text);
    assert_eq!(h.app.pen_color(), h.app.board.color);
    // For the selected note, without selecting what was clicked.
    h.key(Key::V, Modifiers::NONE);
    h.app.select_only(id);
    h.key(Key::I, Modifiers::NONE);
    h.single_click(photo.lerp_inside(vec2(0.2, 0.5)));
    let color = Color32::RED;
    assert_eq!(
        h.app.board.card(id).unwrap().content,
        Content::Note { color }
    );
    assert!(h.app.tool == Tool::Select && h.app.selection.contains(&id));
    // Escape leaves everything as it was.
    h.key(Key::I, Modifiers::NONE);
    h.key(Key::Escape, Modifiers::NONE);
    assert!(h.app.tool == Tool::Select);
}

#[test]
fn the_window_has_an_icon() {
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png"));
    assert_eq!(icon.unwrap().width, 256);
}

#[test]
fn restarting_for_an_update_asks_about_unsaved_work() {
    let mut h = Harness::new();
    h.app.updates = updates::Updates::found(crate::update::tests::release([99, 0, 0]));
    h.note(pos2(300.0, 200.0), "Unsaved");
    h.frame(vec![]);
    let ctx = h.ctx.clone();
    h.app.try_leave(&ctx, Leave::Restart);
    assert!(h.app.confirm == Some(Leave::Restart) && !h.app.quitting);
    // What was found stays known on another board.
    h.app.replace_board(Board::default(), None);
    h.frame(vec![]);
    h.app.try_leave(&ctx, Leave::Restart);
    assert!(h.app.quitting);
}

#[test]
fn either_lamp_can_be_grabbed_by_its_head() {
    let mut h = Harness::new();
    for above in [true, false] {
        h.app.board.lamp = Some(Lamp {
            pos: h.app.view.to_world(pos2(600.0, 400.0)),
            color: Color32::WHITE,
            shadows: 1.0,
            above,
            hidden: false,
        });
        let before = h.app.board.lamp.unwrap().pos;
        h.drag(pos2(605.0, 402.0), pos2(705.0, 452.0));
        let moved = h.app.board.lamp.unwrap().pos - before;
        assert!((moved - vec2(100.0, 50.0)).length() < 1.0, "{moved:?}");
        assert!(h.app.lamp_at(pos2(300.0, 200.0)).is_none());
        // Hidden, it is not in the way of what is under it.
        assert!(h.app.lamp_at(pos2(705.0, 452.0)).is_some());
        h.app.board.lamp.as_mut().unwrap().hidden = true;
        assert!(h.app.lamp_at(pos2(705.0, 452.0)).is_none());
    }
}

#[test]
fn every_tool_has_a_key() {
    let mut h = Harness::new();
    for (key, tool) in [
        (Key::M, Tool::Area),
        (Key::B, Tool::Pen),
        (Key::T, Tool::Text),
        (Key::E, Tool::Eraser),
        (Key::K, Tool::Stamp),
        (Key::I, Tool::Dropper),
        (Key::V, Tool::Select),
    ] {
        h.key(key, Modifiers::NONE);
        assert!(h.app.tool == tool, "{key:?}");
    }
    h.key(Key::F1, Modifiers::NONE);
    assert!(h.app.show_keys.is_some());
    // Keys do nothing to the board behind the list.
    h.key(Key::B, Modifiers::NONE);
    assert!(h.app.tool == Tool::Select);
    h.key(Key::F1, Modifiers::NONE);
    assert!(h.app.show_keys.is_none());
    h.key(Key::F1, Modifiers::NONE);
    h.key(Key::Escape, Modifiers::NONE);
    assert!(h.app.show_keys.is_none());
}

#[test]
fn notes_can_be_transparent() {
    let mut h = Harness::new();
    let id = h.note(pos2(400.0, 300.0), "On the board");
    h.app.select_only(id);
    h.frame(vec![]);
    h.frame(vec![]);
    assert_eq!(h.app.ink_of(&h.app.board.cards[0]), INK);
    press(&mut h, "Notes");
    h.frame(vec![]);
    h.frame(vec![]);
    press(&mut h, "Transparent");
    let note = h.app.board.cards[0].clone();
    assert!(note.clear);
    // Readable on dark paper, on the dark board, and on a light one.
    let mut dark = note.clone();
    dark.clear = false;
    dark.content = Content::Note {
        color: Color32::from_rgb(30, 40, 90),
    };
    assert_eq!(h.app.ink_of(&dark), CHALK);
    assert_eq!(h.app.ink_of(&note), CHALK);
    h.app.board.color = Color32::WHITE;
    assert_eq!(h.app.ink_of(&note), INK);
}

/// Clicks the button or menu entry with this on it.
fn press(h: &mut Harness, name: &str) {
    let mut found = None;
    for shape in &h.shapes {
        if let Shape::Text(text) = &shape.shape
            && text.galley.text().contains(name)
        {
            found = Some(text.visual_bounding_rect().center());
        }
    }
    h.single_click(found.unwrap_or_else(|| panic!("no {name}")));
}

#[test]
fn keys_can_be_changed() {
    let mut h = Harness::new();
    let open = |h: &mut Harness| {
        h.key(Key::F1, Modifiers::NONE);
        h.frame(vec![]);
    };
    open(&mut h);
    press_exactly(&mut h, "B");
    // Keys that are always the same are refused, and Esc only stops the waiting.
    h.key(Key::S, Modifiers::COMMAND);
    h.key(Key::Escape, Modifiers::NONE);
    assert!(h.app.show_keys.is_some());
    assert_eq!(h.app.keys.name(Action::Pen), "B");
    // The eraser had this one, so they swap.
    press_exactly(&mut h, "B");
    h.key(Key::E, Modifiers::NONE);
    h.key(Key::Escape, Modifiers::NONE);
    assert!(h.app.show_keys.is_none());
    h.key(Key::E, Modifiers::NONE);
    assert!(h.app.tool == Tool::Pen);
    h.key(Key::B, Modifiers::NONE);
    assert!(h.app.tool == Tool::Eraser);
    // They stay for the next board, and with other keys held down.
    h.app.replace_board(Board::default(), None);
    open(&mut h);
    press_exactly(&mut h, "E");
    h.key(Key::P, Modifiers::ALT);
    h.key(Key::Escape, Modifiers::NONE);
    h.key(Key::P, Modifiers::NONE);
    assert!(h.app.tool == Tool::Select);
    h.key(Key::P, Modifiers::ALT);
    assert!(h.app.tool == Tool::Pen);
    open(&mut h);
    press(&mut h, "Use the usual keys");
    assert_eq!(h.app.keys.name(Action::Pen), "B");
}

/// Clicks the last thing drawn with only this on it.
fn press_exactly(h: &mut Harness, name: &str) {
    let texts = h.shapes.iter().filter_map(|s| match &s.shape {
        Shape::Text(text) if text.galley.text() == name => Some(text),
        _ => None,
    });
    let at = texts.last().map(|t| t.visual_bounding_rect().center());
    h.single_click(at.unwrap_or_else(|| panic!("no {name}")));
}

#[test]
fn stamps_can_have_another_background_or_none() {
    let mut h = Harness::new();
    h.app.tool = Tool::Stamp;
    h.single_click(pos2(400.0, 300.0));
    h.key(Key::Escape, Modifiers::NONE);
    h.app.select_only(1);
    h.frame(vec![]);
    h.frame(vec![]);
    let background = |h: &Harness| match h.app.board.cards[0].content {
        Content::Stamp { background, .. } => background,
        _ => panic!("not a stamp"),
    };
    assert_eq!(background(&h), Some(crate::board::PAPER));
    press(&mut h, "Background");
    h.frame(vec![]);
    h.frame(vec![]);
    press(&mut h, "Transparent");
    assert_eq!(background(&h), None);
    h.key(Key::Z, Modifiers::COMMAND);
    assert_eq!(background(&h), Some(crate::board::PAPER));
}

#[test]
fn strings_connect_and_can_be_deleted() {
    let mut h = Harness::new();
    let a = h.note(pos2(300.0, 200.0), "A");
    let b = h.note(pos2(800.0, 500.0), "B");
    h.drag(h.pin(a), pos2(800.0, 520.0));
    assert_eq!(h.app.board.links.len(), 1);
    assert_eq!(h.app.board.links[0].ends(), (a, b));
    h.settle();
    let middle = h.app.string_on_screen((a, Some(b))).unwrap()[12];
    h.single_click(middle);
    assert!(h.app.selected_link.is_some());
    // Its label can be clicked too, and typing one doesn't trigger shortcuts.
    h.frame(vec![]);
    let field = h
        .ctx
        .read_response(egui::Id::unique("string-label"))
        .unwrap();
    h.single_click(field.rect.center());
    h.frame(vec![Event::Text("blocks".into())]);
    assert_eq!(h.app.board.links[0].label, "blocks");
    h.key(Key::Escape, Modifiers::NONE);
    h.key(Key::Escape, Modifiers::NONE);
    assert!(h.app.selected_link.is_none());
    h.single_click(middle + vec2(0.0, 18.0));
    assert!(h.app.selected_link.is_some());
    h.key(Key::Delete, Modifiers::NONE);
    assert!(h.app.board.links.is_empty());
    assert_eq!(h.app.board.cards.len(), 2);
    // Letting go over empty board makes a new, connected note.
    h.drag(h.pin(a), pos2(300.0, 600.0));
    assert_eq!(h.app.board.cards.len(), 3);
    assert_eq!(h.app.board.links.len(), 1);
}

#[test]
fn clicking_the_board_pushes_strings_without_changing_the_board() {
    let mut h = Harness::new();
    let a = h.note(pos2(300.0, 200.0), "A");
    let b = h.note(pos2(900.0, 200.0), "B");
    h.app.board.link(a, b);
    h.settle();
    let rest = h.app.string_on_screen((a, Some(b))).unwrap()[12];
    let (board, steps) = (h.app.board.clone(), h.app.undo.len());
    h.single_click(rest + vec2(0.0, 60.0));
    h.frame(vec![]);
    let pushed = h.app.string_on_screen((a, Some(b))).unwrap()[12];
    assert!(pushed.y < rest.y - 5.0, "{rest:?} -> {pushed:?}");
    assert_eq!((h.app.board.clone(), h.app.undo.len()), (board, steps));
}

#[test]
fn branch_shortcut_and_moving_a_branch() {
    let mut h = Harness::new();
    let a = h.note(pos2(400.0, 200.0), "Root");
    h.single_click(pos2(400.0, 200.0));
    h.key(Key::G, Modifiers::NONE);
    h.key(Key::Escape, Modifiers::NONE);
    let child = h.app.board.links[0].to;
    let before = h.app.board.card(child).unwrap().pos;
    h.modifiers = Modifiers::COMMAND;
    h.drag(pos2(400.0, 200.0), pos2(450.0, 200.0));
    h.modifiers = Modifiers::NONE;
    let moved = h.app.board.card(child).unwrap().pos - before;
    assert!((moved - vec2(50.0, 0.0)).length() < 0.1, "{moved:?}");
    h.app.board.card_mut(a).unwrap().collapsed = true;
    h.frame(vec![]);
    assert_eq!(h.app.board.hidden(), HashSet::from([child]));
}

#[test]
fn shortcut_letters_stay_out_of_new_notes() {
    let mut h = Harness::new();
    let key = Event::Key {
        key: Key::N,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    h.frame(vec![key, Event::Text("n".into())]);
    h.frame(vec![]);
    h.frame(vec![Event::Text("n".into())]);
    assert_eq!(h.app.board.cards.len(), 1);
    assert_eq!(h.app.board.cards[0].text, "n");
}

#[test]
fn paste_images_and_text() {
    let mut h = Harness::new();
    let img = egui::ColorImage::filled([40, 20], Color32::RED);
    h.frame(vec![Event::PasteImage(Arc::new(img))]);
    assert!(matches!(h.app.board.cards[0].content, Content::Image(_)));
    let size = h.app.board.cards[0].size;
    assert_eq!(size, vec2(276.0, 170.0));
    h.frame(vec![Event::Paste("A long clue. ".repeat(60))]);
    assert_eq!(h.app.board.cards.len(), 2);
    assert!(h.app.board.cards[1].size.y > 300.0);
}

#[test]
fn images_attach_to_the_selected_note_and_open_large() {
    let mut h = Harness::new();
    let paste = || {
        let img = egui::ColorImage::filled([40, 20], Color32::RED);
        vec![Event::PasteImage(Arc::new(img))]
    };
    let id = h.note(pos2(400.0, 300.0), "Clue");
    h.single_click(pos2(400.0, 300.0));
    for _ in 0..4 {
        h.frame(paste());
    }
    let card = h.app.board.card(id).unwrap().clone();
    assert_eq!((h.app.board.cards.len(), card.attachments.len()), (1, 4));
    let boxes = thumbs(&card);
    assert!(boxes.iter().all(|r| card.rect().contains_rect(*r)));
    assert!(boxes.iter().all(|r| r.min.y >= text_rect(&card).max.y));

    let last = h.app.view.to_screen(boxes[3].center());
    h.single_click(last);
    assert_eq!(h.app.viewer, Some((id, Some(3))));
    h.key(Key::ArrowRight, Modifiers::NONE);
    assert_eq!(h.app.viewer, Some((id, Some(0))));
    h.key(Key::Escape, Modifiers::NONE);
    assert_eq!(h.app.viewer, None);

    // With nothing selected, images go on the board as before.
    h.key(Key::Escape, Modifiers::NONE);
    h.frame(paste());
    assert_eq!(h.app.board.cards.len(), 2);
}

#[test]
fn lamp_switches_on_moves_and_undoes() {
    let mut h = Harness::new();
    h.key(Key::L, Modifiers::NONE);
    let lamp = h.app.board.lamp.unwrap().pos;
    let from = h.app.view.to_screen(lamp);
    h.drag(from, from + vec2(120.0, 200.0));
    let moved = h.app.board.lamp.unwrap().pos - lamp;
    assert!((moved - vec2(120.0, 200.0)).length() < 0.1, "{moved:?}");
    h.key(Key::Z, Modifiers::COMMAND);
    assert_eq!(h.app.board.lamp.unwrap().pos, lamp);
    h.key(Key::L, Modifiers::NONE);
    assert_eq!(h.app.board.lamp, None);
    assert!(h.app.board.cards.is_empty());
}

#[test]
fn colour_wheel_picks_by_dragging_and_remembers_hue() {
    let ctx = egui::Context::default();
    let mut color = Color32::from_rgb(200, 200, 200);
    let mut time = 0.0;
    let mut frame = |color: &mut Color32, events: Vec<Event>| {
        time += 0.1;
        let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 400.0)));
        let input = RawInput {
            screen_rect,
            time: Some(time),
            events,
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| {
            color_wheel::show(ui, color, &[]);
        });
        output.textures_delta.clear();
    };
    let button = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    frame(&mut color, vec![]);
    // Straight right of the middle of the wheel is pure red.
    let red = pos2(198.0, 100.0);
    frame(&mut color, vec![Event::PointerMoved(red)]);
    frame(&mut color, vec![button(red, true)]);
    frame(&mut color, vec![button(red, false)]);
    assert!(
        color.r() == 200 && color.g() < 5 && color.b() < 5,
        "{color:?}"
    );
    // Turned down to black and up again, it is still red.
    for x in [2.0, 198.0] {
        let p = pos2(x, 221.0);
        frame(&mut color, vec![Event::PointerMoved(p)]);
        frame(&mut color, vec![button(p, true)]);
        frame(&mut color, vec![button(p, false)]);
        if x < 10.0 {
            assert_eq!(color, Color32::BLACK);
        }
    }
    assert!(
        color.r() == 255 && color.g() < 5 && color.b() < 5,
        "{color:?}"
    );
}

#[test]
fn notes_and_drawings_move_together() {
    let mut h = Harness::new();
    let near = h.note(pos2(400.0, 300.0), "Near");
    let far = h.note(pos2(900.0, 300.0), "Far");
    h.key(Key::B, Modifiers::NONE);
    h.drag(pos2(300.0, 460.0), pos2(500.0, 460.0));
    h.key(Key::M, Modifiers::NONE);
    h.drag(pos2(250.0, 190.0), pos2(560.0, 520.0));
    assert_eq!(h.app.selection, HashSet::from([near]));
    assert_eq!(h.app.ink_selection.len(), 1);

    let note = |h: &Harness, id| h.app.board.card(id).unwrap().pos;
    let (before, other, line) = (note(&h, near), note(&h, far), h.app.board.ink[0].bounds.min);
    // Picking up the gap between them works too.
    h.drag(pos2(400.0, 425.0), pos2(430.0, 445.0));
    let by = vec2(30.0, 20.0);
    assert!((note(&h, near) - before - by).length() < 0.1);
    assert!((h.app.board.ink[0].bounds.min - line - by).length() < 0.1);
    assert_eq!(note(&h, far), other);
    h.key(Key::Z, Modifiers::COMMAND);
    assert_eq!(
        (note(&h, near), h.app.board.ink[0].bounds.min),
        (before, line)
    );

    // The ordinary tool can pick up a drawing by its line, and delete it.
    h.key(Key::V, Modifiers::NONE);
    h.drag(pos2(400.0, 460.0), pos2(400.0, 500.0));
    assert!((h.app.board.ink[0].bounds.min.y - line.y - 40.0).abs() < 0.1);
    h.key(Key::Delete, Modifiers::NONE);
    assert!(h.app.board.ink.is_empty() && h.app.board.cards.len() == 2);
}

#[test]
fn duck_squashes_while_held_and_bounces_back() {
    let mut h = Harness::new();
    h.key(Key::Q, Modifiers::NONE);
    assert!(h.app.board.duck.is_some());
    // Its usual spot is outside this small window.
    h.app.view.pan.y += 200.0;
    let area = h.app.board.area;
    let duck = surface::perch(area, pos2(100.0, area.min.y));
    assert!(duck.y < area.min.y);
    h.app.board.duck.as_mut().unwrap().pos = duck;
    h.frame(vec![]);
    let p = h.app.view.to_screen(duck);
    h.frame(vec![Event::PointerMoved(p)]);
    h.frame(vec![h.button(p, true)]);
    for _ in 0..10 {
        h.frame(vec![]);
    }
    assert!(h.app.squeeze.amount > 0.9 && h.app.squeaked.is_some());
    h.frame(vec![h.button(p, false)]);
    let mut lowest = 0.0f32;
    for _ in 0..100 {
        h.frame(vec![]);
        lowest = lowest.min(h.app.squeeze.amount);
    }
    assert!(lowest < -0.05, "it should overshoot: {lowest}");
    assert_eq!(h.app.squeeze.amount, 0.0);
    // Squeezing changed nothing on the board.
    assert_eq!(h.app.duck(), Some(duck));

    // Close to the edge it slides along it, and goes along when the edge moves.
    h.drag(p, p + vec2(-200.0, 15.0));
    let moved = h.app.duck().unwrap() - duck;
    assert!((moved - vec2(-200.0, 0.0)).length() < 0.1, "{moved:?}");
    h.app.board.area.min.y -= 50.0;
    assert_eq!(h.app.duck().unwrap().y, duck.y - 50.0);
    h.app.board.area = area;
    h.key(Key::Z, Modifiers::COMMAND);
    assert_eq!(h.app.duck(), Some(duck));

    // Further away it stays where it is put.
    h.drag(p, p + vec2(-150.0, 200.0));
    let moved = h.app.duck().unwrap() - duck;
    assert!((moved - vec2(-150.0, 200.0)).length() < 0.1, "{moved:?}");
    h.key(Key::Z, Modifiers::COMMAND);
    assert_eq!(h.app.duck(), Some(duck));
}

#[test]
fn right_drag_turns_the_duck_and_nothing_else() {
    let mut h = Harness::new();
    h.key(Key::Q, Modifiers::NONE);
    let duck = h.app.board.duck.as_mut().unwrap();
    (duck.pos, duck.perched) = (pos2(100.0, 100.0), false);
    h.frame(vec![]);
    let (view, p) = (h.app.view, h.app.view.to_screen(pos2(100.0, 100.0)));
    let button = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Secondary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    let to = p + vec2(100.0, -50.0);
    h.frame(vec![Event::PointerMoved(p)]);
    h.frame(vec![button(p, true)]);
    h.frame(vec![Event::PointerMoved(to)]);
    h.frame(vec![button(to, false)]);
    h.frame(vec![]);
    let duck = h.app.board.duck.unwrap();
    assert!((duck.pose.turn - 1.2).abs() < 0.01 && (duck.pose.tip + 0.6).abs() < 0.01);
    assert_eq!(duck.pos, pos2(100.0, 100.0));
    assert!(h.app.view == view && h.app.squeeze.amount == 0.0);
    h.key(Key::Z, Modifiers::COMMAND);
    assert_eq!(h.app.board.duck.unwrap().pose, Default::default());
}

#[test]
fn duck_dozes_off_when_left_alone_and_wakes_when_touched() {
    let mut h = Harness::new();
    h.key(Key::Q, Modifiers::NONE);
    let duck = h.app.board.duck.as_mut().unwrap();
    (duck.pos, duck.perched) = (pos2(100.0, 100.0), false);
    let p = h.app.view.to_screen(pos2(100.0, 100.0));
    h.single_click(p);
    let board = h.app.board.clone();
    h.time += 20.0;
    h.frame(vec![]);
    assert_eq!(h.app.sleep, 0.0);
    h.time += 15.0;
    h.settle();
    assert_eq!(h.app.sleep, 1.0);
    h.frame(vec![h.button(p, true)]);
    for _ in 0..20 {
        h.frame(vec![]);
    }
    h.frame(vec![h.button(p, false)]);
    assert_eq!(h.app.sleep, 0.0);
    // None of that is a change to the board.
    assert_eq!(h.app.board, board);
}

#[test]
fn zoom_keeps_the_point_under_the_cursor() {
    let mut view = View {
        pan: vec2(30.0, -20.0),
        zoom: 1.0,
    };
    let at = pos2(333.0, 222.0);
    let world = view.to_world(at);
    view.zoom_at(at, 2.5);
    assert!(view.to_screen(world).distance(at) < 0.01);
}

#[test]
fn pen_draws_and_eraser_rubs_out() {
    let mut h = Harness::new();
    h.key(Key::B, Modifiers::NONE);
    h.drag(pos2(300.0, 300.0), pos2(500.0, 300.0));
    h.single_click(pos2(600.0, 400.0));
    assert_eq!(h.app.board.ink.len(), 2);
    assert!(h.app.board.cards.is_empty());
    let width = h.app.board.ink[0].bounds.width();
    assert!((width - 204.0).abs() < 0.1, "{width}");
    h.key(Key::E, Modifiers::NONE);
    h.drag(pos2(400.0, 250.0), pos2(400.0, 350.0));
    assert_eq!(h.app.board.ink.len(), 3);
    h.key(Key::Z, Modifiers::COMMAND);
    assert_eq!(h.app.board.ink.len(), 2);
    h.key(Key::Escape, Modifiers::NONE);
    assert!(h.app.tool == Tool::Select);
}

#[test]
fn tray_markers_and_eraser_can_be_picked_up() {
    let mut h = Harness::new();
    h.app.board.material = Material::Smooth;
    h.app.view.pan.y -= 200.0; // Bring the tray into view.
    h.frame(vec![]);
    let items = surface::tray_items(h.app.board.area, Material::Smooth);
    let at = |h: &Harness, i: usize| h.app.view.to_screen(items[i].0.center());
    h.single_click(at(&h, 2));
    assert!(h.app.tool == Tool::Pen && h.app.pen_color() == items[2].1.unwrap());
    h.single_click(at(&h, 1));
    assert!(h.app.pen_color() == items[1].1.unwrap());
    h.single_click(at(&h, 4));
    assert!(h.app.tool == Tool::Eraser);
    assert!(h.app.board.ink.is_empty() && h.app.board.cards.is_empty());
}

#[test]
fn text_boxes_keep_text_and_vanish_when_empty() {
    let mut h = Harness::new();
    h.key(Key::T, Modifiers::NONE);
    h.single_click(pos2(400.0, 300.0));
    h.frame(vec![]);
    h.frame(vec![Event::Text("Motive?".into())]);
    h.key(Key::Escape, Modifiers::NONE);
    assert_eq!(h.app.board.cards[0].text, "Motive?");
    assert!(matches!(h.app.board.cards[0].content, Content::Text { .. }));
    let steps = h.app.undo.len();
    h.key(Key::T, Modifiers::NONE);
    h.single_click(pos2(400.0, 500.0));
    h.frame(vec![]);
    assert_eq!(h.app.board.cards.len(), 2);
    h.key(Key::Escape, Modifiers::NONE);
    assert_eq!((h.app.board.cards.len(), h.app.undo.len()), (1, steps));
}

#[test]
fn board_expands_by_its_frame_and_by_itself() {
    let mut h = Harness::new();
    h.app.board.area = Rect::from_center_size(Pos2::ZERO, vec2(800.0, 500.0));
    h.frame(vec![]);
    let edge = h.app.view.to_screen(pos2(410.0, 0.0));
    h.drag(edge, edge + vec2(100.0, 0.0));
    assert!(
        (h.app.board.area.max.x - 500.0).abs() < 0.1,
        "{:?}",
        h.app.board.area
    );
    assert_eq!(h.app.board.area.min.x, -400.0);
    let center = h.app.view.to_screen(Pos2::ZERO);
    h.note(center, "Far");
    h.drag(center, center + vec2(-500.0, 0.0));
    let card = h.app.board.cards[0].rect();
    assert!(card.min.x < -400.0 && h.app.board.area.contains_rect(card));
    // It can't be made smaller than what is on it.
    let edge = h
        .app
        .view
        .to_screen(pos2(h.app.board.area.min.x - 10.0, 0.0));
    h.drag(edge, edge + vec2(400.0, 0.0));
    assert!(h.app.board.area.contains_rect(card));
}

#[test]
fn new_board_asks_before_discarding() {
    let mut h = Harness::new();
    h.note(pos2(400.0, 300.0), "x");
    h.key(Key::N, Modifiers::COMMAND);
    assert!(h.app.confirm == Some(Leave::New));
    assert_eq!(h.app.board.cards.len(), 1);
    h.key(Key::Escape, Modifiers::NONE);
    assert!(h.app.confirm.is_none());
}

#[test]
fn checklists_are_typed_ticked_and_counted() {
    let mut h = Harness::new();
    let at = pos2(400.0, 300.0);
    let id = h.note(at, "Shopping");
    h.single_click(at);
    h.key(Key::C, Modifiers::NONE);
    h.frame(vec![Event::Text("Cork".into())]);
    // Enter carries the list on, and a second one ends it.
    h.key(Key::Enter, Modifiers::NONE);
    h.frame(vec![Event::Text("Pins".into())]);
    h.key(Key::Enter, Modifiers::NONE);
    h.key(Key::Enter, Modifiers::NONE);
    h.key(Key::Escape, Modifiers::NONE);
    let text = |h: &Harness| h.app.board.card(id).unwrap().text.clone();
    assert_eq!(text(&h).trim_end(), "Shopping\n[ ] Cork\n[ ] Pins");

    let find = |h: &Harness, wanted: notes::Spot| {
        let rect = h
            .app
            .view
            .rect(h.app.board.card(id).unwrap().rect().expand(20.0));
        let points = (0..200 * 200).map(|i| vec2((i % 200) as f32, (i / 200) as f32) / 200.0);
        let mut points = points.map(|part| rect.min + part * rect.size());
        let hidden = HashSet::new();
        points.find(|p| h.app.spot_at(&h.ctx, *p, &hidden) == Some((id, wanted.clone())))
    };
    let tick = find(&h, notes::Spot::Tick(2)).unwrap() + vec2(3.0, 3.0);
    h.single_click(tick);
    assert_eq!(text(&h).trim_end(), "Shopping\n[ ] Cork\n[x] Pins");
    // Ticking quickly twice unticks it rather than opening the editor.
    h.single_click(tick);
    h.click(tick);
    assert!(h.app.editing.is_none());
    assert!(text(&h).contains("[x] Pins"));
    h.key(Key::Z, Modifiers::COMMAND);
    assert!(text(&h).contains("[ ] Pins"));

    // The flag steps through the statuses.
    assert_eq!(find(&h, notes::Spot::Flag), None);
    h.key(Key::S, Modifiers::NONE);
    let status = |h: &Harness| h.app.board.card(id).unwrap().status;
    assert_eq!(status(&h), Some(planning::Status::Todo));
    let flag = find(&h, notes::Spot::Flag).unwrap() + vec2(2.0, 2.0);
    h.single_click(flag);
    assert_eq!(status(&h), Some(planning::Status::Doing));
    h.single_click(flag);
    assert_eq!(status(&h), Some(planning::Status::Done));
}

#[test]
fn notes_link_to_files_and_grow_to_fit() {
    let mut h = Harness::new();
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("plan.pdf");
    std::fs::write(&file, "").unwrap();
    let id = h.note(pos2(400.0, 300.0), &"many words ".repeat(12));
    let height = h.app.board.card(id).unwrap().size.y;
    h.single_click(pos2(400.0, 300.0));
    // Copied in a file manager, then pasted.
    let copied = format!("file://{}", file.display());
    if cfg!(unix) {
        h.frame(vec![Event::Paste(copied)]);
    } else {
        h.app
            .receive_files(&h.ctx.clone(), std::slice::from_ref(&file), Pos2::ZERO);
    }
    let card = h.app.board.card(id).unwrap();
    assert_eq!(card.targets, [file.display().to_string()]);
    assert!(card.size.y >= height);
    assert!(text_rect(card).height() > 0.0);
    // Without a selected note, the file gets a note of its own.
    h.key(Key::Escape, Modifiers::NONE);
    h.app.receive_files(&h.ctx.clone(), &[file], Pos2::ZERO);
    assert_eq!(h.app.board.cards.len(), 2);
    assert_eq!(h.app.board.cards[1].targets.len(), 1);
}

#[test]
fn groups_are_copied_with_their_strings_and_drawings() {
    let mut h = Harness::new();
    let a = h.note(pos2(300.0, 200.0), "A");
    let b = h.note(pos2(550.0, 200.0), "B");
    let other = h.note(pos2(800.0, 200.0), "Other");
    h.app.board.link(a, b);
    h.app.board.link(b, other);
    let world = |h: &Harness, p| h.app.view.to_world(p);
    let line = vec![world(&h, pos2(250.0, 330.0)), world(&h, pos2(350.0, 330.0))];
    h.app.board.ink.push(Ink::new(line, INK, 4.0));
    h.frame(vec![]);
    h.app.selection = HashSet::from([a, b]);
    h.app.ink_selection = BTreeSet::from([0]);

    h.frame(vec![Event::Copy]);
    let copied = h.app.clip_text().to_owned();
    assert_eq!(copied, "A\n\nB");
    let to = pos2(600.0, 550.0);
    h.frame(vec![Event::PointerMoved(to)]);
    h.frame(vec![Event::Paste(copied.replace('\n', "\r\n"))]);
    h.frame(vec![]);
    let board = &h.app.board;
    assert_eq!(
        (board.cards.len(), board.links.len(), board.ink.len()),
        (5, 3, 2)
    );
    let bounds = h.app.selection_bounds().unwrap();
    assert!((bounds.center() - world(&h, to)).length() < 1.0);
    let link = board.links.last().unwrap();
    assert!(h.app.selection.contains(&link.from) && h.app.selection.contains(&link.to));

    // One undo step, and the originals never moved.
    h.key(Key::Z, Modifiers::COMMAND);
    assert_eq!(h.app.board.cards.len(), 3);
    h.app.select_only(other);
    h.key(Key::D, Modifiers::COMMAND);
    assert_eq!(h.app.board.cards.len(), 4);
    assert_eq!(h.app.board.cards[3].text, "Other");
    // Text copied somewhere else still becomes a note.
    h.frame(vec![Event::Paste("From a browser".into())]);
    assert_eq!(h.app.board.cards.last().unwrap().text, "From a browser");
    h.app.selection = HashSet::from([a, b]);
    h.frame(vec![Event::Cut]);
    assert!(h.app.board.card(a).is_none() && h.app.board.card(b).is_none());
}

#[test]
fn search_flies_to_matches_even_in_folded_branches() {
    let mut h = Harness::new();
    let a = h.note(pos2(300.0, 200.0), "Budget");
    let b = h.note(pos2(800.0, 500.0), "Next year's BUDGET");
    h.app.board.link(a, b);
    h.app.board.card_mut(a).unwrap().collapsed = true;
    h.frame(vec![]);
    h.key(Key::F, Modifiers::COMMAND);
    h.frame(vec![Event::Text("budget".into())]);
    for _ in 0..15 {
        h.frame(vec![]);
    }
    let centered = |h: &Harness, id| {
        let at = h
            .app
            .view
            .to_screen(h.app.board.card(id).unwrap().rect().center());
        assert!((at - h.app.canvas.center()).length() < 1.0, "{at:?}");
    };
    centered(&h, a);
    assert_eq!(h.app.found(), [a, b]);
    // Typing in the search bar mustn't trigger shortcuts like N or B.
    assert_eq!(h.app.board.cards.len(), 2);
    h.key(Key::Enter, Modifiers::NONE);
    for _ in 0..15 {
        h.frame(vec![]);
    }
    assert!(h.app.board.hidden().is_empty());
    centered(&h, b);
    assert_eq!(h.app.single_selection(), Some(b));
    h.key(Key::Escape, Modifiers::NONE);
    assert!(h.app.search.is_none());
}

#[test]
fn areas_carry_what_is_on_them() {
    let mut h = Harness::new();
    let a = h.note(pos2(300.0, 300.0), "In");
    let out = h.note(pos2(900.0, 300.0), "Out");
    h.single_click(pos2(300.0, 300.0));
    h.key(Key::A, Modifiers::NONE);
    h.frame(vec![Event::Text("Suspects".into())]);
    h.key(Key::Escape, Modifiers::NONE);
    let area = h.app.board.cards[0].clone();
    assert!(area.is_area(), "areas stay behind everything else");
    assert_eq!(area.text, "Suspects");
    assert!(
        area.rect()
            .contains_rect(h.app.board.card(a).unwrap().rect())
    );

    // Moving it by its title takes the note along, but not the one outside.
    let pos = |h: &Harness, id| h.app.board.card(id).unwrap().pos;
    let (before, outside) = (pos(&h, a), pos(&h, out));
    let handle = h.app.view.to_screen(area.pos + vec2(150.0, 20.0));
    h.drag(handle, handle + vec2(60.0, 40.0));
    let moved = pos(&h, a) - before;
    assert!((moved - vec2(60.0, 40.0)).length() < 0.1, "{moved:?}");
    assert_eq!(pos(&h, out), outside);
    assert!(h.app.board.cards[0].is_area());

    // The inside is like empty board: a double-click adds a note there.
    let area = h.app.board.cards[0].rect();
    let free = h.app.view.to_screen(area.left_bottom() + vec2(18.0, -18.0));
    let count = h.app.board.cards.len();
    h.note(free, "New");
    assert_eq!(h.app.board.cards.len(), count + 1);

    // Duplicating takes the contents too, deleting leaves them.
    h.app.select_only(h.app.board.cards[0].id);
    let inside = h.app.board.contents(&h.app.board.cards[0]).count();
    h.key(Key::D, Modifiers::COMMAND);
    assert_eq!(h.app.board.cards.len(), count + 2 + inside);
    h.key(Key::Z, Modifiers::COMMAND);
    h.app.select_only(h.app.board.cards[0].id);
    h.key(Key::Delete, Modifiers::NONE);
    assert_eq!(h.app.board.cards.len(), count);
    assert!(h.app.board.card(a).is_some());
}

#[test]
fn stamps_go_where_clicked_and_can_be_reworded_and_resized() {
    let mut h = Harness::new();
    h.app.tool = Tool::Stamp;
    let at = pos2(400.0, 300.0);
    h.single_click(at);
    h.single_click(pos2(700.0, 300.0));
    assert_eq!(h.app.board.cards.len(), 2);
    h.key(Key::Escape, Modifiers::NONE);
    let stamp = |h: &Harness| {
        h.app
            .board
            .cards
            .iter()
            .find(|c| c.id == 1)
            .unwrap()
            .clone()
    };
    let center = h.app.view.to_screen(stamp(&h).rect().center());
    assert!((center - at).length() < 0.1);
    let narrow = stamp(&h).size;

    // The frame grows with the words, around the same middle.
    h.single_click(at);
    h.click(at);
    h.frame(vec![]);
    h.frame(vec![Event::Text(" at last".into())]);
    h.key(Key::Escape, Modifiers::NONE);
    let wide = stamp(&h);
    assert_eq!(wide.text, "SOLVED at last");
    assert!(wide.size.x > narrow.x + 50.0 && wide.size.y == narrow.y);
    let center = h.app.view.to_screen(wide.rect().center());
    assert!((center - at).length() < 0.1);

    h.app.select_only(1);
    let corner = h.app.view.to_screen(stamps::corners(&wide)[2]);
    h.drag(corner, corner + (corner - at));
    let big = stamp(&h);
    assert!(
        (big.size.y / wide.size.y - 2.0).abs() < 0.05,
        "{:?}",
        big.size
    );
    assert!((h.app.view.to_screen(big.rect().center()) - at).length() < 0.1);
}

#[test]
fn the_duck_asks_questions_when_clicked() {
    let mut h = Harness::new();
    h.app.board.duck = Some(Duck {
        pos: h.app.view.to_world(pos2(600.0, 400.0)),
        perched: false,
        pose: Pose::default(),
    });
    let board = h.app.board.clone();
    let duck = pos2(600.0, 400.0);
    assert_eq!(h.app.question(), None);
    h.single_click(duck);
    assert_eq!(h.app.question(), Some("What did you expect to happen?"));
    h.single_click(duck);
    assert_eq!(h.app.question(), Some("And what happened instead?"));
    // Clicking elsewhere puts it away, and dragging the duck doesn't bring it back.
    h.single_click(pos2(200.0, 200.0));
    assert_eq!(h.app.question(), None);
    h.drag(duck, duck + vec2(5.0, 60.0));
    assert_eq!(h.app.question(), None);
    h.single_click(duck + vec2(5.0, 60.0));
    assert!(h.app.question().is_some());
    h.time += 30.0;
    h.frame(vec![]);
    assert_eq!(h.app.question(), None);
    assert_eq!(h.app.board.cards, board.cards);
}

#[test]
fn things_make_sounds_unless_muted() {
    let mut h = Harness::new();
    let a = h.note(pos2(300.0, 200.0), "A");
    assert_eq!(h.app.sounds.played, [Sound::Pin]);
    h.app.sounds.played.clear();
    h.app.tool = Tool::Pen;
    h.drag(pos2(300.0, 500.0), pos2(600.0, 520.0));
    assert!(h.app.sounds.played.contains(&Sound::Pen));
    h.app.tool = Tool::Stamp;
    h.app.sounds.played.clear();
    h.single_click(pos2(800.0, 500.0));
    assert_eq!(h.app.sounds.played, [Sound::Stamp]);
    h.app.tool = Tool::Select;
    h.app.sounds.played.clear();
    h.app.sounds.muted = true;
    h.drag(h.pin(a) + vec2(0.0, 60.0), pos2(500.0, 300.0));
    assert!(h.app.sounds.played.is_empty());
}

/// Writes a board that shows the planning features: `PLAN_BOARD=/some/file.board`
#[test]
#[ignore]
fn write_plan_board() {
    let Ok(path) = std::env::var("PLAN_BOARD") else {
        return;
    };
    let mut h = Harness::new();
    let ctx = h.ctx.clone();
    let day = |days: i64| planning::today() + chrono::TimeDelta::days(days);
    let notes = [
        (
            pos2(250.0, 230.0),
            "Launch event\n[x] Book the room\n[x] Send invitations\n[ ] Order the catering\n[ ] Playlist",
            Some(planning::Status::Doing),
            Some(day(3)),
            0,
        ),
        (
            pos2(520.0, 230.0),
            "Fix the login bug\nhttps://example.com/issues/42",
            Some(planning::Status::Todo),
            Some(day(-3)),
            6,
        ),
        (
            pos2(790.0, 230.0),
            "Logo\n\nPicked the round one.",
            Some(planning::Status::Done),
            Some(day(-5)),
            3,
        ),
        (pos2(250.0, 500.0), "Send the report", None, Some(day(0)), 2),
        (pos2(520.0, 520.0), "Reading list", None, None, 7),
    ];
    let mut ids = vec![];
    for (at, text, status, due, color) in notes {
        let color = NOTE_COLORS[color];
        let at = h.app.view.to_world(at);
        let id = h
            .app
            .add_card(at, NOTE_SIZE, text.into(), Content::Note { color });
        let card = h.app.board.card_mut(id).unwrap();
        (card.status, card.due) = (status, due);
        h.app.fit_text(&ctx, id);
        ids.push(id);
    }
    let targets = [
        "https://www.rust-lang.org/learn",
        "/home/me/Project plan, final version.pdf",
    ];
    h.app
        .add_targets(&ctx, ids[4], targets.map(String::from).to_vec());
    h.app.board.link(ids[0], ids[1]);
    h.app.board.link(ids[1], ids[4]);
    h.app.board.link(ids[1], ids[2]);
    h.app.board.links[0].label = "blocks".into();
    h.app.board.links[2].label = "leads to".into();
    h.app.board.links[2].color = Some(Color32::from_rgb(40, 100, 210));
    h.app.selection = ids[..3].iter().copied().collect();
    h.app.add_area();
    h.app.board.cards[0].text = "Sprint 1".into();
    h.app.board.cards[0].size.y += 70.0;
    let stamps = [
        (
            Symbol::Words,
            "Solved",
            3,
            pos2(800.0, 330.0),
            vec2(170.0, 38.0),
            0.0,
        ),
        (
            Symbol::Words,
            "Confidential",
            0,
            pos2(820.0, 520.0),
            vec2(230.0, 38.0),
            0.0,
        ),
        (
            Symbol::Arrow,
            "",
            0,
            pos2(410.0, 520.0),
            Vec2::splat(72.0),
            0.0,
        ),
        (
            Symbol::Question,
            "",
            5,
            pos2(990.0, 200.0),
            Vec2::splat(44.0),
            0.1,
        ),
        (
            Symbol::Exclamation,
            "",
            1,
            pos2(1070.0, 200.0),
            Vec2::splat(44.0),
            0.0,
        ),
        (
            Symbol::Check,
            "",
            3,
            pos2(990.0, 300.0),
            Vec2::splat(44.0),
            0.0,
        ),
        (
            Symbol::Cross,
            "",
            0,
            pos2(1070.0, 300.0),
            Vec2::splat(44.0),
            0.0,
        ),
    ];
    for (symbol, text, color, at, size, turn) in stamps {
        let color = stamps::COLORS[color];
        let content = Content::Stamp {
            symbol,
            color,
            turn,
            background: (symbol == crate::board::Symbol::Words).then_some(crate::board::PAPER),
        };
        let at = h.app.view.to_world(at);
        let id = h.app.add_card(at, size, text.into(), content);
        h.app.fit_text(&ctx, id);
    }
    h.app.board.save(Path::new(&path)).unwrap();
}

/// Draws the menus and other things that only show while in use: `SHOTS=/some/folder`
#[test]
#[ignore]
fn draw_menus() {
    let Ok(dir) = std::env::var("SHOTS") else {
        return;
    };
    let fresh = || {
        let mut h = Harness::filmed(Some(crate::picture::Camera::new().unwrap()));
        h.ctx.set_theme(egui::Theme::Dark);
        let fonts = egui_system_font_provider::SystemFontProvider::new();
        h.ctx.add_font_provider(Arc::new(fonts));

        let id = h.note(pos2(500.0, 400.0), "Plan the heist");
        h.app.board.duck = Some(Duck {
            pos: h.app.view.to_world(pos2(900.0, 560.0)),
            perched: false,
            pose: Pose::default(),
        });
        h.single_click(pos2(500.0, 430.0));
        (h, id)
    };
    // Finds a toolbar button by the text painted on it.
    for name in [
        "Stamps",
        "Status",
        "Due date",
        "Link",
        crate::icons::EXPORT,
        "Pick colour",
        "Pen",
    ] {
        let (mut h, _) = fresh();
        press(&mut h, name);
        let file = if name.is_ascii() { name } else { "Export" };
        h.shoot(&Path::new(&dir).join(format!("{file}.png")));
    }
    let (mut h, _) = fresh();
    h.app.updates = updates::Updates::found(crate::update::tests::release([99, 0, 0]));
    h.frame(vec![]);
    h.frame(vec![]);
    press(&mut h, "Update to 99.0.0");
    h.shoot(&Path::new(&dir).join("Update.png"));
    let (mut h, _) = fresh();
    h.key(Key::F1, Modifiers::NONE);
    h.frame(vec![]);
    h.frame(vec![]);
    press_exactly(&mut h, "Q");
    h.key(Key::D, Modifiers::COMMAND.plus(Modifiers::SHIFT));
    press_exactly(&mut h, "B");
    h.key(Key::E, Modifiers::NONE);
    h.shoot(&Path::new(&dir).join("Keys.png"));
    press_exactly(&mut h, "K");
    h.shoot(&Path::new(&dir).join("Keys waiting.png"));
    let (mut h, id) = fresh();
    let today = h.app.today;
    let text = "Plan the heist\n[x] Find a van\n[ ] Draw the map\nSee https://example.com";
    for (i, clear) in [(0, true), (1, false)] {
        let at = h.app.view.to_world(pos2(560.0 + 230.0 * i as f32, 300.0));
        let content = Content::Note {
            color: NOTE_COLORS[2 * i],
        };
        let id = h.app.add_card(at, vec2(200.0, 200.0), text.into(), content);
        let card = h.app.board.card_mut(id).unwrap();
        (card.clear, card.due, card.status) = (clear, Some(today), Some(planning::Status::Doing));
        card.targets = vec!["https://example.com/plan".into()];
        let ctx = h.ctx.clone();
        h.app.fit_text(&ctx, id);
    }
    h.app.board.card_mut(id).unwrap().clear = true;
    h.app.board.card_mut(id).unwrap().pos.x -= 200.0;
    h.app.select_only(id);
    h.frame(vec![]);
    h.frame(vec![]);
    h.shoot(&Path::new(&dir).join("Clear notes.png"));
    let (mut h, _) = fresh();
    let dark = [
        Color32::from_rgb(30, 40, 90),
        Color32::from_rgb(120, 30, 40),
    ];
    for (i, color) in NOTE_COLORS.into_iter().chain(dark).enumerate() {
        let at = pos2(
            130.0 + 200.0 * (i % 5) as f32,
            170.0 + 190.0 * (i / 5) as f32,
        );
        let at = h.app.view.to_world(at);
        let text = "Plan the heist\n[x] Find a van\n[ ] Map\nhttps://a.com";
        let content = Content::Note { color };
        h.app.add_card(at, vec2(170.0, 160.0), text.into(), content);
    }
    h.app.clear_selection();
    h.shoot(&Path::new(&dir).join("Colours.png"));
    let (mut h, _) = fresh();
    let white = Color32::from_rgb(245, 243, 236);
    for (i, (color, background)) in [
        (stamps::COLORS[0], Some(crate::board::PAPER)),
        (stamps::COLORS[0], None),
        (stamps::COLORS[3], None),
        (stamps::COLORS[9], None),
        (white, Some(stamps::COLORS[5])),
        (white, None),
        (stamps::COLORS[9], Some(Color32::from_rgb(244, 226, 160))),
    ]
    .into_iter()
    .enumerate()
    {
        for (words, x) in [(true, 160.0), (false, 320.0)] {
            let symbol = match words {
                true => crate::board::Symbol::Words,
                false => crate::board::Symbol::Check,
            };
            let content = Content::Stamp {
                symbol,
                color,
                turn: if words { -0.05 } else { 0.0 },
                background,
            };
            let at = h.app.view.to_world(pos2(x, 130.0 + 75.0 * i as f32));
            let size = if words {
                vec2(120.0, 38.0)
            } else {
                vec2(48.0, 48.0)
            };
            let id = h.app.add_card(at, size, "Approved".into(), content);
            let ctx = h.ctx.clone();
            h.app.fit_text(&ctx, id);
        }
    }
    let content = Content::Stamp {
        symbol: crate::board::Symbol::Words,
        color: stamps::COLORS[0],
        turn: -0.1,
        background: None,
    };
    let at = h.app.view.to_world(pos2(500.0, 430.0));
    let id = h
        .app
        .add_card(at, vec2(120.0, 38.0), "Urgent".into(), content);
    let ctx = h.ctx.clone();
    h.app.fit_text(&ctx, id);
    h.app.select_only(id);
    h.frame(vec![]);
    h.frame(vec![]);
    press(&mut h, "Background");
    h.shoot(&Path::new(&dir).join("Backgrounds.png"));
    for above in [true, false] {
        let (mut h, _) = fresh();
        h.app.lamp_above = above;
        h.app.lamp_hidden = above;
        h.key(Key::L, Modifiers::NONE);
        assert_eq!(h.app.board.lamp.map(|l| l.above), Some(above));
        if above {
            h.frame(vec![]);
            h.frame(vec![]);
            press(&mut h, "Light");
        }
        h.shoot(&Path::new(&dir).join(format!("Lamp {above}.png")));
    }
    let (mut h, id) = fresh();
    h.app.board.card_mut(id).unwrap().status = Some(planning::Status::Doing);
    h.single_click(pos2(900.0, 560.0));
    h.key(Key::F, Modifiers::COMMAND);
    h.frame(vec![Event::Text("heist".into())]);
    for _ in 0..15 {
        h.frame(vec![]);
    }
    h.shoot(&Path::new(&dir).join("Find.png"));
    if let Ok(path) = std::env::var("WRITE_BOARD") {
        for tab in ["Status report", "Document", "Ask an AI"] {
            let (mut h, _) = fresh();
            h.app.open(path.clone().into());
            h.clear_and_wait();
            press(&mut h, "Write");
            for _ in 0..4 {
                h.frame(vec![]);
            }
            press(&mut h, tab);
            h.shoot(&Path::new(&dir).join(format!("Write {tab}.png")));
            if tab == "Ask an AI" {
                let (mut h, _) = fresh();
                h.app.open(path.clone().into());
                let answer = "Here is the order I would take:\n\n\
                    1. Send the report: It is due today and nothing holds it up.\n\
                    2. Finish Launch event: It blocks the late login bug.\n   - Order the catering\n   - Make the playlist\n\
                    3. Fix the login bug: Three days late, so start as soon as the event is ready.\n\
                    4. Set new dates: Several notes have no date at all.\n";
                h.app.show_answer(2, answer);
                h.clear_and_wait();
                h.shoot(&Path::new(&dir).join("Answer.png"));
                press(&mut h, "Add as notes");
                h.clear_and_wait();
                h.shoot(&Path::new(&dir).join("Placed.png"));
            }
            if tab == "Ask an AI" && std::env::var("ASK_CLAUDE").is_ok() {
                press(&mut h, "Ask Claude");
                h.shoot(&Path::new(&dir).join("Asking.png"));
                while h.app.answer().is_none() {
                    std::thread::sleep(Duration::from_millis(200));
                    h.frame(vec![]);
                }
                h.shoot(&Path::new(&dir).join("Answer.png"));
            }
        }
    }
    let (mut h, _) = fresh();
    let other = h.note(pos2(800.0, 300.0), "Getaway car");
    h.app.board.link(1, other);
    h.app.board.links[0].label = "needs".into();
    h.clear_and_wait();
    // The second preset in the picker is orange.
    press(&mut h, "Thread");
    for _ in 0..8 {
        h.frame(vec![]);
    }
    let preset = h.ctx.input(|i| i.pointer.latest_pos()).unwrap() + vec2(30.0, 38.0);
    h.single_click(preset);
    assert!(h.app.board.links[0].color.is_some());
    h.shoot(&Path::new(&dir).join("String.png"));
}

/// Writes a sample board: `SAMPLE_BOARD=/some/file.board cargo test -- --ignored`
#[test]
#[ignore]
fn write_sample_board() {
    let mut h = Harness::new();
    let a = h.note(
        pos2(400.0, 200.0),
        "Whiteboard Planner\n\nWhat are we building?",
    );
    let b = h.note(pos2(200.0, 450.0), "Canvas\nPan, zoom, strings");
    let c = h.note(pos2(500.0, 480.0), "Planning\nStatuses, due dates");
    let pixels = (0..300 * 200)
        .map(|i| Color32::from_rgb((i % 300 * 255 / 300) as u8, (i / 300) as u8, 140))
        .collect();
    let img = egui::ColorImage::new([300, 200], pixels);
    h.app
        .add_image(
            photo::encode_png(&img).unwrap(),
            h.app.view.to_world(pos2(850.0, 300.0)),
        )
        .unwrap();
    let d = h.app.board.cards.last_mut().unwrap();
    d.text = "Evidence #1".into();
    let d = d.id;
    for (from, to) in [(a, b), (a, c), (a, d)] {
        h.app.board.link(from, to);
    }
    h.app.board.card_mut(c).unwrap().content = Content::Note {
        color: NOTE_COLORS[2],
    };
    h.app.board.card_mut(b).unwrap().content = Content::Note {
        color: NOTE_COLORS[7],
    };
    for tint in [
        Color32::from_rgb(230, 120, 60),
        Color32::from_rgb(60, 140, 120),
    ] {
        let img = egui::ColorImage::filled([60, 40], tint);
        h.app
            .attach(&h.ctx.clone(), b, photo::encode_png(&img).unwrap())
            .unwrap();
    }
    h.app.add_text(h.app.view.to_world(pos2(80.0, 90.0)));
    let text = h.app.board.cards.last_mut().unwrap();
    text.text = "Follow the string".into();
    let circle = (0..=60).map(|i| {
        let a = i as f32 / 60.0 * 6.4;
        h.app.view.to_world(pos2(850.0, 300.0)) + vec2(a.cos() * 180.0, a.sin() * 150.0)
    });
    h.app.board.ink.push(Ink::new(
        circle.collect(),
        Color32::from_rgb(40, 100, 210),
        5.0,
    ));
    h.app.board.grow();
    if let Ok(path) = std::env::var("SAMPLE_BOARD") {
        h.app.board.save(Path::new(&path)).unwrap();
    }
}
