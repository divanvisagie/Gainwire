//! The window: Patina's frame and header bar, the node editor, the palette
//! of nodes, and a status bar. Edits go to the engine as they happen.

use crate::audio::{self, BUFFER_SIZES, Command, Devices, Engine};
use crate::config::{self, Config};
use crate::dsp::Plan;
use crate::editor::{Edit, Editor, Levels};
use crate::graph::Graph;
use crate::tuner::Analyser;
use patina::frame::{self, TitleBar};
use patina::skin::{self, Skin};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::mpsc;

/// The skin used until the user picks one. Stock egui, following the desktop.
const HOME_SKIN: &str = "Default";

/// What the header asks for, handled after it's drawn.
enum Action {
    Quit,
    NewRig,
    Delete,
    SetSkin(String),
    SystemTitleBar(bool),
    Power(bool),
    Audio(audio::Settings),
    RefreshDevices,
    Visualiser(bool),
}

pub struct App {
    config: Config,
    skins: Vec<Skin>,
    skin_errors: Vec<String>,
    graph: Graph,
    editor: Editor,
    engine: Option<Engine>,
    engine_error: Option<String>,
    /// Nodes whose processors the running plan has.
    live: HashSet<u32>,
    /// The last plan didn't fit in the engine's queue: send another.
    replan: bool,
    devices: Option<Devices>,
    devices_rx: Option<mpsc::Receiver<Devices>>,
    levels: Levels,
    analyser: Analyser,
    /// When the rig last changed and isn't saved yet.
    unsaved_since: Option<f64>,
    screenshot: Option<PathBuf>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, mut config: Config) -> Self {
        patina::appearance::watch(&cc.egui_ctx);
        let dirs: Vec<_> = skin::app_dir("gainwire").into_iter().collect();
        let (skins, skin_errors) = skin::load_all(skin::BUILT_IN, &dirs);
        // For screenshots: this run's skin, not saved.
        if let Ok(name) = std::env::var("GAINWIRE_SKIN") {
            config.skin = Some(name);
        }
        let mut app = Self {
            config,
            skins,
            skin_errors,
            graph: config::load_rig(),
            editor: Editor::default(),
            engine: None,
            engine_error: None,
            live: HashSet::new(),
            replan: false,
            devices: None,
            devices_rx: None,
            levels: Levels::default(),
            analyser: std::env::var("GAINWIRE_DEMO_NOTE")
                .ok()
                .and_then(|f| f.parse().ok())
                .map_or_else(Analyser::default, |f| Analyser::demo(f, 440.0)),
            unsaved_since: None,
            screenshot: std::env::var_os("GAINWIRE_SCREENSHOT").map(PathBuf::from),
        };
        app.apply_skin(&cc.egui_ctx);
        app.refresh_devices(&cc.egui_ctx);
        app
    }

    /// The chosen skin, falling back to `HOME_SKIN` (a saved name may no
    /// longer exist), then Default.
    fn skin(&self) -> &Skin {
        let find = |name: &str| self.skins.iter().find(|s| s.name == name);
        find(self.config.skin.as_deref().unwrap_or(HOME_SKIN)).or_else(|| find(HOME_SKIN)).unwrap_or(&self.skins[0])
    }

    fn apply_skin(&self, ctx: &egui::Context) {
        self.skin().apply(ctx);
    }

    fn refresh_devices(&mut self, ctx: &egui::Context) {
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(audio::devices());
            ctx.request_repaint();
        });
        self.devices_rx = Some(rx);
    }

    /// Starts the engine, or stops it. Starting opens the devices, which
    /// can take a moment; it's short enough to do here.
    fn power(&mut self, on: bool) {
        self.engine = None;
        self.engine_error = None;
        if !on {
            return;
        }
        let graph = &self.graph;
        match Engine::start(&self.config.audio, |rate| Plan::new(graph, rate, |_| true)) {
            Ok(engine) => {
                self.live = self.graph.nodes.iter().map(|n| n.id).collect();
                self.engine = Some(engine);
            }
            Err(e) => self.engine_error = Some(e),
        }
    }

    /// Sends the engine the rig as it now is, keeping the processors of
    /// nodes it already has.
    fn replan(&mut self) {
        let Some(engine) = &mut self.engine else { return };
        let live = &self.live;
        let plan = Plan::new(&self.graph, engine.rate as f32, |id| !live.contains(&id));
        self.replan = !engine.send(Command::Plan(Box::new(plan)));
        if !self.replan {
            self.live = self.graph.nodes.iter().map(|n| n.id).collect();
        }
    }

    fn apply(&mut self, edits: Vec<Edit>, now: f64) {
        for edit in edits {
            self.unsaved_since.get_or_insert(now);
            let engine = self.engine.as_mut();
            match edit {
                Edit::Topology => self.replan = true,
                Edit::Knob { id, index, value } => {
                    engine.map(|e| e.send(Command::Knob { id, index, value }));
                }
                Edit::Switch { id, index, value } => {
                    engine.map(|e| e.send(Command::Switch { id, index, value }));
                }
                Edit::Bypass { id, on } => {
                    engine.map(|e| e.send(Command::Bypass { id, on }));
                }
                Edit::Moved => {}
            }
        }
        if self.replan {
            self.replan();
        }
    }

    /// Left side of the title bar: word menus, never a hamburger (Patina's ADR-0006).
    fn menus(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        ui.menu_button("File", |ui| {
            if ui.button("New Rig").on_hover_text("Start again from the default rig").clicked() {
                actions.push(Action::NewRig);
                ui.close();
            }
            ui.separator();
            if ui.add(egui::Button::new("Quit").shortcut_text("Ctrl+Q")).clicked() {
                actions.push(Action::Quit);
                ui.close();
            }
        });
        ui.menu_button("Edit", |ui| {
            let can = self.editor.selected.is_some();
            if ui.add_enabled(can, egui::Button::new("Delete Node").shortcut_text("Del")).clicked() {
                actions.push(Action::Delete);
                ui.close();
            }
        });
        ui.menu_button("Audio", |ui| self.audio_menu(ui, actions));
        ui.menu_button("View", |ui| {
            let mut system = self.config.system_title_bar;
            if ui.checkbox(&mut system, "System Title Bar").changed() {
                actions.push(Action::SystemTitleBar(system));
            }
            let mut shown = self.config.visualiser.shown;
            if ui.checkbox(&mut shown, "Visualiser").changed() {
                actions.push(Action::Visualiser(shown));
            }
        });
        ui.menu_button("Skins", |ui| {
            let current = self.skin().name.clone();
            for skin in &self.skins {
                if ui.radio(skin.name == current, &skin.name).clicked() {
                    actions.push(Action::SetSkin(skin.name.clone()));
                }
            }
            for error in &self.skin_errors {
                ui.colored_label(ui.visuals().error_fg_color, error);
            }
        });
    }

    fn audio_menu(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let settings = &self.config.audio;
        ui.label(egui::RichText::new("Devices are picked in the bar at the bottom").small().weak());
        ui.menu_button("Buffer", |ui| {
            for size in BUFFER_SIZES {
                if ui.radio(settings.buffer == size, format!("{size} frames")).clicked() {
                    actions.push(Action::Audio(audio::Settings { buffer: size, ..settings.clone() }));
                    ui.close();
                }
            }
        });
        ui.separator();
        if ui.button("Refresh Devices").clicked() {
            actions.push(Action::RefreshDevices);
            ui.close();
        }
    }

    /// The bottom bar: where the sound comes in and goes out, then how the engine is doing.
    fn status(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let settings = &self.config.audio;
        let mut next = settings.clone();
        let mut refresh = false;
        // Top-aligned, with the labels as tall as the combo boxes: egui's ComboBox
        // sits low in a centred row when the skin pads buttons more than egui does.
        ui.with_layout(egui::Layout::left_to_right(egui::Align::Min), |ui| {
            let height = ui.text_style_height(&egui::TextStyle::Button) + 2.0 * ui.spacing().button_padding.y;
            let label = |ui: &mut egui::Ui, text: &str| {
                ui.allocate_ui_with_layout(
                    egui::vec2(0.0, height),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| ui.label(text),
                );
            };
            match &self.devices {
                None => {
                    label(ui, "Looking for devices…");
                }
                Some(devices) => {
                    label(ui, "Input");
                    if let Some(id) = device_picker(ui, "input", settings.input.as_ref(), &devices.inputs) {
                        next.input = id;
                    }
                    let channels = settings
                        .input
                        .as_ref()
                        .and_then(|id| devices.inputs.iter().find(|d| &d.id == id))
                        .map_or(2, |d| d.channels.max(1));
                    egui::ComboBox::from_id_salt("channel")
                        .selected_text(format!("Ch {}", settings.channel + 1))
                        .width(56.0)
                        .show_ui(ui, |ui| {
                            for c in 0..channels {
                                if ui.selectable_label(settings.channel == c, format!("Channel {}", c + 1)).clicked() {
                                    next.channel = c;
                                }
                            }
                        })
                        .response
                        .on_hover_text("The input channel the guitar is plugged into");
                    ui.add_space(12.0);
                    label(ui, "Output");
                    if let Some(id) = device_picker(ui, "output", settings.output.as_ref(), &devices.outputs) {
                        next.output = id;
                    }
                    if ui.button("Refresh").on_hover_text("Look for devices again").clicked() {
                        refresh = true;
                    }
                }
            }
            let rest = egui::vec2(ui.available_width(), height);
            ui.allocate_ui_with_layout(rest, egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(10.0);
                if let Some(error) = &self.engine_error {
                    ui.colored_label(ui.visuals().error_fg_color, error);
                } else if let Some(e) = &self.engine {
                    let dropouts = e.meters.dropouts.load(Ordering::Relaxed);
                    ui.label(format!(
                        "{:.1} kHz · {} frames · ~{:.0} ms · {dropouts} dropouts",
                        e.rate as f32 / 1000.0,
                        e.buffer,
                        e.latency_ms()
                    ))
                    .on_hover_text(format!("Open: {} → {}", e.input_name, e.output_name));
                    if e.meters.clipped.load(Ordering::Relaxed) {
                        ui.colored_label(ui.visuals().error_fg_color, "Clipped")
                            .on_hover_text("The output went over 0 dB: turn something down");
                    }
                    if let Some(error) = e.error.lock().ok().and_then(|g| g.clone()) {
                        ui.colored_label(ui.visuals().error_fg_color, error);
                    }
                } else {
                    ui.weak("Amp off");
                }
            });
        });
        if next != *settings {
            actions.push(Action::Audio(next));
        }
        if refresh {
            actions.push(Action::RefreshDevices);
        }
    }

    /// With `GAINWIRE_SCREENSHOT` set, saves the window there after a moment and quits.
    fn take_screenshot(&mut self, ctx: &egui::Context) {
        let Some(path) = &self.screenshot else { return };
        ctx.request_repaint();
        let image = ctx.input(|i| {
            i.raw.events.iter().find_map(|e| match e {
                egui::Event::Screenshot { image, .. } => Some(image.clone()),
                _ => None,
            })
        });
        if let Some(image) = image {
            let [w, h] = image.size;
            let bytes: Vec<u8> = image.pixels.iter().flat_map(|c| c.to_array()).collect();
            if let Some(png) = image::RgbaImage::from_raw(w as u32, h as u32, bytes)
                && let Err(e) = png.save(path)
            {
                eprintln!("gainwire: couldn't save {}: {e}", path.display());
            }
            self.screenshot = None;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        } else if ctx.input(|i| i.time) > 1.0 && ctx.cumulative_frame_nr().is_multiple_of(10) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(Default::default()));
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        // The window draws its own frame, so it asks the compositor for its shadow.
        if !self.config.system_title_bar {
            patina::frame::shadow::request(frame);
        }
        let ctx = ui.ctx().clone();
        // Characters the skin's fonts lack, such as the sharp in a note's name, from the system's
        // fonts. Every frame, as a skin change sets the fonts afresh; once covered it's a lookup.
        patina::fallback::cover(&ctx, "–…·→↔×♯");
        let now = ctx.input(|i| i.time);
        if let Some(devices) = self.devices_rx.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.devices = Some(devices);
            self.devices_rx = None;
        }
        if self.replan {
            self.replan();
        }
        if let Some(engine) = &mut self.engine {
            engine.collect();
            self.analyser.feed(&mut engine.taps, engine.rate as f32, self.config.visualiser.a4, now);
            let (input, output) = engine.meters.take();
            // Peaks rise at once and fall back slowly.
            self.levels.input = input.max(self.levels.input * 0.85);
            self.levels.output = output.max(self.levels.output * 0.85);
            ctx.request_repaint_after(std::time::Duration::from_millis(33));
        } else if self.levels.output > 0.0 || self.levels.input > 0.0 {
            self.levels = Levels::default();
            self.analyser.clear();
        }

        let custom_frame = !self.config.system_title_bar;
        // Every frame: Default's colours follow the desktop's light/dark setting.
        let style = self.skin().frame_style(ui.visuals());
        let radius = if custom_frame { frame::corner_radius(&ctx, style.radius) } else { 0 };

        let mut actions = Vec::new();
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Q)) {
            actions.push(Action::Quit);
        }
        let powered = self.engine.is_some();
        let mut power = None;
        egui::Panel::top("header").frame(frame::header_frame(ui.style(), &style, radius)).show(ui, |ui| {
            TitleBar::new("Gainwire", &style).custom(custom_frame).menu_bar(true).span(frame::header_span(ui)).show(
                ui,
                |ui| self.menus(ui, &mut actions),
                |ui| {
                    // The amp's output is its sound: the power switch.
                    let mut on = powered;
                    let label = if on { "Amp On" } else { "Amp Off" };
                    if ui.toggle_value(&mut on, label).on_hover_text("Start or stop the sound").changed() {
                        power = Some(on);
                    }
                },
            );
        });
        actions.extend(power.map(Action::Power));
        // The status bar takes the window's bottom corners.
        egui::Panel::bottom("status")
            .frame(
                egui::Frame::side_top_panel(ui.style())
                    .inner_margin(egui::Margin::symmetric(10, 6))
                    .corner_radius(egui::CornerRadius { sw: radius, se: radius, ..Default::default() }),
            )
            .show(ui, |ui| self.status(ui, &mut actions));
        for action in actions {
            match action {
                Action::Quit => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
                Action::NewRig => {
                    self.graph = Graph::default();
                    self.editor = Editor::default();
                    self.unsaved_since = Some(now);
                    if self.engine.is_some() {
                        self.power(true);
                    }
                }
                Action::Delete => {
                    if self.editor.delete_selected(&mut self.graph) {
                        self.apply(vec![Edit::Topology], now);
                    }
                }
                Action::SetSkin(name) => {
                    self.config.skin = Some(name);
                    self.config.save();
                    self.apply_skin(&ctx);
                }
                Action::SystemTitleBar(on) => {
                    self.config.system_title_bar = on;
                    self.config.save();
                    ctx.send_viewport_cmd(egui::ViewportCommand::Decorations(on));
                }
                Action::Power(on) => self.power(on),
                Action::Audio(settings) => {
                    self.config.audio = settings;
                    self.config.save();
                    if self.engine.is_some() {
                        self.power(true);
                    }
                }
                Action::RefreshDevices => self.refresh_devices(&ctx),
                Action::Visualiser(shown) => {
                    self.config.visualiser.shown = shown;
                    self.config.save();
                }
            }
        }

        if self.config.visualiser.shown {
            let running = self.engine.is_some();
            let changed = egui::Panel::bottom("visualiser")
                .exact_size(104.0)
                .show(ui, |ui| self.analyser.show(ui, &mut self.config.visualiser, running))
                .inner;
            if changed {
                self.config.save();
            }
        }
        egui::Panel::right("palette").resizable(true).default_size(200.0).show(ui, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| self.editor.palette(ui));
        });
        let edits = egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ui, |ui| self.editor.show(ui, &mut self.graph, self.levels))
            .inner;
        self.apply(edits, now);

        if self.unsaved_since.is_some_and(|t| now - t > 1.0) {
            config::save_rig(&self.graph);
            self.unsaved_since = None;
        }

        if custom_frame {
            frame::edges(&ctx, radius, style.border);
        }
        self.take_screenshot(&ctx);
    }

    fn on_exit(&mut self) {
        if self.unsaved_since.is_some() {
            // Written on a thread; give it a moment before the process ends.
            config::save_rig(&self.graph);
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    }

    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        frame::clear_color(visuals, !self.config.system_title_bar)
    }

    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        frame::release_grab(ctx, raw_input);
    }
}

/// A drop-down of devices. Returns the new choice, `None` inside meaning the system default.
fn device_picker(
    ui: &mut egui::Ui,
    salt: &str,
    current: Option<&String>,
    devices: &[audio::Device],
) -> Option<Option<String>> {
    let name = match current {
        None => "System Default".to_string(),
        Some(id) => devices.iter().find(|d| &d.id == id).map_or_else(|| "Not connected".into(), |d| d.name.clone()),
    };
    let mut picked = None;
    egui::ComboBox::from_id_salt(salt).selected_text(name).width(240.0).truncate().show_ui(ui, |ui| {
        if ui.selectable_label(current.is_none(), "System Default").clicked() {
            picked = Some(None);
        }
        for d in devices {
            if ui.selectable_label(current == Some(&d.id), &d.name).clicked() {
                picked = Some(Some(d.id.clone()));
            }
        }
    });
    picked
}
