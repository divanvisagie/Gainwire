//! The rig: nodes and the wires between them, as the user edits them. Saved
//! as JSON, and compiled into a `Plan` for the audio thread.

use serde::{Deserialize, Serialize};

/// What a node does. Each is a plain digital operation on the signal, never
/// a model of a real amp or pedal (ADR-0002).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Kind {
    Input,
    Output,
    Gain,
    Eq,
    Filter,
    Shaper,
    Crush,
    Gate,
    Compressor,
    Delay,
    Tremolo,
    Mix,
}

/// A knob: a number between `min` and `max`.
pub struct Knob {
    pub name: &'static str,
    pub min: f32,
    pub max: f32,
    pub default: f32,
    pub unit: &'static str,
    /// Turned on a log scale, as frequencies and times are heard.
    pub log: bool,
}

/// A row of buttons, of which one is lit.
pub struct Switch {
    pub name: &'static str,
    pub options: &'static [&'static str],
}

/// The graphic EQ's bands, an octave apart from 31 Hz to 16 kHz (ISO 266).
pub const EQ_BANDS: [f32; 10] = [31.25, 62.5, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0];

const fn knob(name: &'static str, min: f32, max: f32, default: f32, unit: &'static str) -> Knob {
    Knob { name, min, max, default, unit, log: false }
}

const fn log_knob(name: &'static str, min: f32, max: f32, default: f32, unit: &'static str) -> Knob {
    Knob { name, min, max, default, unit, log: true }
}

impl Kind {
    /// What the palette offers, in order. Input and Output are always there, once.
    pub const PALETTE: [Kind; 10] = [
        Kind::Gain,
        Kind::Eq,
        Kind::Filter,
        Kind::Shaper,
        Kind::Crush,
        Kind::Gate,
        Kind::Compressor,
        Kind::Delay,
        Kind::Tremolo,
        Kind::Mix,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Kind::Input => "Input",
            Kind::Output => "Output",
            Kind::Gain => "Gain",
            Kind::Eq => "EQ",
            Kind::Filter => "Filter",
            Kind::Shaper => "Shaper",
            Kind::Crush => "Crush",
            Kind::Gate => "Gate",
            Kind::Compressor => "Compressor",
            Kind::Delay => "Delay",
            Kind::Tremolo => "Tremolo",
            Kind::Mix => "Mix",
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            Kind::Input => "The guitar, from the input device",
            Kind::Output => "To the output device",
            Kind::Gain => "Louder or quieter",
            Kind::Eq => "Ten bands, an octave apart",
            Kind::Filter => "Cut or ring one band",
            Kind::Shaper => "Bend the waveform: soft, hard, folded, rectified or square",
            Kind::Crush => "Fewer bits and a lower sample rate",
            Kind::Gate => "Silence below a threshold",
            Kind::Compressor => "Even out the level",
            Kind::Delay => "Echoes",
            Kind::Tremolo => "Level wobbled by a waveform",
            Kind::Mix => "Two signals into one",
        }
    }

    pub fn inputs(self) -> usize {
        match self {
            Kind::Input => 0,
            Kind::Mix => 2,
            _ => 1,
        }
    }

    pub fn has_output(self) -> bool {
        self != Kind::Output
    }

    pub fn knobs(self) -> &'static [Knob] {
        const INPUT: &[Knob] = &[knob("Trim", -24.0, 24.0, 0.0, "dB")];
        const OUTPUT: &[Knob] = &[knob("Volume", -60.0, 6.0, -12.0, "dB")];
        const GAIN: &[Knob] = &[knob("Gain", -48.0, 24.0, 0.0, "dB")];
        const EQ: &[Knob] = &[
            knob("31", -12.0, 12.0, 0.0, "dB"),
            knob("63", -12.0, 12.0, 0.0, "dB"),
            knob("125", -12.0, 12.0, 0.0, "dB"),
            knob("250", -12.0, 12.0, 0.0, "dB"),
            knob("500", -12.0, 12.0, 0.0, "dB"),
            knob("1k", -12.0, 12.0, 0.0, "dB"),
            knob("2k", -12.0, 12.0, 0.0, "dB"),
            knob("4k", -12.0, 12.0, 0.0, "dB"),
            knob("8k", -12.0, 12.0, 0.0, "dB"),
            knob("16k", -12.0, 12.0, 0.0, "dB"),
        ];
        const FILTER: &[Knob] =
            &[log_knob("Freq", 20.0, 20000.0, 1000.0, "Hz"), log_knob("Resonance", 0.3, 12.0, 0.707, "Q")];
        const SHAPER: &[Knob] = &[
            knob("Drive", 0.0, 48.0, 18.0, "dB"),
            knob("Bias", -1.0, 1.0, 0.0, ""),
            knob("Mix", 0.0, 100.0, 100.0, "%"),
            knob("Level", -36.0, 6.0, -12.0, "dB"),
        ];
        const CRUSH: &[Knob] = &[
            knob("Bits", 1.0, 16.0, 8.0, ""),
            log_knob("Downsample", 1.0, 64.0, 4.0, "×"),
            knob("Mix", 0.0, 100.0, 100.0, "%"),
        ];
        const GATE: &[Knob] =
            &[knob("Threshold", -90.0, 0.0, -60.0, "dB"), log_knob("Release", 5.0, 1000.0, 80.0, "ms")];
        const COMPRESSOR: &[Knob] = &[
            knob("Threshold", -60.0, 0.0, -24.0, "dB"),
            log_knob("Ratio", 1.0, 20.0, 4.0, ":1"),
            log_knob("Attack", 0.1, 200.0, 5.0, "ms"),
            log_knob("Release", 5.0, 2000.0, 120.0, "ms"),
            knob("Makeup", 0.0, 36.0, 6.0, "dB"),
        ];
        const DELAY: &[Knob] = &[
            log_knob("Time", 1.0, 2000.0, 350.0, "ms"),
            knob("Feedback", 0.0, 95.0, 35.0, "%"),
            knob("Mix", 0.0, 100.0, 30.0, "%"),
        ];
        const TREMOLO: &[Knob] = &[log_knob("Rate", 0.1, 20.0, 5.0, "Hz"), knob("Depth", 0.0, 100.0, 50.0, "%")];
        const MIX: &[Knob] = &[knob("A ↔ B", 0.0, 1.0, 0.5, ""), knob("Level", -24.0, 12.0, 0.0, "dB")];
        match self {
            Kind::Input => INPUT,
            Kind::Output => OUTPUT,
            Kind::Gain => GAIN,
            Kind::Eq => EQ,
            Kind::Filter => FILTER,
            Kind::Shaper => SHAPER,
            Kind::Crush => CRUSH,
            Kind::Gate => GATE,
            Kind::Compressor => COMPRESSOR,
            Kind::Delay => DELAY,
            Kind::Tremolo => TREMOLO,
            Kind::Mix => MIX,
        }
    }

    pub fn switches(self) -> &'static [Switch] {
        // How the EQ is shown; the sound doesn't change.
        const EQ: &[Switch] = &[Switch { name: "View", options: &["Sliders", "Graph"] }];
        const FILTER: &[Switch] = &[Switch { name: "Type", options: &["Low", "High", "Band", "Notch"] }];
        const SHAPER: &[Switch] = &[Switch { name: "Curve", options: &["Soft", "Hard", "Fold", "Rectify", "Square"] }];
        const TREMOLO: &[Switch] = &[Switch { name: "Wave", options: &["Sine", "Triangle", "Square", "Saw"] }];
        match self {
            Kind::Eq => EQ,
            Kind::Filter => FILTER,
            Kind::Shaper => SHAPER,
            Kind::Tremolo => TREMOLO,
            _ => &[],
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Node {
    pub id: u32,
    pub kind: Kind,
    /// Top left, in canvas coordinates.
    pub pos: [f32; 2],
    pub knobs: Vec<f32>,
    pub switches: Vec<usize>,
    #[serde(default)]
    pub bypass: bool,
}

impl Node {
    pub fn new(id: u32, kind: Kind, pos: [f32; 2]) -> Self {
        Self {
            id,
            kind,
            pos,
            knobs: kind.knobs().iter().map(|k| k.default).collect(),
            switches: vec![0; kind.switches().len()],
            bypass: false,
        }
    }

    /// Fills in knobs and switches a saved rig is missing (an older version,
    /// or a hand-edited file), and clamps the rest into range.
    fn repair(&mut self) {
        let knobs = self.kind.knobs();
        // The EQ was bass, middle, treble and a middle frequency; those don't
        // map onto bands, so an old one comes back flat.
        if self.kind == Kind::Eq && self.knobs.len() == 4 {
            self.knobs.clear();
        }
        self.knobs.resize(knobs.len(), 0.0);
        for (value, knob) in self.knobs.iter_mut().zip(knobs) {
            *value = if value.is_finite() { value.clamp(knob.min, knob.max) } else { knob.default };
        }
        let switches = self.kind.switches();
        self.switches.resize(switches.len(), 0);
        for (value, switch) in self.switches.iter_mut().zip(switches) {
            *value = (*value).min(switch.options.len() - 1);
        }
    }
}

/// From a node's output to one of another node's inputs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Wire {
    pub from: u32,
    pub to: u32,
    pub port: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Graph {
    pub nodes: Vec<Node>,
    pub wires: Vec<Wire>,
    pub next_id: u32,
}

impl Default for Graph {
    /// A clean channel with a little grit: Input → Gate → Shaper → EQ → Output.
    fn default() -> Self {
        let mut graph = Graph { nodes: Vec::new(), wires: Vec::new(), next_id: 1 };
        // Gate under Input, Shaper and EQ across, Output under the EQ: it fits
        // beside the palette in a small window.
        let input = graph.add(Kind::Input, [16.0, 24.0]);
        let gate = graph.add(Kind::Gate, [16.0, 180.0]);
        let shaper = graph.add(Kind::Shaper, [260.0, 40.0]);
        let eq = graph.add(Kind::Eq, [500.0, 24.0]);
        let output = graph.add(Kind::Output, [556.0, 300.0]);
        for (from, to) in [(input, gate), (gate, shaper), (shaper, eq), (eq, output)] {
            graph.connect(from, to, 0);
        }
        graph
    }
}

impl Graph {
    pub fn add(&mut self, kind: Kind, pos: [f32; 2]) -> u32 {
        let id = self.next_id;
        self.next_id += 1;
        self.nodes.push(Node::new(id, kind, pos));
        id
    }

    pub fn node(&self, id: u32) -> Option<&Node> {
        self.nodes.iter().find(|n| n.id == id)
    }

    pub fn node_mut(&mut self, id: u32) -> Option<&mut Node> {
        self.nodes.iter_mut().find(|n| n.id == id)
    }

    /// Removes a node and its wires. Input and Output stay.
    pub fn remove(&mut self, id: u32) -> bool {
        if self.node(id).is_none_or(|n| matches!(n.kind, Kind::Input | Kind::Output)) {
            return false;
        }
        self.nodes.retain(|n| n.id != id);
        self.wires.retain(|w| w.from != id && w.to != id);
        true
    }

    /// The wire into an input, if there is one.
    pub fn wire_into(&self, to: u32, port: usize) -> Option<Wire> {
        self.wires.iter().copied().find(|w| w.to == to && w.port == port)
    }

    pub fn disconnect(&mut self, to: u32, port: usize) {
        self.wires.retain(|w| !(w.to == to && w.port == port));
    }

    /// Wires `from`'s output into `to`'s input `port`, replacing what was
    /// there. Refused if either end doesn't exist or it would make a loop.
    pub fn connect(&mut self, from: u32, to: u32, port: usize) -> bool {
        let (Some(a), Some(b)) = (self.node(from), self.node(to)) else { return false };
        if from == to || !a.kind.has_output() || port >= b.kind.inputs() || self.reaches(to, from) {
            return false;
        }
        self.disconnect(to, port);
        self.wires.push(Wire { from, to, port });
        true
    }

    /// Whether signal from `start` can reach `goal` along the wires.
    fn reaches(&self, start: u32, goal: u32) -> bool {
        let mut stack = vec![start];
        let mut seen = Vec::new();
        while let Some(id) = stack.pop() {
            if id == goal {
                return true;
            }
            if seen.contains(&id) {
                continue;
            }
            seen.push(id);
            stack.extend(self.wires.iter().filter(|w| w.from == id).map(|w| w.to));
        }
        false
    }

    /// The nodes in an order where each comes after everything wired into it.
    pub fn order(&self) -> Vec<u32> {
        let mut done: Vec<u32> = Vec::with_capacity(self.nodes.len());
        while done.len() < self.nodes.len() {
            let before = done.len();
            for node in &self.nodes {
                let ready = self.wires.iter().filter(|w| w.to == node.id).all(|w| done.contains(&w.from));
                if !done.contains(&node.id) && ready {
                    done.push(node.id);
                }
            }
            if done.len() == before {
                break; // a loop, which `connect` never makes; leave the rest out
            }
        }
        done
    }

    /// A saved rig made whole: Input and Output present once each, knobs in
    /// range, and no wire to a node or port that isn't there.
    pub fn repair(mut self) -> Self {
        self.next_id = self.next_id.max(self.nodes.iter().map(|n| n.id + 1).max().unwrap_or(1));
        let mut ids = Vec::new();
        for node in &mut self.nodes {
            if node.id == 0 || ids.contains(&node.id) {
                node.id = self.next_id;
                self.next_id += 1;
            }
            ids.push(node.id);
        }
        for kind in [Kind::Input, Kind::Output] {
            let mut seen = false;
            self.nodes.retain(|n| n.kind != kind || !std::mem::replace(&mut seen, true));
            if !seen {
                let x = if kind == Kind::Input { 20.0 } else { 900.0 };
                let id = self.next_id.max(1);
                self.next_id = id + 1;
                self.nodes.push(Node::new(id, kind, [x, 120.0]));
            }
        }
        for node in &mut self.nodes {
            node.repair();
        }
        self.next_id = self.next_id.max(self.nodes.iter().map(|n| n.id + 1).max().unwrap_or(1));
        let wires = std::mem::take(&mut self.wires);
        for wire in wires {
            self.connect(wire.from, wire.to, wire.port);
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_rig_runs_input_to_output() {
        let graph = Graph::default();
        let order = graph.order();
        let kind = |id: u32| graph.node(id).unwrap().kind;
        assert_eq!(kind(order[0]), Kind::Input);
        assert_eq!(kind(*order.last().unwrap()), Kind::Output);
        assert_eq!(order.len(), graph.nodes.len());
    }

    #[test]
    fn a_wire_that_makes_a_loop_is_refused() {
        let mut graph = Graph::default();
        let ids: Vec<u32> = graph.order();
        // Gate → Shaper exists; Shaper → Gate would loop.
        assert!(!graph.connect(ids[2], ids[1], 0));
        assert!(!graph.connect(ids[1], ids[1], 0));
    }

    #[test]
    fn an_input_takes_one_wire() {
        let mut graph = Graph::default();
        let gain = graph.add(Kind::Gain, [0.0, 0.0]);
        let input = graph.nodes.iter().find(|n| n.kind == Kind::Input).unwrap().id;
        let output = graph.nodes.iter().find(|n| n.kind == Kind::Output).unwrap().id;
        assert!(graph.connect(input, gain, 0));
        assert!(graph.connect(gain, output, 0));
        assert_eq!(graph.wires.iter().filter(|w| w.to == output).count(), 1);
        assert_eq!(graph.wire_into(output, 0).unwrap().from, gain);
    }

    #[test]
    fn the_same_node_can_go_in_many_times() {
        let mut graph = Graph::default();
        let a = graph.add(Kind::Eq, [0.0, 0.0]);
        let b = graph.add(Kind::Eq, [0.0, 0.0]);
        assert!(graph.connect(a, b, 0));
        assert_ne!(a, b);
    }

    #[test]
    fn input_and_output_cannot_be_removed() {
        let mut graph = Graph::default();
        let input = graph.nodes.iter().find(|n| n.kind == Kind::Input).unwrap().id;
        assert!(!graph.remove(input));
    }

    #[test]
    fn an_old_three_band_eq_comes_back_flat() {
        let json = r#"{"nodes":[{"id":2,"kind":"Eq","pos":[0,0],"knobs":[3,-2,5,800],"switches":[]}],
            "wires":[],"next_id":3}"#;
        let graph: Graph = serde_json::from_str::<Graph>(json).unwrap().repair();
        let eq = graph.nodes.iter().find(|n| n.kind == Kind::Eq).unwrap();
        assert_eq!(eq.knobs, vec![0.0; EQ_BANDS.len()]);
        assert_eq!(eq.switches, vec![0]);
    }

    #[test]
    fn a_broken_saved_rig_is_repaired() {
        let json = r#"{"nodes":[{"id":4,"kind":"Gain","pos":[0,0],"knobs":[999],"switches":[]},
            {"id":4,"kind":"Input","pos":[0,0],"knobs":[],"switches":[]}],
            "wires":[{"from":9,"to":4,"port":0}],"next_id":0}"#;
        let graph: Graph = serde_json::from_str::<Graph>(json).unwrap().repair();
        assert_eq!(graph.nodes.iter().filter(|n| n.kind == Kind::Output).count(), 1);
        assert_eq!(graph.nodes[0].knobs, vec![24.0]);
        assert!(graph.wires.is_empty());
        assert!(graph.next_id > 4);
    }
}
