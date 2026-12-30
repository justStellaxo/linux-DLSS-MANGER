mod app;
mod bench;
mod book;
mod catalog;
mod library;
mod profile;
mod runtime;
mod storage;
mod swap;
mod system;
#[cfg(test)]
mod testpe;

fn main() -> eframe::Result {
    if std::env::args_os().nth(1).is_some_and(|f| f == "--version") {
        println!("DLSS Manager {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    let path = storage::directory().unwrap_or_else(|e| {
        eprintln!("{e}");
        std::process::exit(1)
    });
    let mut args = std::env::args_os().skip(1);
    if let Some(flag) = args.next() {
        if flag == "--diagnose" {
            println!("{}", system::detect().report());
            return Ok(());
        }
        if flag == "--run" {
            let key = args.next().unwrap_or_default();
            if let Err(e) = profile::launch(&path, &key.to_string_lossy(), args.collect()) {
                eprintln!("DLSS Manager · {e:#}");
                std::process::exit(1)
            }
            return Ok(());
        }
        if flag != "--smoke-test" {
            println!("dlss-manager [--diagnose | --smoke-test | --version | --run ID PROGRAMM …]");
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
            app::theme::setup(&cc.egui_ctx);
            Ok(Box::new(app::Manager::new(path)))
        }),
    )
}
