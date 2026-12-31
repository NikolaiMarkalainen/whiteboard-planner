# Whiteboard Planner

A native desktop pinboard for planning projects: notes and photos on an endless
board, tied together with string. Written in Rust with [egui](https://github.com/emilk/egui).

**[Download the latest version](https://github.com/NikolaiMarkalainen/whiteboard-planner/releases/latest)**
for Windows (`.zip`) or Linux (`.tar.gz`). Unpack it and start `whiteboard-planner`; there
is nothing to install.

```bash
cargo run --release
```

## Controls

| Action | How |
|---|---|
| See and change the keys | `F1`, or "Keys" at the bottom; click a key there and press the new one. The toolbar buttons show theirs too. This table has the usual ones |
| Move around | Scroll, or drag empty board |
| Zoom | Ctrl+scroll or pinch; `F` fits the whole board |
| New note | Double-click empty board, or `N` |
| Edit a note or caption | Double-click it; `Esc` to finish |
| Add images | Drop files, paste with Ctrl+V, or the picture button |
| Attach images to a note | Select the note, then drop, paste or the paperclip |
| Checklist on a note | Select it and press `C`, or start a line with `[ ]`; Enter adds the next box, click a box to tick it |
| Status | `S` steps through to do, doing and done, as does clicking the coloured flag; "Status" in the toolbar can also remove it |
| Due date | "Due date" in the toolbar, with a note selected. Late notes glow red until they are done |
| Link to a web page or file | "Link" in the toolbar, drop any file on the window with the note selected, or just write the address in the note. Click it to open |
| Enlarge an image | Click a thumbnail, or double-click a photo |
| Pick up a colour | `I` or "Pick colour", then click anything on the board: a note, a thread, a drawing or a photo. It goes to what is selected, or else to the pen |
| Colour notes | "Notes" in the toolbar; also sets the colour of new notes. "Transparent" there removes the paper and leaves the text on the board |
| Tie a string | Drag from a card's pin to another card, or to empty board for a new note |
| Write on a string | Click the string, then type in the toolbar; its direction is there too |
| Show what waits for what | Write "blocks" on the string from the first note to the second, or "needs" the other way round. The waiting note is dimmed until the first is done |
| Change the thread colour | "Thread" in the toolbar, for all strings, or only the one you clicked |
| Make the strings swing | Click empty board near them, or move a card |
| Add a branch | Select a card and press `G` |
| Move a whole branch | Ctrl+drag its top card |
| Draw | `B`, then drag; pick colour and width in the toolbar |
| Write on the board | `T`, then click |
| Erase drawings | `E`, then drag |
| Pick up a marker | Click one on the tray (whiteboard and chalkboard) |
| Back to selecting | `V` or `Esc` |
| Board colour and texture | "Board" in the toolbar |
| Light the board with a lamp | `L`, or the lamp in the toolbar; drag its head to move it, and pick its colour, look (a desk lamp, a round shade seen from above, or hidden with only its light left), direction and shadow length under "Light" |
| Rubber duck | `Q` or the bird in the toolbar; click it when you are stuck and it asks you a question, hold the mouse on it to squeeze it, drag it anywhere (it hops onto the top or bottom edge of the frame when close), right-drag to turn it. Left alone, it falls asleep |
| Sounds on or off | The speaker in the toolbar |
| Expand the board | The outward arrows in the toolbar, drag any side of the frame, or just put something past the edge |
| Select several notes and drawings | `M` or "Select area", then drag a box; or Ctrl+click, or Shift+drag |
| Move a selection | Drag anything in it |
| Copy, cut, paste | Ctrl+C, Ctrl+X, Ctrl+V; strings between the copied cards come along |
| Duplicate | Ctrl+D |
| Named area | `A` or "Area", around the selection if there is one; drag its title or edge to move it with everything on it |
| Stamps and stickers | "Stamps" in the toolbar, or `K` for the last one again, then click; select one to turn it or change its colour and background (or make it transparent), double-click to change its words |
| Find a word | Ctrl+F; Enter flies to the next match |
| Delete | Select a card or string, then `Del` |
| Undo / redo | Ctrl+Z / Ctrl+Shift+Z |

Boards are saved as single `.board` files (SQLite) with the original images inside.

## Text from a board

"Write" in the toolbar (or `W`) makes text from the whole board, or only from what is
selected, ready to copy:

- **Status report**: what is late, in progress, to do and done, with open steps and what
  each task is waiting for (strings that say "blocks" or "needs").
- **Document**: all the words in reading order, with named areas as chapters.
- **Ask an AI**: a question with everything on the board under it. Pick a ready-made question
  or write your own, then press "Ask Claude" to get the answer in the panel, or copy it into
  any AI. "Add as notes" turns each point of the answer into a note, tied to the note it is
  about. Pictures and drawings are not included; use "Export", "Text and images" for those.

"Ask Claude" needs [Claude Code](https://claude.com/claude-code), signed in once with
`claude auth login`, and counts towards your own Claude plan. It sends the text on show when
you press the button, and nothing at any other time. Claude can only answer: it gets no
access to your files or to the board itself.

## Sharing a board

The export button (an arrow out of a box) makes a picture (PNG) or a PDF of the whole board, sharp enough to
zoom into. From a terminal:

```bash
cargo run -- export case.board case.png
cargo run -- export case.board case.pdf
```

## Reading a board with Claude

**Export > Text and images** writes a folder with `board.md` (an outline of the branches,
then every card with its text, position and connections) and the images as normal files.
The same works from a terminal, without opening a window:

```bash
cargo run -- export case.board case-export
```

## Updates

The app looks for a new version on GitHub when it starts. If there is one, "Update to ..."
lights up in the bottom right corner: click it, then "Download and install". The download is
checked against the checksum GitHub publishes, and the new version is used from the next
start on, or right away with "Restart now". The version button there can also look for updates at any time,
or stop looking at the start. From a terminal, `whiteboard-planner update` does the same.

Version 0.1.1 and older can't update themselves; download a newer one once.

## Downloads and releases

Every push to `main` is tested and built for Windows and Linux; the results are under
**Actions**, on the run's page. To publish a release, set `version` in `Cargo.toml`,
commit, and push a matching tag:

```bash
git tag v0.2.3 && git push origin v0.2.3
```

The Linux build needs Ubuntu 22.04 or a similarly recent system.

## Credits

The icons on the buttons are from [Phosphor](https://phosphoricons.com), under the
[MIT licence](assets/phosphor-license.txt).
