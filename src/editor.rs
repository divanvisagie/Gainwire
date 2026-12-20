//! The node editor: the rig on a canvas you pan, nodes you drag about, and
//! wires you pull from an output to an input (ADR-0004). Painted here, since
//! egui has no node editor, in the active visuals' colours.

use crate::graph::{Graph, Kind, Node};
use crate::knob;
use egui::{Color32, Id, Pos2, Rect, Sense, Stroke, Ui, UiBuilder, Vec2, pos2, vec2};
use std::collections::HashMap;

const WIDTH: f32 = 196.0;
const HEADER: f32 = 28.0;
const PORT: f32 = 6.0;
const PORT_GAP: f32 = 26.0;

/// What changed, for the app to pass on to the engine and save.
#[derive(Debug, PartialEq)]
pub enum Edit {
    /// Nodes or wires were added or removed.
    Topology,
    Knob {
        id: u32,
        index: usize,
        value: f32,
    },
    Switch {
        id: u32,
        index: usize,
        value: usize,
    },
    Bypass {
        id: u32,
        on: bool,
    },
    /// Only the layout changed.
    Moved,
}

/// Levels to show on the Input and Output nodes, 0 to 1 and over.
#[derive(Clone, Copy, Default)]
pub struct Levels {
    pub input: f32,
    pub output: f32,
}

#[derive(Default)]
pub struct Editor {
    pan: Vec2,
    /// Each node's size as last drawn, for placing it before it's drawn again.
    sizes: HashMap<u32, Vec2>,
    /// A wire being pulled from this node's output.
    pulling: Option<u32>,
    pub selected: Option<u32>,
    /// Where the canvas menu was opened, in canvas coordinates.
    menu_at: Option<Pos2>,
    /// Each port, keyed by node and input (`None` for the output), springing
    /// to the side of its node that faces the node it's wired to.
    ports: HashMap<(u32, Option<usize>), Spring>,
}

/// A side of a node, where its ports sit.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Side {
    Left,
    Top,
    Bottom,
    Right,
}

impl Side {
    /// In order of preference when sides tie, the last first.
    const ALL: [Side; 4] = [Side::Left, Side::Top, Side::Bottom, Side::Right];

    fn normal(self) -> Vec2 {
        match self {
            Side::Left => vec2(-1.0, 0.0),
            Side::Right => vec2(1.0, 0.0),
            Side::Top => vec2(0.0, -1.0),
            Side::Bottom => vec2(0.0, 1.0),
        }
    }

    /// The side of `from` that faces `to`: left or right while there's room
    /// between them across, else top or bottom, so the wire never has to run
    /// behind either box.
    fn facing(from: Rect, to: Rect) -> Side {
        if to.left() > from.right() {
            Side::Right
        } else if to.right() < from.left() {
            Side::Left
        } else if to.center().y >= from.center().y {
            Side::Bottom
        } else {
            Side::Top
        }
    }

    /// The `k`th port position along this side, from the node's top left.
    fn slot(self, size: Vec2, k: usize) -> Vec2 {
        let down = HEADER / 2.0 + k as f32 * PORT_GAP;
        let across = size.x / 2.0 + k as f32 * PORT_GAP;
        match self {
            Side::Left => vec2(0.0, down),
            Side::Right => vec2(size.x, down),
            Side::Top => vec2(across, 0.0),
            Side::Bottom => vec2(across, size.y),
        }
    }
}

/// A port's place and the way its wire leaves, sprung so a port that changes
/// side swings there with a little overshoot.
#[derive(Clone, Copy)]
struct Spring {
    at: Vec2,
    normal: Vec2,
    velocity: Vec2,
    turn: Vec2,
}

impl Spring {
    const STIFFNESS: f32 = 260.0;
    const DAMPING: f32 = 12.0;

    /// Moves toward `at` and `normal` by `dt` seconds; false once settled there.
    fn step(&mut self, at: Vec2, normal: Vec2, dt: f32) -> bool {
        const STEPS: usize = 4;
        let h = dt / STEPS as f32;
        for _ in 0..STEPS {
            self.velocity += ((at - self.at) * Self::STIFFNESS - self.velocity * Self::DAMPING) * h;
            self.at += self.velocity * h;
            self.turn += ((normal - self.normal) * Self::STIFFNESS - self.turn * Self::DAMPING) * h;
            self.normal += self.turn * h;
        }
        let moving = (at - self.at).length() > 0.1
            || self.velocity.length() > 1.0
            || (normal - self.normal).length() > 0.002
            || self.turn.length() > 0.01;
        if !moving {
            *self = Spring { at, normal, velocity: Vec2::ZERO, turn: Vec2::ZERO };
        }
        moving
    }
}

/// A port's position on screen and the way its wire leaves it.
fn port(ports: &HashMap<(u32, Option<usize>), Spring>, rect: Rect, key: (u32, Option<usize>)) -> (Pos2, Vec2) {
    let side = if key.1.is_some() { Side::Left } else { Side::Right };
    let spring = ports.get(&key).copied().unwrap_or(Spring {
        at: side.slot(rect.size(), key.1.unwrap_or(0)),
        normal: side.normal(),
        velocity: Vec2::ZERO,
        turn: Vec2::ZERO,
    });
    (rect.min + spring.at, spring.normal)
}

/// A wire leaving `from` along its normal and coming into `to` along its own.
fn wire((from, out): (Pos2, Vec2), (to, into): (Pos2, Vec2), stroke: Stroke) -> egui::Shape {
    let bend = (from.distance(to) / 2.0).max(40.0);
    egui::epaint::CubicBezierShape::from_points_stroke(
        [from, from + out * bend, to + into * bend, to],
        false,
        Color32::TRANSPARENT,
        stroke,
    )
    .into()
}

/// A level meter, -60 to 0 dBFS, warning near the top.
fn meter(ui: &mut Ui, level: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 6.0), Sense::hover());
    let db = 20.0 * level.max(1e-6).log10();
    let t = ((db + 60.0) / 60.0).clamp(0.0, 1.0);
    let painter = ui.painter();
    painter.rect_filled(rect, 2.0, ui.visuals().extreme_bg_color);
    let color = if db > -1.0 { ui.visuals().error_fg_color } else { ui.visuals().selection.bg_fill };
    let mut fill = rect;
    fill.set_width(rect.width() * t);
    painter.rect_filled(fill, 2.0, color);
}

impl Editor {
    /// Adds a node, centred on `at` in canvas coordinates.
    fn add(&mut self, graph: &mut Graph, kind: Kind, at: Pos2) -> u32 {
        let id = graph.add(kind, [at.x - WIDTH / 2.0, at.y - HEADER / 2.0]);
        self.selected = Some(id);
        id
    }

    pub fn show(&mut self, ui: &mut Ui, graph: &mut Graph, levels: Levels) -> Vec<Edit> {
        let mut edits = Vec::new();
        let (canvas, background) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
        let origin = canvas.min.to_vec2() + self.pan;
        let to_canvas = |p: Pos2| p - origin;

        if background.dragged() {
            self.pan += background.drag_delta();
        }
        if background.clicked() {
            self.selected = None;
        }
        if background.secondary_clicked() {
            self.menu_at = background.interact_pointer_pos().map(to_canvas);
        }
        background.context_menu(|ui| {
            ui.label("Add");
            for kind in Kind::PALETTE {
                if ui.button(kind.name()).on_hover_text(kind.about()).clicked() {
                    let at = self.menu_at.unwrap_or(pos2(200.0, 200.0));
                    self.add(graph, kind, at);
                    edits.push(Edit::Topology);
                    ui.close();
                }
            }
        });
        if let Some(kind) = background.dnd_release_payload::<Kind>()
            && let Some(at) = ui.ctx().pointer_interact_pos()
        {
            self.add(graph, *kind, to_canvas(at));
            edits.push(Edit::Topology);
        }

        let visuals = ui.visuals().clone();
        let painter = ui.painter_at(canvas);
        painter.rect_filled(canvas, 0.0, visuals.extreme_bg_color);
        // A dot grid that moves with the pan.
        let grid = 24.0;
        let dot = visuals.widgets.noninteractive.bg_stroke.color;
        let start = canvas.min + vec2(self.pan.x.rem_euclid(grid), self.pan.y.rem_euclid(grid));
        let mut y = start.y;
        while y < canvas.bottom() {
            let mut x = start.x;
            while x < canvas.right() {
                painter.circle_filled(pos2(x, y), 1.0, dot);
                x += grid;
            }
            y += grid;
        }

        let rect_of = |sizes: &HashMap<u32, Vec2>, node: &Node| {
            let size = sizes.get(&node.id).copied().unwrap_or(vec2(WIDTH, 120.0));
            Rect::from_min_size(pos2(node.pos[0], node.pos[1]) + origin, size)
        };

        // Each port moves to the side of its node facing what it's wired to:
        // an input faces its source (or, unwired, the node a wire is being
        // pulled from), an output the side most of its wires go to.
        let rects: HashMap<u32, Rect> = graph.nodes.iter().map(|n| (n.id, rect_of(&self.sizes, n))).collect();
        let pointer = ui.ctx().pointer_latest_pos();
        let dt = ui.input(|i| i.stable_dt).min(1.0 / 30.0);
        let mut moving = false;
        for node in &graph.nodes {
            let rect = rects[&node.id];
            let mut spring = |key, side: Side, slot| {
                let (at, normal) = (side.slot(rect.size(), slot), side.normal());
                let spring =
                    self.ports.entry(key).or_insert(Spring { at, normal, velocity: Vec2::ZERO, turn: Vec2::ZERO });
                spring.step(at, normal, dt)
            };
            let mut out = None;
            if node.kind.has_output() {
                let mut votes = [0; 4];
                for w in graph.wires.iter().filter(|w| w.from == node.id) {
                    if let Some(to) = rects.get(&w.to) {
                        votes[Side::facing(rect, *to) as usize] += 1;
                    }
                }
                if self.pulling == Some(node.id)
                    && let Some(p) = pointer
                {
                    votes[Side::facing(rect, Rect::from_min_size(p, Vec2::ZERO)) as usize] += 1;
                }
                let side = Side::ALL.into_iter().max_by_key(|s| votes[*s as usize]).unwrap_or(Side::Right);
                moving |= spring((node.id, None), side, 0);
                out = Some(side);
            }
            for p in 0..node.kind.inputs() {
                let source = graph.wire_into(node.id, p).map(|w| w.from).or(self.pulling).filter(|&s| s != node.id);
                let side = source.and_then(|s| rects.get(&s)).map_or(Side::Left, |from| Side::facing(rect, *from));
                moving |= spring((node.id, Some(p)), side, p + usize::from(out == Some(side)));
            }
        }
        if moving {
            ui.ctx().request_repaint();
        }

        let accent = visuals.selection.bg_fill;
        for w in &graph.wires {
            let (Some(a), Some(b)) = (rects.get(&w.from), rects.get(&w.to)) else { continue };
            let bypassed = graph.node(w.from).is_some_and(|n| n.bypass) && graph.node(w.to).is_some_and(|n| n.bypass);
            let stroke = Stroke::new(3.0, if bypassed { visuals.weak_text_color() } else { accent });
            painter.add(wire(
                port(&self.ports, *a, (w.from, None)),
                port(&self.ports, *b, (w.to, Some(w.port))),
                stroke,
            ));
        }

        let mut raise = None;
        let mut remove = None;
        let mut duplicate = None;
        let mut drag_from_input = None;
        for node in &mut graph.nodes {
            let id = node.id;
            let rect = rect_of(&self.sizes, node);
            if !canvas.intersects(rect.expand(PORT * 2.0)) {
                // Off screen: keep its size, skip the drawing.
                continue;
            }
            let body = ui.interact(rect, Id::new(("node", id)), Sense::click_and_drag());
            if body.is_pointer_button_down_on() {
                raise = Some(id);
            }
            if body.clicked() || body.drag_started() {
                self.selected = Some(id);
            }
            if body.dragged() {
                let d = body.drag_delta();
                node.pos = [node.pos[0] + d.x, node.pos[1] + d.y];
            }
            if body.drag_stopped() {
                edits.push(Edit::Moved);
            }
            let removable = !matches!(node.kind, Kind::Input | Kind::Output);
            body.context_menu(|ui| {
                if ui.checkbox(&mut node.bypass, "Bypass").changed() {
                    edits.push(Edit::Bypass { id, on: node.bypass });
                }
                if removable && ui.button("Duplicate").clicked() {
                    duplicate = Some(id);
                    ui.close();
                }
                if removable && ui.add(egui::Button::new("Delete").shortcut_text("Del")).clicked() {
                    remove = Some(id);
                    ui.close();
                }
            });

            let selected = self.selected == Some(id);
            let stroke = if selected { visuals.selection.stroke } else { visuals.window_stroke };
            painter.rect(rect, 6.0, visuals.window_fill, stroke, egui::StrokeKind::Inside);
            let header = Rect::from_min_size(rect.min, vec2(rect.width(), HEADER));
            painter.rect_filled(
                header.shrink(1.0),
                egui::CornerRadius { nw: 5, ne: 5, sw: 0, se: 0 },
                visuals.widgets.inactive.weak_bg_fill,
            );

            let inner = rect.shrink2(vec2(10.0, 4.0));
            let content = ui.scope_builder(UiBuilder::new().max_rect(inner).id_salt(("node ui", id)), |ui| {
                ui.set_clip_rect(canvas.intersect(ui.clip_rect()));
                // Selectable labels would take the drag that moves the node.
                ui.style_mut().interaction.selectable_labels = false;
                ui.set_width(inner.width());
                ui.horizontal(|ui| {
                    ui.set_height(HEADER - 8.0);
                    let title = egui::RichText::new(node.kind.name()).strong();
                    ui.label(if node.bypass { title.weak() } else { title }).on_hover_text(node.kind.about());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if removable && ui.small_button("×").on_hover_text("Delete").clicked() {
                            remove = Some(id);
                        }
                        let mut on = !node.bypass;
                        if ui.toggle_value(&mut on, "On").on_hover_text("Off passes the signal through").changed() {
                            node.bypass = !on;
                            edits.push(Edit::Bypass { id, on: node.bypass });
                        }
                    });
                });
                ui.add_space(4.0);
                if node.kind == Kind::Input {
                    meter(ui, levels.input);
                } else if node.kind == Kind::Output {
                    meter(ui, levels.output);
                }
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    for (index, spec) in node.kind.knobs().iter().enumerate() {
                        if knob::knob(ui, spec, &mut node.knobs[index]).changed() {
                            edits.push(Edit::Knob { id, index, value: node.knobs[index] });
                        }
                    }
                });
                for (index, switch) in node.kind.switches().iter().enumerate() {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        for (option, label) in switch.options.iter().enumerate() {
                            let on = node.switches[index] == option;
                            if ui.selectable_label(on, *label).on_hover_text(switch.name).clicked() && !on {
                                node.switches[index] = option;
                                edits.push(Edit::Switch { id, index, value: option });
                            }
                        }
                    });
                }
            });
            let height = content.response.rect.bottom() - rect.top() + 8.0;
            self.sizes.insert(id, vec2(WIDTH, height.max(HEADER + PORT_GAP * node.kind.inputs() as f32)));

            // Ports last, so they're on top of the node.
            for port in 0..node.kind.inputs() {
                let (at, _) = self::port(&self.ports, rect, (id, Some(port)));
                let response = ui.interact(
                    Rect::from_center_size(at, Vec2::splat(18.0)),
                    Id::new(("in", id, port)),
                    Sense::drag(),
                );
                let connected = graph.wires.iter().any(|w| w.to == id && w.port == port);
                let fill = if connected || response.hovered() { accent } else { visuals.window_fill };
                painter.circle(at, PORT, fill, Stroke::new(1.5, accent));
                if response.drag_started() {
                    drag_from_input = Some((id, port));
                }
            }
            if node.kind.has_output() {
                let (at, _) = port(&self.ports, rect, (id, None));
                let response =
                    ui.interact(Rect::from_center_size(at, Vec2::splat(18.0)), Id::new(("out", id)), Sense::drag());
                let fill = if response.hovered() { accent } else { visuals.window_fill };
                painter.circle(at, PORT, fill, Stroke::new(1.5, accent));
                if response.drag_started() {
                    self.pulling = Some(id);
                }
            }
        }

        // Pulling a wire off an input picks it up by its other end.
        if let Some((id, port)) = drag_from_input
            && let Some(w) = graph.wire_into(id, port)
        {
            graph.disconnect(id, port);
            self.pulling = Some(w.from);
            edits.push(Edit::Topology);
        }

        if let Some(from) = self.pulling {
            let pointer = ui.ctx().pointer_latest_pos();
            let released = ui.input(|i| i.pointer.any_released());
            if let (Some(node), Some(pointer)) = (graph.node(from), pointer) {
                let start = port(&self.ports, rect_of(&self.sizes, node), (from, None));
                let target =
                    graph.nodes.iter().flat_map(|n| (0..n.kind.inputs()).map(move |p| (n, p))).find_map(|(n, p)| {
                        let at = port(&self.ports, rect_of(&self.sizes, n), (n.id, Some(p)));
                        (at.0.distance(pointer) < 14.0).then_some((n.id, p, at))
                    });
                let end = target.map_or((pointer, Vec2::ZERO), |t| t.2);
                painter.add(wire(start, end, Stroke::new(3.0, accent.gamma_multiply(0.7))));
                if released {
                    if let Some((to, port, _)) = target
                        && graph.connect(from, to, port)
                    {
                        edits.push(Edit::Topology);
                    }
                    self.pulling = None;
                }
            } else {
                self.pulling = None;
            }
        }

        let typing = ui.ctx().memory(|m| m.focused().is_some());
        if !typing && ui.input(|i| i.key_pressed(egui::Key::Delete) || i.key_pressed(egui::Key::Backspace)) {
            remove = remove.or(self.selected);
        }
        if let Some(id) = duplicate
            && let Some(node) = graph.node(id).cloned()
        {
            let copy = graph.add(node.kind, [node.pos[0] + 24.0, node.pos[1] + 24.0]);
            let new = graph.node_mut(copy).expect("just added");
            new.knobs = node.knobs;
            new.switches = node.switches;
            new.bypass = node.bypass;
            self.selected = Some(copy);
            edits.push(Edit::Topology);
        }
        if let Some(id) = remove
            && graph.remove(id)
        {
            self.sizes.remove(&id);
            self.ports.retain(|key, _| key.0 != id);
            if self.selected == Some(id) {
                self.selected = None;
            }
            edits.push(Edit::Topology);
        }
        // The node pressed last draws on top.
        if let Some(id) = raise
            && let Some(i) = graph.nodes.iter().position(|n| n.id == id)
            && i + 1 != graph.nodes.len()
        {
            let node = graph.nodes.remove(i);
            graph.nodes.push(node);
        }
        edits
    }

    /// The palette down the side: drag a node from it onto the canvas.
    pub fn palette(&mut self, ui: &mut Ui) {
        ui.heading("Nodes");
        ui.label(egui::RichText::new("Drag onto the rig, or right-click the rig").small().weak());
        ui.add_space(6.0);
        for kind in Kind::PALETTE {
            let response = ui
                .dnd_drag_source(Id::new(("palette", kind)), kind, |ui| {
                    egui::Frame::group(ui.style()).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(egui::RichText::new(kind.name()).strong());
                        ui.label(egui::RichText::new(kind.about()).small().weak());
                    });
                })
                .response;
            response.on_hover_cursor(egui::CursorIcon::Grab);
        }
    }

    /// Deletes the selected node, from the Edit menu.
    pub fn delete_selected(&mut self, graph: &mut Graph) -> bool {
        let removed = self.selected.is_some_and(|id| graph.remove(id));
        if removed {
            self.selected = None;
        }
        removed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, PointerButton, RawInput};

    struct Rig {
        ctx: egui::Context,
        editor: Editor,
        graph: Graph,
        edits: Vec<Edit>,
    }

    impl Rig {
        fn new(graph: Graph) -> Self {
            Self { ctx: egui::Context::default(), editor: Editor::default(), graph, edits: Vec::new() }
        }

        fn frame(&mut self, events: Vec<Event>) {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 800.0))),
                events,
                ..Default::default()
            };
            let (editor, graph, edits) = (&mut self.editor, &mut self.graph, &mut self.edits);
            let _ = self.ctx.run_ui(input, |ui| {
                edits.extend(editor.show(ui, graph, Levels::default()));
            });
        }

        fn button(&mut self, at: Pos2, pressed: bool) {
            let event = Event::PointerButton {
                pos: at,
                button: PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            self.frame(vec![Event::PointerMoved(at), event]);
        }

        fn drag(&mut self, from: Pos2, to: Pos2) {
            self.frame(vec![Event::PointerMoved(from)]);
            self.button(from, true);
            for i in 1..=8 {
                self.frame(vec![Event::PointerMoved(from + (to - from) * i as f32 / 8.0)]);
            }
            self.button(to, false);
            self.frame(vec![]);
        }

        fn rect(&self, kind: Kind) -> Rect {
            let node = self.graph.nodes.iter().find(|n| n.kind == kind).unwrap();
            Rect::from_min_size(pos2(node.pos[0], node.pos[1]), self.editor.sizes[&node.id])
        }
    }

    /// Where ports sit before anything is wired.
    fn output_port(rect: Rect) -> Pos2 {
        rect.min + Side::Right.slot(rect.size(), 0)
    }

    fn input_port(rect: Rect, port: usize) -> Pos2 {
        rect.min + Side::Left.slot(rect.size(), port)
    }

    fn input_and_output() -> Graph {
        let mut graph = Graph::default();
        let ids: Vec<u32> =
            graph.nodes.iter().filter(|n| !matches!(n.kind, Kind::Input | Kind::Output)).map(|n| n.id).collect();
        for id in ids {
            graph.remove(id);
        }
        graph
    }

    #[test]
    fn a_wire_is_pulled_from_an_output_to_an_input() {
        let mut rig = Rig::new(input_and_output());
        rig.frame(vec![]);
        assert!(rig.graph.wires.is_empty());
        let from = output_port(rig.rect(Kind::Input));
        let to = input_port(rig.rect(Kind::Output), 0);
        rig.drag(from, to);
        assert_eq!(rig.graph.wires.len(), 1);
        assert!(rig.edits.contains(&Edit::Topology));
    }

    #[test]
    fn pulling_a_wire_off_an_input_into_space_removes_it() {
        let mut graph = input_and_output();
        let (a, b) = (graph.nodes[0].id, graph.nodes[1].id);
        let (input, output) = if graph.nodes[0].kind == Kind::Input { (a, b) } else { (b, a) };
        assert!(graph.connect(input, output, 0));
        let mut rig = Rig::new(graph);
        rig.frame(vec![]);
        let at = input_port(rig.rect(Kind::Output), 0);
        rig.drag(at, at + vec2(-120.0, 200.0));
        assert!(rig.graph.wires.is_empty());
    }

    #[test]
    fn a_node_is_dragged_by_its_header() {
        let mut rig = Rig::new(input_and_output());
        rig.frame(vec![]);
        let before = rig.rect(Kind::Output).min;
        let grab = before + vec2(30.0, HEADER / 2.0);
        rig.drag(grab, grab + vec2(-100.0, 50.0));
        let after = rig.rect(Kind::Output).min;
        assert!((after - before - vec2(-100.0, 50.0)).length() < 1.0, "moved by {:?}", after - before);
    }

    #[test]
    fn turning_a_knob_is_an_edit() {
        let mut rig = Rig::new(input_and_output());
        rig.frame(vec![]);
        // The Output's Volume knob: below the header and the meter.
        let rect = rig.rect(Kind::Output);
        let knob = pos2(rect.left() + 10.0 + knob::SIZE.x / 2.0, rect.top() + HEADER + 30.0);
        rig.drag(knob, knob - vec2(0.0, 40.0));
        assert!(rig.edits.iter().any(|e| matches!(e, Edit::Knob { index: 0, .. })), "{:?}", rig.edits);
    }

    #[test]
    fn ports_move_to_the_sides_that_face_each_other_and_back() {
        let mut graph = input_and_output();
        let input = graph.nodes.iter().find(|n| n.kind == Kind::Input).unwrap().id;
        let output = graph.nodes.iter().find(|n| n.kind == Kind::Output).unwrap().id;
        assert!(graph.connect(input, output, 0));
        // Output straight below Input.
        let below = graph.node(input).unwrap().pos;
        graph.node_mut(output).unwrap().pos = [below[0], below[1] + 300.0];
        let mut rig = Rig::new(graph);
        for _ in 0..60 {
            rig.frame(vec![]);
        }
        assert!((rig.editor.ports[&(input, None)].normal - Side::Bottom.normal()).length() < 0.01);
        assert!((rig.editor.ports[&(output, Some(0))].normal - Side::Top.normal()).length() < 0.01);
        rig.graph.disconnect(output, 0);
        for _ in 0..60 {
            rig.frame(vec![]);
        }
        assert!((rig.editor.ports[&(output, Some(0))].normal - Side::Left.normal()).length() < 0.01);
        assert!((rig.editor.ports[&(input, None)].normal - Side::Right.normal()).length() < 0.01);
    }
}
