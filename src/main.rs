mod app;
mod catalog;
mod library;
mod storage;
mod swap;
mod system;

fn main() -> eframe::Result {
    let path = storage::directory().unwrap_or_else(|e| {
        eprintln!("{e}");
        std::process::exit(1)
    });
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([1190., 780.])
            .with_min_inner_size([850., 550.]),
        ..Default::default()
    };
    eframe::run_native(
        "DLSS Manager",
        options,
        Box::new(move |cc| {
            cc.egui_ctx.set_visuals(eframe::egui::Visuals::dark());
            Ok(Box::new(app::Manager::new(path)))
        }),
    )
}
