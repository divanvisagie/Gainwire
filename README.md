# Gainwire

<img src="docs/icon.png" width="120" align="right" alt="">

A digital guitar amp for Linux. Plug a guitar into your audio interface, pick it at the bottom of
the window, and build the amp from nodes: gain, EQ, filters, waveshapers, a bit crusher, gate,
compressor, delay, tremolo and a mixer, wired together however you like, as many of each as you
want.

Gainwire doesn't model real amps, valves or pedals. An amp is an input, an output and some
controls, so here the controls act on the waveform directly: the Shaper's buttons change the
curve the signal is pushed through (soft, hard, folded, rectified or square) instead of naming a
valve.

![Gainwire](docs/screenshot.png)

**Website and downloads: <https://gainwire.divanv.com>.** An AppImage for each release is on the
[releases page](https://github.com/divanvisagie/Gainwire/releases), or `cargo install gainwire`.

## Using it

- Pick the **Input** (and the channel your guitar is on) and the **Output** in the bar at the
  bottom, then turn the amp on with **Amp Off** at the top right.
- Drag nodes from the palette on the right onto the rig, or right-click the rig.
- Pull a wire from a node's output (right) to another's input (left). Pull a wire off an input to
  move or remove it.
- Turn knobs by dragging up and down; Shift is finer, double-click resets.
- **On** in a node's header bypasses it. Right-click a node to duplicate or delete it.
- The strip above the device bar shows the note you're playing, how many cents off it is, and a
  scope of the input or output. Set A4 there if you tune to something other than 440 Hz; hide it
  under **View → Visualiser**.
- **Audio → Buffer** trades latency for safety: 128 frames at 48 kHz is about 8 ms there and back.

The rig is saved as you go, in `~/.local/share/gainwire/rig.json`.

| Shortcut | Does |
|---|---|
| Delete / Backspace | Delete the selected node |
| Ctrl+Q | Quit |

## Build

Needs Rust and the PipeWire and ALSA development headers (`libpipewire-0.3-dev`,
`libasound2-dev` on Debian and Ubuntu). `make` lists the targets:

```
make run          # run in a scratch config
make test         # the tests
make test-audio   # open the real default devices for a second, output at -60 dB
make check        # tests and clippy
make install      # install for the current user, under ~/.local
make appimage     # build target/appimage/Gainwire-<version>-<arch>.AppImage
make release      # tag, push and publish; CI builds the AppImage and updates the site
```

The website is `docs/index.html`, served from GitHub Pages and rendered into divanv.com's layout at
gainwire.divanv.com.

Decisions are recorded in [`docs/adr`](docs/adr/README.md).

## Licence

BSD 3-Clause. See [LICENSE](LICENSE).
