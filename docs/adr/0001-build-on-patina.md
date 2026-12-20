# 0001. Build Gainwire as a native egui app on Patina

Date: 2026-12-20

## Status

Accepted

## Context

Gainwire is a guitar amp you run on your computer: a guitar goes into an audio interface, the app
shapes the sound, and the result plays out of the interface again. It has to run with low latency
next to a real-time audio thread and talk to PipeWire directly, so it's a native desktop app, not
a web page or a plugin for someone else's host. It should look and behave like the rest of the
Patina family, starting from Programmer's setup (the Makefile, the AppImage target, packaging).

## Decision

We will build Gainwire with egui/eframe on [Patina](https://github.com/Sector-F-Labs/patina)
(`patina-ui`):

- Patina's own window frame, with File, Edit, Audio, View and Skins in its header bar, the amp's
  power switch on the right (it's what makes the app's output: sound), and a "System Title Bar"
  setting as the escape hatch.
- The desktop's light/dark setting followed through `patina::appearance`.
- Skins in the suite format through `patina::skin`, starting in Default. The app's own skin keys,
  when it has any, go under `[app.gainwire]`.
- Stock egui style and fonts otherwise. The knobs and the node canvas are painted, as egui has
  neither, in the active visuals' colours.
- Linux only, packaged as an AppImage and a per-user `make install`, as Programmer is.

## Consequences

- The app looks and behaves like the rest of the Patina family and takes the same skins.
- It moves to a new egui version only together with Patina.
- No macOS or Windows build, which keeps the audio side to one backend (ADR-0003).
