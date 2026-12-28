# GPUI spike report (GCA-8)

Question: can GPUI and gpui-kit carry CrossMX Studio on macOS, Windows and
Ubuntu? This spike answers it with one window and measured evidence.

**Verdict: GO, with owner checks still open.** No measured check failed. The
checks marked "not verified" below must be done by the owner on real
machines. A failure there is a limit to publish in the README; it does not
reverse the verdict unless a screen reader cannot read the basic controls at
all (see [Owner checks](#owner-checks)).

## What was built

`spikes/gpui` is its own Cargo project (own `Cargo.lock`), pinned to the same
versions as the root `Cargo.toml`: `gpui-kit =1.1.0` (its default backend is
`gpui =0.3.0`), `tokio =1.55.0`, plus `futures =0.3.34`.

The window ([src/lib.rs](src/lib.rs)) has:

- kit controls: three `Button`s and an `Input` text field;
- a 5,000-row `uniform_list` (virtual: only visible rows are built);
- a file drop zone (`on_drop::<ExternalPaths>`);
- a native file dialog (`cx.prompt_for_paths`);
- a one-shot 800 ms animation (`with_animation`);
- a tokio task that sends three messages through a `futures` channel, which
  `cx.spawn` awaits and writes into the view.

`cargo run --release -- --measure` ([src/main.rs](src/main.rs)) runs a
scripted check and quits: idle frames, a scripted scroll, the animation, and
the tokio round trip. Frame counts come from the gpui `profiler` feature
(`Window::frame_duration_snapshot`) and, as a second count, from the number of
root `render` calls.

Tests:

| Test | What it proves | Platforms |
| --- | --- | --- |
| `tests/accessibility.rs` | roles and names of the button, text field, list and rows | all three, kit test platform |
| `tests/interactions.rs` | drop and dialog results reach the view | all three, gpui test platform |
| `tests/window_image.rs` | a real offscreen image of the window | macOS (Metal), Linux (wgpu) |

CI: [.github/workflows/spike-gpui.yml](../../.github/workflows/spike-gpui.yml)
runs fmt, clippy, the three tests, a release build and `--measure` on
`windows-latest` and `ubuntu-24.04` (X11 under Xvfb, Wayland under
headless Sway, both on Mesa lavapipe). `macos-15` runs only by hand, in
[macos.yml](../../.github/workflows/macos.yml); the `macos-15` results below
are from before that change.

## Results

Sources: **Mac** = the owner's Mac (Apple silicon, 120 Hz display, macOS,
built with Command Line Tools only, so with runtime shaders), run by the agent
on 2026-12-26 with no CI log to show. **CI** = GitHub
Actions "Spike GPUI" runs 51994006139 and 51997613651 on PR #4 (VMs; the
Linux runs use software rendering). Run 1 is 51994006139, run 2 is
51997613651.

| Check | Result | Evidence |
| --- | --- | --- |
| Opens on macOS | **pass** | Mac and CI `macos-15`: `opened: yes`, window image test passes |
| Opens on Windows | **pass (CI VM only)** | CI `windows-latest`: `opened: yes (windows)`, full `--measure` run. Not seen on a real Windows 10/11 desktop |
| Opens on Ubuntu X11 | **pass (Xvfb only)** | CI: `opened: yes (linux X11)` under Xvfb. Not seen on a real Ubuntu desktop |
| Opens on Ubuntu Wayland | **pass (headless Sway only)** | CI: `opened: yes (linux Wayland)` under headless Sway, full `--measure` run. Not seen on GNOME Wayland |
| List scrolls at 60 fps | **pass on macOS and Windows; not verified on Linux GPUs** | see [Scrolling](#scrolling) |
| No repaint while idle | **pass** | 0 frames drawn and 0 renders in every idle window, on every run (Mac, macOS CI, Windows CI, X11 CI, Wayland CI). The text field was not focused; a blinking caret in a focused field was not measured |
| Reduced motion read from the system | **pass on macOS; pass on Windows (one state); likely fails on Ubuntu 24.04 (not verified)** | see [Reduced motion](#reduced-motion) |
| Window image test in Linux CI with Mesa | **pass** | CI `ubuntu-24.04`: `window_image: PASS (1440x1120, 443991 of 1612800 pixels drawn over the background)`; image kept as a workflow artifact |
| Tokio result reaches the window through a channel and `cx.spawn` | **pass** | every `--measure` run: `tokio channel: 3 message(s) reached the window`, sent from thread `tokio-worker` |
| File drop | **app side pass; OS drag not verified** | `interactions` test on all three; a real drag from Finder, Explorer or Files is an owner check |
| File dialog | **app side pass; native dialog not verified** | `interactions` test on all three; opening the real dialog is an owner check |
| Screen readers (VoiceOver, NVDA, Orca) | **not verified** | owner check; see below |

### Scrolling

The scroll is scripted: every frame moves the list offset (3,000 px/s, about
107 rows per second) and requests the next frame. It measures how fast gpui
builds and draws the virtual list. It is not a trackpad test.

| Run | Display | Frames drawn | On time / late | Draw p95 | Draw max |
| --- | --- | --- | --- | --- | --- |
| Mac (release) | 120 Hz | 619 in 5.22 s (118.6 fps) | 619 / 0 | 2.21 ms | 5.46 ms |
| CI `macos-15`, run 1 | 60 Hz | 301 in 5.01 s (60.1 fps) | 301 / 0 | 0.65 ms | 2.43 ms |
| CI `macos-15`, run 2 | 60 Hz | 296 in 5.01 s (59.1 fps) | 294 / 2 | 2.45 ms | 23.63 ms |
| CI `windows-latest`, run 1 | 64 Hz | 299 in 5.01 s (59.6 fps) | 299 / 0 | 0.79 ms | 1.43 ms |
| CI `windows-latest`, run 2 | 64 Hz | 294 in 5.01 s (58.7 fps) | 294 / 0 | 0.80 ms | 1.27 ms |
| CI Ubuntu X11 (Xvfb, lavapipe), run 2 | unknown | 105 in 5.00 s (21 fps) | 105 / 0 | 0.99 ms | 1.04 ms |
| CI Ubuntu Wayland (Sway, lavapipe), run 2 | unknown | 129 in 5.00 s (25.8 fps) | 129 / 0 | 1.01 ms | 1.05 ms |

On the Mac and on Windows every frame met the display's refresh. The second
macOS CI run missed 2 of 296 refreshes, with one 23.6 ms draw, which fits a
shared VM. On Linux the draw itself takes about 1 ms, but software Vulkan
under Xvfb or headless Sway presents only 21 to 26 frames per second, so the
CI number says nothing about a real GPU. Scrolling on a real Ubuntu desktop is
an owner check.

The frame count follows the display's refresh rate, because the scroll asks
for a frame on every refresh. The headroom is in the draw times: a draw p95
of 2.5 ms or less leaves most of the 16.7 ms a 60 Hz frame allows. The run
does not fail on fps, so this is evidence for the report, not a CI gate.

### Reduced motion

gpui never reads the system setting itself (`App::reduce_motion` starts as
`false`). `gpui_kit::init` does, through `gpui-base`
(`gpui-base-1.1.0/src/reduce_motion.rs`): `NSWorkspace
.accessibilityDisplayShouldReduceMotion` on macOS,
`SPI_GETCLIENTAREAANIMATION` on Windows, and the XDG desktop portal
`org.freedesktop.appearance` `reduced-motion` key on Linux. `with_animation`
then draws only the final frame.

- macOS, both states seen: the Mac has reduce motion off, so `--measure`
  read `false` and the animation drew 96 frames; the CI runner has it on, so
  it read `true` and the animation drew 1 frame.
- Windows, one state seen: the CI runner has animations off, so it read
  `true` and the animation drew 1 frame. The "off" state is an owner check.
- Linux: Xvfb and headless Sway have no desktop portal, so the flag stayed
  at its default `false` (the animation drew 18 and 22 frames). Not observed on a desktop, and
  likely to fail on Ubuntu 24.04: the portal's `reduced-motion` key arrived
  in xdg-desktop-portal 1.21.0
  ([release notes](https://github.com/flatpak/xdg-desktop-portal/releases/tag/1.21.0)),
  while Ubuntu 24.04 ships 1.18.4 and xdg-desktop-portal-gnome 46.0
  ([package](https://packages.ubuntu.com/noble/xdg-desktop-portal)), which
  only exposes GNOME's `org.gnome.desktop.interface` `enable-animations`. If
  the owner check confirms it, the app must also read `enable-animations`
  (through the same portal or `gsettings`) on Linux. This is a small
  addition, not a reason for no-go.

### Roles and names in automated tests

They can be asserted today, on all three systems, without a display. Use
`gpui-kit` with its `test-support` feature and `#[gpui_kit::test]`:

```rust
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};

window.render_frame(cx);
assert_eq!(window.find_by_label("Choose files").role(), Some(Role::Button));
assert_eq!(window.find_by_label("Reader name").role(), Some(Role::TextInput));
assert_eq!(window.find_by_label("Book 1").role(), Some(Role::ListItem));
assert_eq!(window.find("name").value(), Some("Desk X4"));
let rows = window.find_all_by_role(Role::ListItem).len();
```

- The values are the AccessKit properties gpui hands the platform (`role`,
  `label`, `value`, `checked`, `focused`, `bounds`), not rendered text.
- Kit controls register themselves. A custom element needs `.id(..)`,
  `.role(..)`, `.aria_label(..)` and `.test_support()`
  (`gpui_kit::TestSupportExt`).
- Labels match exactly and are case-sensitive, so tests that must survive
  translation should query by element id.
- Rows of a virtual list exist only while visible: the test scrolls before it
  queries row 4000.
- These tests read gpui's tree, not the operating system's. They do not prove
  what VoiceOver, NVDA or Orca will say.

### Other limits found

- gpui 0.3 has no headless renderer on Windows, so the window image test
  prints "skipped" there. Windows pixels can only be checked on a real
  desktop.
- gpui 0.3 panics with "Wayland compositor does not provide wl_seat" on a
  compositor without a seat (headless Weston). Desktop compositors always have
  a seat, so CI uses headless Sway instead.

## Owner checks

Build the spike from `spikes/gpui` with `cargo run --release`; on macOS
without Xcode it works as is, because gpui-kit turns on runtime shaders. On
Linux install the packages from the root README first.

1. **Windows 10 or 11 desktop.** Run the spike. It opens, a dropped file
   from Explorer shows in "Dropped …", "Choose files" opens the system dialog
   and the chosen names show under "Dialog". Run `--measure` and note the
   scroll line. Turn "Animation effects" off in Accessibility > Visual
   effects, start the spike again, and check the text says "Reduced motion
   (from the system): on" and "Play animation" no longer animates.
2. **Ubuntu 24.04, GNOME on Wayland and GNOME on Xorg** (choose at the login
   screen). In each session: the window opens, a file dragged from Files
   drops, the dialog opens and returns files, and `--measure` reports the
   scroll fps and PASS for idle and tokio. Turn on GNOME's reduce-animation
   switch (Settings > Accessibility; it sets `gsettings set
   org.gnome.desktop.interface enable-animations false`), start the spike
   again and note whether the line says "Reduced motion (from the system):
   on". "off" confirms the portal limit above.
3. **VoiceOver (macOS).** Cmd-F5 to start it. Move with VO-Right through the
   window: "Choose files, button", the "Reader name" text field (typing is
   echoed), and a list row "Book 1".
4. **NVDA (Windows).** Start NVDA, press Tab to reach "Choose files" and the
   "Reader name" edit field, and use the arrow keys or NVDA+Down in the list
   to hear "Book 1".
5. **Orca (Ubuntu).** Super+Alt+S to start it, then the same three items as
   above with Tab and the arrow keys.

Where a screen reader fails one item, write the limit for the README as: the
screen reader, the item, and what it says instead (for example "Orca reads
list rows as 'panel'"). If a screen reader cannot read the button or the text
field at all, treat the result as no-go and ask the owner before WCA-11,
WCA-13 and WCA-15 (GCA-11, GCA-13, GCA-15) continue.

## Go or no-go

**Go.** Every check that could be observed passed: the window opens on macOS,
Windows and Ubuntu (X11 and Wayland) in CI; scrolling the 5,000-row list keeps
up with 60 Hz and 120 Hz displays on macOS and 60 Hz on Windows; nothing
repaints while idle; reduced motion follows the system on macOS (both states) and Windows (one
state); the window
image test runs in Linux CI on Mesa; and tokio results reach the window
through a channel and `cx.spawn`. The one expected gap, reduced motion on
Ubuntu 24.04, has a small fix in the app. GCA-11, GCA-13 and GCA-15 may
start. The
owner checks above stay open, and a failure in them is handled as described
there.
