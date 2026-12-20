# 0002. A digital amp, not a model of a real one

Date: 2026-12-20

## Status

Accepted

## Context

Amp simulators such as BIAS FX sell themselves on modelling real amps, valves and pedals. That's
not what this app is for. An amp is an input, an output and controls in between; on a computer
those controls can act on the waveform directly, instead of imitating circuits that once did so as
a side effect.

## Decision

Every node is a plain digital operation, named for what it does to the signal: Gain, EQ, Filter,
Shaper (soft, hard, fold, rectify, square curves), Crush, Gate, Compressor, Delay, Tremolo and
Mix. None is named after, or tuned to sound like, a real amp, valve or pedal. The user builds the
amp by wiring nodes together, any number of each, in a node editor (ADR-0004).

## Consequences

- No impulse responses, cabinet models or valve models to license, measure or ship.
- Sounds that people know from named amps have to be built from parts; presets can help there
  later.
- The palette grows by adding operations, not by adding models.
