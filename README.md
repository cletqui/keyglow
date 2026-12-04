# keyglow

A transparent, click-through on-screen keyboard for Wayland that lights up the keys as you type and
follows the real keyboard state (Shift, AltGr, dead keys, Caps Lock, layout switching). Made to learn
alternative layouts such as Ergo-L, Bépo, Colemak or Dvorak.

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

## Requirements

- A Wayland compositor with `wlr-layer-shell` (niri, sway, Hyprland, river, KDE, ...).
- Read access to `/dev/input/event*`, usually the `input` group.
- `libxkbcommon` and a font installed.

## Usage

    keyglow --layout fr --variant ergol
    keyglow --layout us --variant colemak --keyboard ansi
    keyglow --toggle          # stop the running instance, or start one

Everything can also live in `~/.config/keyglow/config.toml`, see `examples/config.toml`.
Without `--layout`, xkb falls back to the `XKB_DEFAULT_*` environment variables, then to `us`.
Several groups can be given (`--layout fr,fr --variant ergol,azerty`) and the overlay follows the
group switching options such as `grp:alt_shift_toggle`.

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

Key names are evdev names, so they are the physical (QWERTY) positions.

## Privacy

The overlay reads every key you press, including passwords. It does not store or send anything,
but do not leave it on while sharing your screen or typing secrets.

## Status

Early. ANSI and ISO boards, keyboards can be plugged in while it runs, idle cost is zero wakeups.
Not yet: split/ortho boards, fractional scaling.

Run `cargo test` for the unit and rendering smoke tests.
