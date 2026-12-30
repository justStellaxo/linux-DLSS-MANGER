mod activation;
mod app;
mod bench;
mod book;
mod catalog;
mod cli;
mod confirm;
mod elf;
mod evidence;
mod flatpak;
mod launch;
mod library;
mod notify;
mod profile;
mod removal;
mod runtime;
mod setup;
mod signature;
mod starter;
mod storage;
mod swap;
mod system;
mod terminal;
#[cfg(test)]
mod testpe;
mod wording;

fn main() -> eframe::Result {
    if std::env::args_os().nth(1).is_some_and(|f| f == "--version") {
        println!("DLSS Manager {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    let mut args = std::env::args_os().skip(1);
    let flag = args.next();
    if flag.as_ref().is_some_and(|f| f == "--run") {
        let key = args.next().unwrap_or_default();
        launch::run(launch::data(), &key.to_string_lossy(), args.collect());
        std::process::exit(1)
    }
    if let Some(code) = cli::run(std::env::args_os().skip(1)) {
        std::process::exit(code)
    }
    let path = storage::directory().unwrap_or_else(|e| {
        eprintln!("{e}");
        std::process::exit(1)
    });
    if let Some(flag) = flag {
        if flag == "--diagnose" {
            println!("{}", system::detect().report());
            return Ok(());
        }
        if flag != "--smoke-test" {
            std::process::exit(cli::unknown(&flag))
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
