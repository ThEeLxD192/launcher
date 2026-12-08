# launcher

App launcher for Hyprland: installed apps, open windows and a calculator,
drawn with egui on a layer-shell surface (no window rules needed). It does
not depend on the [bar](https://github.com/ThEeLxD192/bar), so it works
when the bar is down.

- Apps start through `uwsm app`, like the rest of a uwsm session.
- Fuzzy search with [nucleo](https://github.com/helix-editor/nucleo); the
  apps opened most often come first.
- Open windows: picking one focuses it.
- Calculator: type an expression (`2*15%`) and Enter copies the answer.
- One process per opening: it exits when closed (Esc, a click outside,
  after launching something). Running `launcher` again closes the open one,
  so one key opens and closes it.

## Install

It uses [egui-wayland](https://github.com/ThEeLxD192/egui-wayland) by path:
clone it next to this folder.

    cargo build --release
    install -Dm755 target/release/launcher ~/.local/bin/launcher

Bind it in `hyprland.lua`:

```lua
hl.bind(mainMod .. " + R", hl.dsp.exec_cmd("~/.local/bin/launcher"))
```

## Files

- `$XDG_STATE_HOME/launcher/usage.json`: how often each app was opened.
- `$XDG_RUNTIME_DIR/launcher.sock`: the open launcher listens here.

## Command line

    launcher                           open it, or close the open one
    launcher --snapshot file.png [q]   draw it off screen (with query q)

`LAUNCHER_TEST=1` never takes the keyboard, starts with `LAUNCHER_QUERY`
typed in and closes after `LAUNCHER_EXIT_AFTER` ms (default 4000).
`LAUNCHER_TIMING=1` prints how long the first frame took.
