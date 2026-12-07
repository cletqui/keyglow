# keyglow

A transparent, click-through key display for Wayland with two modes, made to learn alternative
layouts such as Ergo-L, Bépo, Colemak or Dvorak and to show your keystrokes when you stream or demo:

- **keyboard**: an on-screen keyboard that lights up the keys as you type and follows the real
  keyboard state (Shift, AltGr, dead keys, Caps Lock, layout switching).
- **text**: a row of keycaps showing what you type, with composed text and shortcuts.

One key can cycle off, keyboard, text (`keyglow --cycle`).

- Reads the layout from **xkb**, so any layout xkb knows works with no extra definition.
- Fingers are colored by physical position, the keys you use least stay neutral.
- Static legends show what each key gives with AltGr and with a level-5 dead key (Ergo-L's ★).
- Pure Rust: `smithay-client-toolkit` (wlr-layer-shell), `tiny-skia`, `cosmic-text`, `evdev`.
  `libxkbcommon` is loaded at runtime, no development headers are needed to build.

## Screenshots

Ergo-L at rest, with AltGr held, and after the dead key (★):

![idle](docs/idle.png)
![altgr](docs/altgr.png)
![dead key](docs/dead-key.png)

## Text mode

`keyglow --mode text` (or `mode = "text"` in the config) shows the keys you type as a row of keycaps,
like a streamer's key display, instead of the lit keyboard:

![text mode](docs/text-mode.png)

Typed characters are composed into one text pill (Backspace edits it, Enter or any special key ends
it), shortcuts are drawn as separate caps (`Ctrl` `Shift` `T`), a modifier tapped alone shows up as a
cap, repeats collapse into `⮐ ×3`, and everything slides in and fades out after `timeout_ms`. Keys are
named by what the active layout produces, so dead keys and AltGr work.

    mode = "text"

    [text]
    anchor = "bottom"
    margin = 24
    width = 960
    size = 30.0
    max_keys = 8
    timeout_ms = 2000
    fade_ms = 400
    compose = true          # false: one cap per key
    space = "␣"             # shown for a typed space in composed text, "" or " " to keep it blank
    show = "all"            # "shortcuts": only show key combinations
    depth = true            # false: flat caps
    modifier = "#8ab4ff"
    combo = "#80f294"

    [text.symbols]          # optional, nothing is replaced by default; the key is the default label, in both modes
    "⮐" = "󰌑"
    "⬅" = "󰁮"
    "⇥" = "󰌒"
    Shift = "󰘶"
    Ctrl = "󰘴"
    Alt = "󰘵"
    Super = ""

The lit keyboard is the main block only. Arrow keys are opt-in:

    [arrows]
    style = "inverted-t"    # "none" (default), "inverted-t", or "stacked" (up and down halved, as on a Framework)
    placement = "under"     # "under" (default): in the bottom row, under the right Shift; "side": extra columns
    gap = 0.5               # with "side": key units between the main block and the arrows

`fn_key = true` (top level) adds an Fn cap after the left Ctrl. Most keyboards handle Fn in firmware and never send it, so it only lights up if yours does.

Media and brightness keys only show in text mode, as `Vol+`, `Vol-`, `Mute`, `MicMute`, `Play`, `Stop`, `Next`, `Prev`, `Bright+` and `Bright-`, also restyled through `[text.symbols]`.

Arrow captions are `◀ ▼ ▶ ▲` and can be restyled through `[text.symbols]`.

One key can walk through the three states, off, keyboard, text, off:

    Mod+Alt+K { spawn "keyglow" "--cycle"; }

`--toggle` still starts or stops the mode that is configured, and asking for the other mode while one
is running replaces it.

The text mode shows everything you type, passwords included.

## Requirements

- A Wayland compositor with `wlr-layer-shell` (niri, sway, Hyprland, river, KDE, ...).
- Read access to `/dev/input/event*`, usually the `input` group.
- `libxkbcommon` and a font installed.

## Usage

    keyglow --layout fr --variant ergol
    keyglow --layout us --variant colemak --keyboard ansi
    keyglow --toggle          # stop the running instance, or start one
    keyglow --cycle           # off, keyboard, text, off
    keyglow --mode text       # the keystrokes display

Everything can also live in `~/.config/keyglow/config.toml`, see `examples/config.toml`.
Without `--layout`, xkb falls back to the `XKB_DEFAULT_*` environment variables, then to `us`.
Several groups can be given (`--layout fr,fr --variant ergol,azerty`) and the overlay follows the
group switching options such as `grp:alt_shift_toggle`.

The config file is watched: saving it restarts the overlay in place with the new settings, in the
mode that was running. A file that does not parse is ignored and reported on stderr, the running
overlay stays as it is.

### Screens and fullscreen

`output = "DP-3"` pins the overlay to one output, `output = "focused"` makes it follow the focused
output (niri). The default layer is `top`, which compositors such as niri hide behind fullscreen
windows, so the overlay disappears while you watch a video or game. Use `layer = "overlay"` to keep
it above everything.

### Seeing what is behind

`keyglow --dim` dims the running instance to `dim_opacity` (default `0.12`, `0.0` hides it) and a
second call restores it. Bind it to a key:

    Mod+Alt+D { spawn "keyglow" "--dim"; }

The overlay stays click-through. A hover mode exists (`hover_fade = true`), but Wayland only delivers
pointer events to surfaces that take input, so while it is enabled clicks inside the overlay's
rectangle do not reach the window below. It is off by default.

Only one instance runs at a time. Starting a second one exits with a message, and `--toggle` stops
the running one even if it was started by something else.

### Customizing keys

Any physical key (evdev name, QWERTY position) can be recolored, reassigned to another finger or
given a caption:

    [keys.KEY_CAPSLOCK]
    caption = "Esc"
    color = "#ffb86c"

    [keys.KEY_A]
    finger = "ring"        # pinky, ring, middle, index_left, index_right, none

    [style]
    pinky = "#b3bfff"
    ring = "#b3e6ff"
    middle = "#b3ffc7"
    index_left = "#ffe8b3"
    index_right = "#ffffb3"
    neutral = "#ebebeb"
    home_keys = ["KEY_F", "KEY_J"]

### Layout switching

Under niri, keyglow follows the active keyboard layout through niri's IPC (initial state and every
switch), so the overlay always shows the layout you are really typing on. The `layout`/`variant`
lists must be in the same order as in niri's `xkb` config. On other compositors it tracks the
switch keys it sees itself (`grp:alt_shift_toggle` and similar).

Bind it to a key, for example in niri:

    Mod+Alt+K { spawn "keyglow" "--toggle"; }

### Previewing a state without typing

    keyglow --layout fr --variant ergol --hold KEY_RIGHTALT --snapshot altgr.png
    keyglow --layout fr --variant ergol --tap KEY_O --snapshot dead-key.png
    keyglow --layout fr --variant ergol --scale 2 --snapshot idle@2x.png
    keyglow --mode text --tap KEY_H,KEY_I,KEY_LEFTCTRL+KEY_C --snapshot keys.png

Key names are evdev names, so they are the physical (QWERTY) positions.

## Privacy

The overlay reads every key you press, including passwords. It does not store or send anything,
but do not leave it on while sharing your screen or typing secrets.

## Status

Early. ANSI and ISO boards, keyboards can be plugged in while it runs, idle cost is zero wakeups.
Not yet: split/ortho boards, fractional scaling.

Run `cargo test` for the unit and rendering smoke tests.
