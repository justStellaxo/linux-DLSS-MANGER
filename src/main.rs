mod app;
mod bench;
mod catalog;
mod library;
mod profile;
mod storage;
mod swap;
mod system;

fn main() -> eframe::Result {
    let path = storage::directory().unwrap_or_else(|e| {
        eprintln!("{e}");
        std::process::exit(1)
    });
    let mut args = std::env::args_os().skip(1);
    if let Some(flag) = args.next() {
        if flag == "--run" {
            let key = args.next().unwrap_or_default();
            if let Err(e) = profile::launch(&path, &key.to_string_lossy(), args.collect()) {
                eprintln!("DLSS Manager · {e:#}");
                std::process::exit(1)
            }
            return Ok(());
        }
        if flag == "--version" {
            println!("DLSS Manager {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        if flag != "--smoke-test" {
            println!("dlss-manager [--smoke-test | --version | --run ID PROGRAMM …]");
            return Ok(());
        }
    }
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
