# 0003. Audio through cpal on PipeWire, two streams joined by a ring

Date: 2026-12-20

## Status

Proposed

## Context

The guitar comes in on one device's input and goes out on an output, often the same USB
interface, at the lowest latency the system gives without dropouts. Gainwire runs only on Linux
(ADR-0001), where desktops now run PipeWire. cpal 0.18 has a native PipeWire host, and falls back
to PulseAudio and then ALSA. JACK would give a single duplex callback, but most desktops don't
run a JACK server.

## Decision

We will use cpal with its `pipewire` feature and the default host. The engine opens an input
stream and an output stream at the output's sample rate, with a fixed buffer (128 frames by
default, 32 to 512 in the Audio menu). The input callback pushes the chosen channel into a
lock-free `rtrb` ring; the output callback pulls from it, runs the rig, and writes every output
channel. When input piles up past two buffers it's dropped, so the two clocks drifting apart never
add latency.

The rig runs as a `Plan` compiled on the UI thread and sent over another ring. The audio thread
adopts the processors of nodes it already has, so rewiring doesn't reset a delay's echoes, and
sends the old plan back to be freed on the UI thread: nothing allocates or frees on the audio
thread. Knob, switch and bypass changes go over the same ring as small commands.

## Consequences

- The binary links libpipewire and libasound, which every Linux desktop has; the AppImage bundles
  neither.
- Two streams cost a little more latency than one duplex callback: about three buffers in all
  (6 ms at 128 frames and 48 kHz).
- Only f32, i16 and i32 sample formats are handled for now.
- The guitar is mono: one input channel in, the same signal on every output channel.
