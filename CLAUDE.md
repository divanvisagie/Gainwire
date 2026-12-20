# Gainwire

A digital guitar amp for Linux: a Patina (egui) app whose rig is a node graph run on a real-time
audio thread. `make` lists the targets; `make check` before a commit.

## Layout

- `src/graph.rs`: the rig as the user edits it (nodes, wires, knob and switch specs per `Kind`).
  Saved as JSON; `Graph::repair` makes a hand-edited or old rig whole.
- `src/dsp.rs`: the processors, and `Plan`, the compiled rig the audio thread runs.
- `src/audio.rs`: cpal on PipeWire. Input stream → `rtrb` ring → output stream, which runs the
  plan. Commands (new plans, knob changes) go over another ring; old plans come back to be dropped.
- `src/tuner.rs`: the visualiser strip: YIN pitch detection on the input, note and cents, scope.
  Fed from a third ring the output callback fills with (input, output) pairs.
- `src/editor.rs`: the node editor, painted in the visuals' colours. `src/knob.rs`: the knob.
- `src/app.rs`: Patina frame, menus, the device bar at the bottom, the palette, saving.
- `src/config.rs`: `~/.config/gainwire/config.toml` and `~/.local/share/gainwire/rig.json`.

## Rules and gotchas

- Nothing on the audio thread allocates, frees or locks. Build things on the UI thread and send
  them; send them back to drop. Processors are kept across rewiring by node id (`Plan::adopt`).
- Nodes are digital operations named for what they do, never models of real gear (ADR-0002).
- Test runs use scratch XDG dirs (`make run`, `make screenshot`); never touch the real config.
- `make test-audio` opens the real default devices; keep its output at -60 dB so it can't feed back.
- Labels inside nodes must not be selectable, or they take the drag that moves the node.
- In the bottom bar, egui's ComboBox sits low in a centred row under Patina's padding, so the row
  is top-aligned with labels made as tall as the combo boxes.
- `GAINWIRE_DEMO_NOTE=<Hz>` fills the visualiser with a synthetic note, for `make screenshot`.
- Editor behaviour is tested with real pointer events (see `editor::tests`), not `focus()` calls.
- Releases: `make release` (as UnAmp's). `.github/workflows/release.yml` builds the AppImage,
  publishes the release and runs `scripts/update-site-links.sh` on `docs/index.html`, the site.
  Keep the site's `<!-- content -->` markers. Remotes: `origin` (urd) and `github`.
- Screenshots are in Dark Orange (`make screenshot`).
- Write an ADR (`.claude/skills/adr`) for decisions that are hard to reverse.
