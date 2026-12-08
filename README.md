# Gridline

Gridline is a terminal desktop for Linux, written in Rust with Ratatui. Browse
two directories, edit a text file, and open a shell in the folder you're working
in. You can tile the windows or drag them around inside the same terminal.
The desktop executable is `gridline`.

![Editing layout with a two-pane file manager, an editor, a floating shell, and CPU and memory gauges](screenshots/editing-layout.png)

## Run it

The current target is Linux. You need Rust 1.95 or newer and an interactive
terminal. Start with at least **100 columns by 32 rows** to give the windows room.
The icons use text characters, so no icon font or image protocol is required.

Run Gridline from the repository directory.

```bash
cargo run --release --locked
```

Build both binaries and launch the desktop directly.

```bash
cargo build --release --locked --bins
./target/release/gridline
```

Gridline starts with the Stars background and three unselected desktop icons.
Single-click an icon to select it; double-click to launch it. With no window
focused, arrows or Tab/Shift+Tab select an icon and Enter opens it. Esc or a click
on empty desktop space clears the selection. You can also launch apps from the
**Apps** menu.

Shells use `$SHELL`, falling back to `/bin/sh`. New Files and Terminal windows
use the active Files pane's directory or the focused editor file's directory
when available. Otherwise, they use Gridline's launch directory. **Ctrl+G, Q**
opens the exit confirmation. **Y** confirms and **Esc** cancels. Unsaved editor
changes require explicit confirmation before they are discarded.

## Desktop controls

**Ctrl+G is a prefix:** press and release it, then press the next key. For example,
Ctrl+G followed by F opens Files. Pressing Ctrl+G twice sends a literal Ctrl+G to
the focused app. Ordinary keys such as Ctrl+C still reach your shell.

| After Ctrl+G | Action |
| --- | --- |
| F / T / E | Open Files / Terminal / Text Editor |
| 1 | Commander layout: Files on the left, other windows on the right |
| 2 | Editing layout: Files on the left, Editor and terminals on the right |
| 3 | Dashboard layout: system telemetry above other windows |
| 4 | Floating desktop, the default |
| 5 | Grid layout |
| Tab | Focus the next window, including minimized windows |
| R | Resize the focused window with arrow keys; Enter applies, Esc cancels |
| Z | Maximize or restore the focused window |
| N / W | Minimize / close the focused window |
| P / ? / Q | Open desktop menus / help / exit confirmation |

Click a window to focus it, or click its task in the bottom bar to focus or
restore it. **Window - Minimize all** folds every window away while keeping the
apps running. **Restore all** brings them back.

- Drag a window's top border to move it. **Alt+left-drag** also moves it from
  inside its content, if your terminal forwards the modifier.
- Drag a floating window's sides, bottom, or corners to resize it.
  **Shift+drag** resizes from its top edge.
- Drag a divider between tiled windows to change their proportions.
- Use the title buttons to minimize, maximize/restore, or close a window.

**F10** opens the Files or Editor menu when that app is focused. Terminal
windows pass F10 to the child program. On the desktop or in the dashboard,
F10 opens the desktop menus. **Ctrl+G, P** also opens the desktop menus.
Esc closes a menu or dialog.

## File manager

Each Files window has two independent directory panes. The left starts in
**Icons** view and the right in **Details** view. Details shows size, modification
time in UTC, and Unix permissions as space allows. Hidden files start hidden;
**View - Show hidden files** toggles them for the active pane.

Single-click selects an item. Enter or double-click opens a directory or file.
Ordinary files open in Editor; executables run in a new terminal window.
To type a directory path, click its header or press Ctrl+L. Relative paths
start from that pane's current directory.

| Key | Action in Files |
| --- | --- |
| Tab | Switch panes |
| Backspace | Go to the parent directory |
| Ctrl+1 / Ctrl+2 | Details / Icons view |
| Ctrl+L | Go to a directory |
| Ctrl+N | Create an empty file |
| F2 | Refresh both panes |
| F3 / F4 | Open the focused file in Editor |
| F5 / F6 | Copy / move selected items to the other pane's directory |
| F7 | Create a directory |
| F8 | Delete selected items after confirmation |

Use **Ctrl-click** to toggle individual files and folders, **Shift-click** to
select a range, or **Ctrl+A** to select all visible items. Shift+arrows extends a
range; Esc clears selection. Right-click a selected item to act on the whole
group. Copy, move, and delete include a folder's contents. Deletion is permanent.

Drag an item or selection onto the other pane or a folder. A normal drop offers
**Copy here**, **Move here**, and **Cancel**. Hold Ctrl to request Copy or Shift
to request Move. Operations ask for confirmation, with Cancel selected first.

Copying into the same directory creates names such as `note (copy).txt` and
`note (copy 2).txt`. Moving there leaves the items in place. Existing destinations
are never overwritten. These rules apply to drag and drop, menus, and F5/F6.

Both views support the mouse wheel and draggable scrollbars. Right-click empty
space for folder actions, including New file, New directory, and Open terminal
here. **Go - Floating terminal here** opens a shell above your current layout.

## Text editor

Edit UTF-8 text files up to **2 MiB** with selection, undo/redo, and an internal
clipboard. Larger files open in read-only paged mode.

| Key | Action in Editor |
| --- | --- |
| Ctrl+N / Ctrl+O | New document / open a file |
| Ctrl+S / Ctrl+Shift+S | Save / Save as |
| Ctrl+Z / Ctrl+Y | Undo / redo |
| Ctrl+X / Ctrl+C / Ctrl+V | Cut / copy / paste |
| Ctrl+F / Ctrl+H | Find / replace |
| F3 / Shift+F3 | Next / previous match |

Search is literal and case-sensitive, and wraps at either end. The search panel
has Replace and Replace all actions; an empty replacement deletes matches.
Changes reach disk when you save. Saves preserve existing permissions and CRLF
line endings.

**Open** and **Save As** show the files and folders in the current directory.
Click a row or use the arrow keys to select it. Press Enter or double-click to
open a folder or choose a file. In Save As, type a new filename in the Name field,
or pick an existing file and confirm before replacing it. Tab switches between
the list and the text field. You can also type or paste a full path.

**Read-only paged mode** reads 64 KiB at a time, so you can open a multi-gigabyte
log or jump to its end without loading the whole file.
Use PageUp/PageDown or the wheel to scroll, Home/End to jump, and Left/Right to
pan horizontally. Editing, saving, search, and clipboard actions are disabled in
this mode. Long lines can span fragments or pages, and there is no automatic
follow mode. Invalid UTF-8 or NUL-containing pages report an error.

## Terminals and clipboard

Each terminal window runs its own shell or executable and has up to 5,000 rows
of scrollback. Use Shift+PageUp/PageDown to scroll history. The mouse wheel also
scrolls history when the program isn't capturing mouse input. Hidden terminals
continue processing output, and resizing a window updates the running program's
terminal size.

Drag across terminal text to select it, then right-click and choose **Copy**.
**Ctrl+G, C/V** copies or pastes; middle-click also pastes. When a program requests
mouse input, use **Shift+drag** to select text locally and **Shift+right-click**
to open the clipboard menu, if your terminal forwards those events.

System clipboard access uses `wl-copy`/`wl-paste` on Wayland or `xclip`/`xsel` on
X11. Install one of those helpers to exchange text with other applications.
Without a helper, terminal copy and paste use Gridline's internal clipboard.

## Included clock

`gridline-clock` is a small terminal app for trying executable launches from
Files. After building both binaries, navigate to `target/release` in Files and
open `gridline-clock`. It runs in its own terminal window.

You can also run it directly:

```bash
cargo run --release --locked --bin gridline-clock -- --analog
```

A selects analog mode, D selects digital, and Tab switches between them.
Q, Esc, or Ctrl+C exits. This standalone clock shows **UTC**; the desktop's top
bar shows **local system time**.

## Screenshots

The desktop at startup, with the Stars background and app launchers.

![Desktop launcher with File Manager, Terminal, and Text Editor icons](screenshots/desktop-launcher.png)

Floating windows with `Cargo.toml` open in the editor beside a shell and the
two-pane file manager.

![Floating editor, shell, and file manager on the Gridline desktop](screenshots/floating-windows.png)

## Current scope

Gridline is in early development. Linux is the development and test platform;
macOS and Windows support has not been verified. Real PTY tests cover Bash,
Vim, and less. The embedded terminal advertises `screen-256color`; advanced
keyboard and graphics protocols are not implemented.

Windows and layout settings last for the current session. Saving and restoring
a desktop across launches, detach/reattach, additional themes, and disk/network
widgets remain planned work.

## Development

The project is one Rust crate. `desktop` owns windows and input routing,
`geometry` computes layouts, `ui` draws them, and `files`, `editor`, and `terminal`
own their app state and workers.

The tests use Linux, Bash, Vim, less, and Python 3. The coverage check also needs
`cargo-llvm-cov` and `llvm-tools-preview`. Run these checks from the repository
directory.

```bash
cargo fmt --check
cargo test --locked
cargo check --locked
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo llvm-cov --workspace --all-features --fail-under-lines 88
git diff --check
```

For bug reports, include your terminal emulator, shell, terminal size, and the
steps that reproduce the problem.

## License

[Apache License 2.0](LICENSE).
