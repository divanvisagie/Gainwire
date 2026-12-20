# 0004. A node editor painted by the app

Date: 2026-12-20

## Status

Proposed

## Context

The rig is edited as a node graph: nodes dragged in from a palette on the right, wired output to
input, any node used as many times as wanted. egui has no node editor. Crates such as
`egui-snarl` exist, but they bring their own look and lag behind egui releases, and Patina apps
move to a new egui only together with Patina (ADR-0001).

## Decision

We will paint the node editor ourselves in `src/editor.rs`, with colours from the active visuals:
a pannable canvas with a dot grid, nodes with a header, an On switch and knobs, ports on the
header's edges, and bezier wires. Wires are pulled from an output to an input; pulling one off an
input picks it up by its other end. An input takes one wire, an output feeds any number, and a
wire that would make a loop is refused. Nodes come from the palette by drag and drop, or from the
canvas's right-click menu.

## Consequences

- It follows every skin and egui update with nothing extra to wait for.
- Zoom, multi-select, and feedback loops (a delay fed back through a filter, say) aren't there
  yet and are ours to build.
- Its behaviour is tested with real pointer events, as Patina asks.
