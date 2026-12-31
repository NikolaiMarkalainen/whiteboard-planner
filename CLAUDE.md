# Whiteboard Planner

Native Rust pinboard app (egui/eframe). Controls are listed in README.md.

## Reading a user's board

`.board` files are SQLite and can't be read as text. Export one, then read `board.md`
and any images it links to:

```bash
cargo run -- export <file.board> <output folder>
```

To see what the board looks like, export it to a `.png` instead. The same command makes a
`.pdf`. Both need a graphics driver, but no window.

## Code

- `src/board.rs`: cards, strings, and the file format. Bump `FORMAT_VERSION` when the
  tables change, and keep older files loading.
- `src/app.rs`: toolbar, canvas, mouse and keyboard. Undo compares board snapshots, so
  changing `self.board` is enough to get an undo step.
- `src/app/`: parts of the app that stand on their own. `notes.rs` is what notes carry
  (tick boxes, status, due date, links), `clipboard.rs` copies groups, `search.rs` finds
  cards and flies to them, `strings.rs` paints and labels strings, `areas.rs` and
  `stamps.rs` are named areas and stamps (both are kinds of card), `advice.rs` is what the duck
  asks, `dropper.rs` is the eyedropper, `keys.rs` is the keys
  and the window to change them (add every new key there).
- `src/planning.rs`: checklist text, statuses and dates. `src/links.rs`: opening links
  safely; boards can come from strangers.
- `src/color_wheel.rs`: the one colour picker. Use it for anything with a colour.
- `src/icons.rs`: icons on buttons (Phosphor). Use them for every new button.
- `src/duck.rs`: the rubber duck, a smooth 3D model, ray-marched to a texture.
- `src/surface.rs`: board textures, frame, paper, pins, thread and shadows.
- `src/physics.rs`: how strings swing and the duck squashes. Visual only; never saved or undone.
- `src/sound.rs`: sounds generated in code. Tests record them instead of playing them.
- `src/writing.rs`: status report, document and AI questions; `src/app/write.rs` is their panel.
- `src/claude.rs`: "Ask Claude", through the user's Claude Code. Keep it without tools or settings.
- `src/update.rs`: finds, checks and installs new releases; `src/app/updates.rs` is its button.
  It relies on the file names and version tags that `build.yml` makes.
- `src/export.rs`: Markdown export. `src/picture.rs`: PNG and PDF, drawn off screen by a
  second `App`.
- `src/photo.rs`: image decoding, clipboard images, copied file paths.
- `src/app_tests.rs`: drives the real UI with simulated input, without a window.

Run `cargo test` before committing. egui's API changes between releases, so check the
version in `Cargo.lock` rather than relying on memory.
