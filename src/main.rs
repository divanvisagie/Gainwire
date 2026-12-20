//! Gainwire: a digital guitar amp for Linux, wired up from nodes. Built on
//! egui and Patina.

mod app;
mod audio;
mod config;
mod dsp;
mod editor;
mod graph;
mod knob;
mod tuner;

fn main() -> eframe::Result {
    let config = config::Config::load();
    let icon =
        eframe::icon_data::from_png_bytes(include_bytes!("../assets/gainwire-128.png")).expect("the icon is a PNG");
    let options = eframe::NativeOptions {
        viewport: patina::frame::viewport(
            egui::ViewportBuilder::default()
                .with_title("Gainwire")
                .with_app_id("com.divanv.Gainwire")
                .with_icon(icon)
                .with_inner_size([1280.0, 760.0])
                .with_min_inner_size([640.0, 400.0]),
            !config.system_title_bar,
        ),
        // Small memory blocks, so a few windows don't exhaust an NVIDIA card's BAR1 (Patina's ADR-0040).
        wgpu_options: patina::frame::wgpu(),
        ..Default::default()
    };
    eframe::run_native("gainwire", options, Box::new(|cc| Ok(Box::new(app::App::new(cc, config)))))
}
