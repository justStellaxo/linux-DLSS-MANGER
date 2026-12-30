use eframe::egui::{self, Color32, RichText, Ui};
use std::path::PathBuf;

const PAGES: [&str; 7] = [
    "Übersicht",
    "Spiele",
    "DLL-Katalog",
    "Profile",
    "Messungen",
    "System",
    "Sicherungen",
];
const GREEN: Color32 = Color32::from_rgb(180, 232, 95);
pub struct Manager {
    root: PathBuf,
    page: usize,
    smoke: bool,
}
impl Manager {
    pub fn new(root: PathBuf) -> Self {
        Self {
            root,
            page: 0,
            smoke: std::env::args_os()
                .nth(1)
                .is_some_and(|s| s == "--smoke-test"),
        }
    }
    fn draw(&mut self, ui: &mut Ui) {
        egui::Panel::left("sidebar")
            .exact_size(196.)
            .resizable(false)
            .frame(
                egui::Frame::new()
                    .fill(Color32::from_rgb(22, 26, 30))
                    .inner_margin(16),
            )
            .show(ui, |ui| {
                ui.add_space(12.);
                ui.label(RichText::new("DLSS").size(30.).strong().color(GREEN));
                ui.label(RichText::new("MANAGER   /   LINUX").size(12.).strong());
                ui.add_space(32.);
                for (i, name) in PAGES.iter().enumerate() {
                    let selected = i == self.page;
                    let b = egui::Button::new(RichText::new(*name).size(16.).color(if selected {
                        Color32::BLACK
                    } else {
                        Color32::LIGHT_GRAY
                    }))
                    .fill(if selected {
                        GREEN
                    } else {
                        Color32::TRANSPARENT
                    });
                    if ui.add_sized([164., 38.], b).clicked() {
                        self.page = i;
                    }
                }
                ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                    ui.weak(env!("CARGO_PKG_VERSION"));
                });
            });
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(Color32::from_rgb(14, 17, 20))
                    .inner_margin(24),
            )
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = egui::vec2(10., 10.);
                ui.label(RichText::new(PAGES[self.page]).strong().size(27.));
                ui.separator();
                egui::ScrollArea::vertical()
                    .id_salt(self.page)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label("Lokaler Datenspeicher");
                        ui.monospace(self.root.display().to_string());
                    });
            });
    }
}
impl eframe::App for Manager {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        self.draw(ui);
        if self.smoke {
            if self.page + 1 == PAGES.len() {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            } else {
                self.page += 1;
                ui.ctx().request_repaint();
            }
        }
    }
}
#[test]
fn renders_every_page() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = Manager::new(dir.path().into());
    let ctx = egui::Context::default();
    for page in 0..PAGES.len() {
        app.page = page;
        let mut result = ctx.run_ui(Default::default(), |ui| app.draw(ui));
        result.textures_delta.clear();
        assert!(!result.shapes.is_empty());
    }
}
