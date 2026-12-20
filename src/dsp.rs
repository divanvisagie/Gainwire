//! What each node does to the signal, and the `Plan` the audio thread runs.
//! Everything here is plain arithmetic on mono `f32` samples: no node
//! models a real circuit (ADR-0002).
//!
//! Nothing on the audio thread allocates or frees: plans, processors and
//! their buffers are built on the UI thread and sent back there to drop.

use crate::graph::{EQ_BANDS, Graph, Kind, Node};
use std::f32::consts::{PI, TAU};

/// The most frames processed in one go; longer callbacks are split.
pub const BLOCK: usize = 512;

pub fn db_to_gain(db: f32) -> f32 {
    10f32.powf(db / 20.0)
}

pub trait Processor: Send {
    fn set_knob(&mut self, index: usize, value: f32);
    fn set_switch(&mut self, _index: usize, _value: usize) {}
    /// `inputs` holds one slice per input port; an unwired port is silence.
    fn process(&mut self, inputs: [&[f32]; 2], out: &mut [f32]);
}

/// Builds the processor for a node, with its knobs and switches applied.
pub fn processor(node: &Node, rate: f32) -> Box<dyn Processor> {
    let mut p: Box<dyn Processor> = match node.kind {
        Kind::Input | Kind::Output | Kind::Gain => Box::new(Gain::default()),
        Kind::Eq => Box::new(Eq::new(rate)),
        Kind::Filter => Box::new(Filter::new(rate)),
        Kind::Shaper => Box::new(Shaper::default()),
        Kind::Crush => Box::new(Crush::default()),
        Kind::Gate => Box::new(Gate::new(rate)),
        Kind::Compressor => Box::new(Compressor::new(rate)),
        Kind::Delay => Box::new(Delay::new(rate)),
        Kind::Tremolo => Box::new(Tremolo::new(rate)),
        Kind::Mix => Box::new(Mix::default()),
    };
    for (i, v) in node.knobs.iter().enumerate() {
        p.set_knob(i, *v);
    }
    for (i, v) in node.switches.iter().enumerate() {
        p.set_switch(i, *v);
    }
    p
}

/// One node, ready to run: where its inputs come from (indices of earlier
/// steps), and its own output buffer.
pub struct Step {
    pub id: u32,
    pub inputs: [Option<usize>; 2],
    pub bypass: bool,
    /// `None` until the audio thread takes the processor of the same node
    /// from the plan this one replaces, so a delay's echoes survive rewiring.
    pub processor: Option<Box<dyn Processor>>,
    buffer: Vec<f32>,
}

pub struct Plan {
    pub steps: Vec<Step>,
    /// The Input and Output steps.
    input: Option<usize>,
    output: Option<usize>,
    silence: Vec<f32>,
}

impl Plan {
    /// Compiles the graph. `fresh` says, per node id, whether to build a
    /// new processor or keep the one the running plan has.
    pub fn new(graph: &Graph, rate: f32, fresh: impl Fn(u32) -> bool) -> Self {
        let order = graph.order();
        let index = |id: u32| order.iter().position(|o| *o == id);
        let steps: Vec<Step> = order
            .iter()
            .map(|id| {
                let node = graph.node(*id).expect("ordered from the graph");
                let input = |port: usize| graph.wire_into(*id, port).and_then(|w| index(w.from));
                Step {
                    id: *id,
                    inputs: [input(0), input(1)],
                    bypass: node.bypass,
                    processor: fresh(*id).then(|| processor(node, rate)),
                    buffer: vec![0.0; BLOCK],
                }
            })
            .collect();
        let find = |kind: Kind| order.iter().position(|id| graph.node(*id).is_some_and(|n| n.kind == kind));
        Plan { input: find(Kind::Input), output: find(Kind::Output), steps, silence: vec![0.0; BLOCK] }
    }

    /// Takes processors this plan lacks from the one it replaces.
    pub fn adopt(&mut self, old: &mut Plan) {
        for step in &mut self.steps {
            if step.processor.is_none() {
                step.processor = old.steps.iter_mut().find(|s| s.id == step.id).and_then(|s| s.processor.take());
            }
        }
    }

    pub fn step_mut(&mut self, id: u32) -> Option<&mut Step> {
        self.steps.iter_mut().find(|s| s.id == id)
    }

    /// Runs the rig over `input`, at most `BLOCK` frames, into `output`.
    pub fn process(&mut self, input: &[f32], output: &mut [f32]) {
        let n = input.len().min(BLOCK);
        let Plan { steps, input: input_step, output: output_step, silence } = self;
        for i in 0..steps.len() {
            // Steps are in order, so every input comes from one before this.
            let (before, rest) = steps.split_at_mut(i);
            let step = &mut rest[0];
            let source = |slot: Option<usize>| match slot {
                Some(s) => &before[s].buffer[..n],
                None => &silence[..n],
            };
            let a = if Some(i) == *input_step { &input[..n] } else { source(step.inputs[0]) };
            let b = source(step.inputs[1]);
            let out = &mut step.buffer[..n];
            match &mut step.processor {
                _ if step.bypass => out.copy_from_slice(a),
                Some(processor) => processor.process([a, b], out),
                None => out.fill(0.0),
            }
        }
        match output_step {
            Some(o) => output[..n].copy_from_slice(&steps[*o].buffer[..n]),
            None => output[..n].fill(0.0),
        }
    }
}

/// Moves a value towards its target a little each sample, so turning a
/// knob doesn't click.
#[derive(Default)]
struct Smooth {
    value: f32,
    target: f32,
    primed: bool,
}

impl Smooth {
    fn set(&mut self, target: f32) {
        self.target = target;
        if !self.primed {
            self.value = target;
            self.primed = true;
        }
    }
    fn next(&mut self) -> f32 {
        self.value += (self.target - self.value) * 0.002;
        self.value
    }
}

#[derive(Default)]
struct Gain {
    gain: Smooth,
}

impl Processor for Gain {
    fn set_knob(&mut self, _: usize, value: f32) {
        self.gain.set(db_to_gain(value));
    }
    fn process(&mut self, [a, _]: [&[f32]; 2], out: &mut [f32]) {
        for (o, x) in out.iter_mut().zip(a) {
            *o = x * self.gain.next();
        }
    }
}

/// A second-order filter, from the RBJ Audio EQ Cookbook.
#[derive(Clone, Copy, Default)]
struct Biquad {
    b: [f32; 3],
    a: [f32; 2],
    z: [f32; 2],
}

#[derive(Clone, Copy)]
enum Shape {
    LowPass,
    HighPass,
    BandPass,
    Notch,
    Peak(f32),
}

impl Biquad {
    fn set(&mut self, shape: Shape, freq: f32, q: f32, rate: f32) {
        let w = TAU * (freq / rate).min(0.49);
        let (sin, cos) = w.sin_cos();
        let alpha = sin / (2.0 * q);
        let (b, a) = match shape {
            Shape::LowPass => {
                ([(1.0 - cos) / 2.0, 1.0 - cos, (1.0 - cos) / 2.0], [1.0 + alpha, -2.0 * cos, 1.0 - alpha])
            }
            Shape::HighPass => {
                ([(1.0 + cos) / 2.0, -(1.0 + cos), (1.0 + cos) / 2.0], [1.0 + alpha, -2.0 * cos, 1.0 - alpha])
            }
            Shape::BandPass => ([alpha, 0.0, -alpha], [1.0 + alpha, -2.0 * cos, 1.0 - alpha]),
            Shape::Notch => ([1.0, -2.0 * cos, 1.0], [1.0 + alpha, -2.0 * cos, 1.0 - alpha]),
            Shape::Peak(db) => {
                let g = 10f32.powf(db / 40.0);
                ([1.0 + alpha * g, -2.0 * cos, 1.0 - alpha * g], [1.0 + alpha / g, -2.0 * cos, 1.0 - alpha / g])
            }
        };
        self.b = [b[0] / a[0], b[1] / a[0], b[2] / a[0]];
        self.a = [a[1] / a[0], a[2] / a[0]];
    }

    /// The gain at `freq`, as a ratio.
    fn gain_at(&self, freq: f32, rate: f32) -> f32 {
        let w = TAU * freq / rate;
        let (s1, c1) = w.sin_cos();
        let (s2, c2) = (2.0 * w).sin_cos();
        let [b0, b1, b2] = self.b;
        let [a1, a2] = self.a;
        let num = (b0 + b1 * c1 + b2 * c2).hypot(b1 * s1 + b2 * s2);
        let den = (1.0 + a1 * c1 + a2 * c2).hypot(a1 * s1 + a2 * s2);
        num / den
    }

    fn run(&mut self, x: f32) -> f32 {
        // Transposed direct form II.
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        y
    }
}

/// An octave wide, so neighbouring bands meet.
const EQ_Q: f32 = std::f32::consts::SQRT_2;

/// The graphic EQ's bands for these gains, in dB.
fn eq_bands(gains: &[f32], rate: f32) -> [Biquad; EQ_BANDS.len()] {
    let mut bands = [Biquad::default(); EQ_BANDS.len()];
    for (band, (freq, gain)) in bands.iter_mut().zip(EQ_BANDS.iter().zip(gains)) {
        band.set(Shape::Peak(*gain), *freq, EQ_Q, rate);
    }
    bands
}

/// What the EQ does to each of `freqs`, in dB, for drawing its curve.
pub fn eq_response(gains: &[f32], freqs: impl Iterator<Item = f32>) -> Vec<f32> {
    const RATE: f32 = 48000.0;
    let bands = eq_bands(gains, RATE);
    freqs.map(|f| bands.iter().map(|b| 20.0 * b.gain_at(f, RATE).log10()).sum()).collect()
}

struct Eq {
    rate: f32,
    bands: [Biquad; EQ_BANDS.len()],
}

impl Eq {
    fn new(rate: f32) -> Self {
        Self { rate, bands: eq_bands(&[0.0; EQ_BANDS.len()], rate) }
    }
}

impl Processor for Eq {
    fn set_knob(&mut self, index: usize, value: f32) {
        if let (Some(band), Some(freq)) = (self.bands.get_mut(index), EQ_BANDS.get(index)) {
            band.set(Shape::Peak(value), *freq, EQ_Q, self.rate);
        }
    }
    fn process(&mut self, [a, _]: [&[f32]; 2], out: &mut [f32]) {
        for (o, x) in out.iter_mut().zip(a) {
            *o = self.bands.iter_mut().fold(*x, |s, band| band.run(s));
        }
    }
}

struct Filter {
    rate: f32,
    freq: f32,
    q: f32,
    kind: usize,
    biquad: Biquad,
}

impl Filter {
    fn new(rate: f32) -> Self {
        Self { rate, freq: 1000.0, q: 0.707, kind: 0, biquad: Biquad::default() }
    }
    fn update(&mut self) {
        let shape = [Shape::LowPass, Shape::HighPass, Shape::BandPass, Shape::Notch][self.kind.min(3)];
        self.biquad.set(shape, self.freq, self.q, self.rate);
    }
}

impl Processor for Filter {
    fn set_knob(&mut self, index: usize, value: f32) {
        match index {
            0 => self.freq = value,
            _ => self.q = value,
        }
        self.update();
    }
    fn set_switch(&mut self, _: usize, value: usize) {
        self.kind = value;
        self.update();
    }
    fn process(&mut self, [a, _]: [&[f32]; 2], out: &mut [f32]) {
        for (o, x) in out.iter_mut().zip(a) {
            *o = self.biquad.run(*x);
        }
    }
}

/// Pushes the signal through a curve: the "change the waveform" control.
#[derive(Default)]
struct Shaper {
    drive: Smooth,
    bias: f32,
    mix: f32,
    level: Smooth,
    curve: usize,
    /// Removes the DC a bias or rectifier leaves.
    dc: f32,
    dc_in: f32,
}

impl Shaper {
    fn curve(&self, x: f32) -> f32 {
        match self.curve {
            0 => x.tanh(),
            1 => x.clamp(-1.0, 1.0),
            // Fold back from ±1, as many times as it takes.
            2 => {
                let t = (x + 1.0).rem_euclid(4.0);
                if t < 2.0 { t - 1.0 } else { 3.0 - t }
            }
            3 => x.abs().tanh(),
            _ => (x * 4.0).tanh().signum() * (x * 4.0).tanh().abs().powf(0.2),
        }
    }
}

impl Processor for Shaper {
    fn set_knob(&mut self, index: usize, value: f32) {
        match index {
            0 => self.drive.set(db_to_gain(value)),
            1 => self.bias = value,
            2 => self.mix = value / 100.0,
            _ => self.level.set(db_to_gain(value)),
        }
    }
    fn set_switch(&mut self, _: usize, value: usize) {
        self.curve = value;
    }
    fn process(&mut self, [a, _]: [&[f32]; 2], out: &mut [f32]) {
        for (o, x) in out.iter_mut().zip(a) {
            let driven = x * self.drive.next() + self.bias * 0.5;
            let wet = self.curve(driven);
            // One-pole DC blocker.
            let y = wet - self.dc_in + 0.995 * self.dc;
            self.dc_in = wet;
            self.dc = y;
            *o = (x * (1.0 - self.mix) + y * self.mix) * self.level.next();
        }
    }
}

#[derive(Default)]
struct Crush {
    levels: f32,
    hold: usize,
    mix: f32,
    count: usize,
    held: f32,
}

impl Processor for Crush {
    fn set_knob(&mut self, index: usize, value: f32) {
        match index {
            0 => self.levels = 2f32.powf(value - 1.0),
            1 => self.hold = value.round().max(1.0) as usize,
            _ => self.mix = value / 100.0,
        }
    }
    fn process(&mut self, [a, _]: [&[f32]; 2], out: &mut [f32]) {
        for (o, x) in out.iter_mut().zip(a) {
            if self.count == 0 {
                self.held = (x * self.levels).round() / self.levels;
            }
            self.count = (self.count + 1) % self.hold.max(1);
            *o = x * (1.0 - self.mix) + self.held * self.mix;
        }
    }
}

/// Follows a signal's level: fast up by `attack`, slow down by `release`.
struct Envelope {
    rate: f32,
    attack: f32,
    release: f32,
    level: f32,
}

impl Envelope {
    fn new(rate: f32) -> Self {
        Self { rate, attack: 0.0, release: 0.0, level: 0.0 }
    }
    fn coefficient(&self, ms: f32) -> f32 {
        (-1.0 / (ms.max(0.01) * 0.001 * self.rate)).exp()
    }
    fn set_attack(&mut self, ms: f32) {
        self.attack = self.coefficient(ms);
    }
    fn set_release(&mut self, ms: f32) {
        self.release = self.coefficient(ms);
    }
    fn run(&mut self, x: f32) -> f32 {
        let x = x.abs();
        let c = if x > self.level { self.attack } else { self.release };
        self.level = x + c * (self.level - x);
        self.level
    }
}

struct Gate {
    threshold: f32,
    envelope: Envelope,
    gain: f32,
    step: f32,
}

impl Gate {
    fn new(rate: f32) -> Self {
        let mut envelope = Envelope::new(rate);
        envelope.set_attack(0.5);
        envelope.set_release(20.0);
        Self { threshold: 0.0, envelope, gain: 0.0, step: 1.0 / (0.08 * rate) }
    }
}

impl Processor for Gate {
    fn set_knob(&mut self, index: usize, value: f32) {
        match index {
            0 => self.threshold = db_to_gain(value),
            _ => self.step = 1.0 / (value * 0.001 * self.envelope.rate),
        }
    }
    fn process(&mut self, [a, _]: [&[f32]; 2], out: &mut [f32]) {
        for (o, x) in out.iter_mut().zip(a) {
            let open = self.envelope.run(*x) > self.threshold;
            // Opens at once, closes over the release time.
            self.gain = if open { 1.0 } else { (self.gain - self.step).max(0.0) };
            *o = x * self.gain;
        }
    }
}

struct Compressor {
    threshold: f32,
    ratio: f32,
    makeup: f32,
    envelope: Envelope,
}

impl Compressor {
    fn new(rate: f32) -> Self {
        Self { threshold: -24.0, ratio: 4.0, makeup: 1.0, envelope: Envelope::new(rate) }
    }
}

impl Processor for Compressor {
    fn set_knob(&mut self, index: usize, value: f32) {
        match index {
            0 => self.threshold = value,
            1 => self.ratio = value,
            2 => self.envelope.set_attack(value),
            3 => self.envelope.set_release(value),
            _ => self.makeup = db_to_gain(value),
        }
    }
    fn process(&mut self, [a, _]: [&[f32]; 2], out: &mut [f32]) {
        for (o, x) in out.iter_mut().zip(a) {
            let level = 20.0 * self.envelope.run(*x).max(1e-6).log10();
            let over = (level - self.threshold).max(0.0);
            let reduction = over - over / self.ratio;
            *o = x * db_to_gain(-reduction) * self.makeup;
        }
    }
}

struct Delay {
    rate: f32,
    line: Vec<f32>,
    at: usize,
    time: Smooth,
    feedback: f32,
    mix: f32,
}

impl Delay {
    fn new(rate: f32) -> Self {
        let len = (rate * 2.1) as usize + 2;
        Self { rate, line: vec![0.0; len], at: 0, time: Smooth::default(), feedback: 0.35, mix: 0.3 }
    }
}

impl Processor for Delay {
    fn set_knob(&mut self, index: usize, value: f32) {
        match index {
            0 => self.time.set(value * 0.001 * self.rate),
            1 => self.feedback = value / 100.0,
            _ => self.mix = value / 100.0,
        }
    }
    fn process(&mut self, [a, _]: [&[f32]; 2], out: &mut [f32]) {
        let len = self.line.len();
        for (o, x) in out.iter_mut().zip(a) {
            let delay = self.time.next().clamp(1.0, (len - 2) as f32);
            // Read between two samples, so turning Time glides instead of clicking.
            let pos = self.at as f32 + len as f32 - delay;
            let i = pos as usize;
            let frac = pos - i as f32;
            let echo = self.line[i % len] * (1.0 - frac) + self.line[(i + 1) % len] * frac;
            self.line[self.at] = x + echo * self.feedback;
            self.at = (self.at + 1) % len;
            *o = x + echo * self.mix;
        }
    }
}

struct Tremolo {
    rate: f32,
    phase: f32,
    step: f32,
    depth: f32,
    wave: usize,
}

impl Tremolo {
    fn new(rate: f32) -> Self {
        Self { rate, phase: 0.0, step: 5.0 / rate, depth: 0.5, wave: 0 }
    }
}

impl Processor for Tremolo {
    fn set_knob(&mut self, index: usize, value: f32) {
        match index {
            0 => self.step = value / self.rate,
            _ => self.depth = value / 100.0,
        }
    }
    fn set_switch(&mut self, _: usize, value: usize) {
        self.wave = value;
    }
    fn process(&mut self, [a, _]: [&[f32]; 2], out: &mut [f32]) {
        for (o, x) in out.iter_mut().zip(a) {
            let p = self.phase;
            // 0..1 over one cycle.
            let lfo = match self.wave {
                0 => 0.5 - 0.5 * (TAU * p).cos(),
                1 => 1.0 - (2.0 * p - 1.0).abs(),
                2 => (p < 0.5) as u8 as f32,
                _ => p,
            };
            self.phase = (p + self.step).fract();
            *o = x * (1.0 - self.depth * lfo);
        }
    }
}

#[derive(Default)]
struct Mix {
    balance: f32,
    level: Smooth,
}

impl Processor for Mix {
    fn set_knob(&mut self, index: usize, value: f32) {
        match index {
            0 => self.balance = value,
            _ => self.level.set(db_to_gain(value)),
        }
    }
    fn process(&mut self, [a, b]: [&[f32]; 2], out: &mut [f32]) {
        // Equal power, so the middle isn't quieter than either end.
        let (ga, gb) = ((self.balance * PI / 2.0).cos(), (self.balance * PI / 2.0).sin());
        for ((o, x), y) in out.iter_mut().zip(a).zip(b) {
            *o = (x * ga + y * gb) * self.level.next();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::Graph;

    fn sine(n: usize, freq: f32, rate: f32) -> Vec<f32> {
        (0..n).map(|i| (TAU * freq * i as f32 / rate).sin() * 0.5).collect()
    }

    fn rms(x: &[f32]) -> f32 {
        (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt()
    }

    #[test]
    fn every_node_makes_finite_sound() {
        let rate = 48_000.0;
        let input = sine(BLOCK, 220.0, rate);
        for kind in Kind::PALETTE.into_iter().chain([Kind::Input, Kind::Output]) {
            let mut node = Node::new(1, kind, [0.0, 0.0]);
            for s in 0..node.switches.len() {
                for option in 0..kind.switches()[s].options.len() {
                    node.switches[s] = option;
                    let mut p = processor(&node, rate);
                    let mut out = vec![0.0; BLOCK];
                    for _ in 0..20 {
                        p.process([&input, &input], &mut out);
                    }
                    assert!(out.iter().all(|v| v.is_finite()), "{kind:?} option {option}");
                    assert!(rms(&out) > 0.0, "{kind:?} option {option} is silent");
                }
            }
            if node.switches.is_empty() {
                let mut p = processor(&node, rate);
                let mut out = vec![0.0; BLOCK];
                p.process([&input, &input], &mut out);
                assert!(out.iter().all(|v| v.is_finite()), "{kind:?}");
            }
        }
    }

    #[test]
    fn a_low_pass_cuts_highs() {
        let rate = 48_000.0;
        let mut node = Node::new(1, Kind::Filter, [0.0, 0.0]);
        node.knobs[0] = 200.0;
        let mut p = processor(&node, rate);
        let input = sine(BLOCK, 5000.0, rate);
        let mut out = vec![0.0; BLOCK];
        for _ in 0..4 {
            p.process([&input, &input], &mut out);
        }
        assert!(rms(&out) < rms(&input) * 0.05);
    }

    #[test]
    fn a_boosted_eq_band_peaks_at_its_centre_and_a_flat_eq_is_unity() {
        let flat = eq_response(&[0.0; 10], EQ_BANDS.into_iter());
        assert!(flat.iter().all(|db| db.abs() < 0.01), "{flat:?}");
        let mut gains = [0.0; 10];
        gains[5] = 12.0;
        let curve = eq_response(&gains, [1000.0, 62.5, 16000.0].into_iter());
        assert!((curve[0] - 12.0).abs() < 0.2, "{curve:?}");
        assert!(curve[1] < 0.5 && curve[2] < 0.5, "{curve:?}");

        // And the processor does what the curve says.
        let rate = 48_000.0;
        let mut node = Node::new(1, Kind::Eq, [0.0, 0.0]);
        node.knobs = gains.to_vec();
        let mut p = processor(&node, rate);
        // Whole cycles in a block, so blocks join without a step.
        let freq = rate / BLOCK as f32 * 11.0;
        let input = sine(BLOCK, freq, rate);
        let mut out = vec![0.0; BLOCK];
        for _ in 0..8 {
            p.process([&input, &input], &mut out);
        }
        let db = 20.0 * (rms(&out) / rms(&input)).log10();
        let expected = eq_response(&gains, [freq].into_iter())[0];
        assert!((db - expected).abs() < 0.1, "{db} against {expected}");
    }

    #[test]
    fn the_default_rig_passes_signal_and_bypass_passes_it_unchanged() {
        let rate = 48_000.0;
        let mut graph = Graph::default();
        let input = sine(BLOCK, 220.0, rate);
        let mut out = vec![0.0; BLOCK];
        let mut plan = Plan::new(&graph, rate, |_| true);
        for _ in 0..50 {
            plan.process(&input, &mut out);
        }
        assert!(rms(&out) > 0.001);

        for node in &mut graph.nodes {
            node.bypass = true;
        }
        let mut plan = Plan::new(&graph, rate, |_| true);
        plan.process(&input, &mut out);
        assert_eq!(out, input);
    }

    #[test]
    fn a_new_plan_keeps_the_old_processors() {
        let graph = Graph::default();
        let mut old = Plan::new(&graph, 48_000.0, |_| true);
        let mut new = Plan::new(&graph, 48_000.0, |_| false);
        new.adopt(&mut old);
        assert!(new.steps.iter().all(|s| s.processor.is_some()));
        assert!(old.steps.iter().all(|s| s.processor.is_none()));
    }

    #[test]
    fn an_unwired_output_is_silent() {
        let mut graph = Graph::default();
        let output = graph.nodes.iter().find(|n| n.kind == Kind::Output).unwrap().id;
        graph.disconnect(output, 0);
        let mut plan = Plan::new(&graph, 48_000.0, |_| true);
        let mut out = vec![1.0; BLOCK];
        plan.process(&sine(BLOCK, 220.0, 48_000.0), &mut out);
        assert!(out.iter().all(|v| *v == 0.0));
    }
}
