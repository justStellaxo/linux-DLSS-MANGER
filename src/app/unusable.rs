//! A file with the user's data that cannot be read. It is shown and never overwritten.
use super::*;

pub(super) struct Unusable {
    path: PathBuf,
    pub why: String,
}
impl Unusable {
    /// Separates what could be read from the reason why not.
    pub fn split<T: Default>(path: PathBuf, result: anyhow::Result<T>) -> (T, Option<Self>) {
        match result {
            Ok(value) => (value, None),
            Err(e) => {
                let why = format!("{e:#}");
                (T::default(), Some(Self { path, why }))
            }
        }
    }
    /// Offers to move the file out of the way. Returns what to tell the user after that.
    pub fn show(&self, ui: &mut Ui, purpose: &str) -> Option<Result<String, String>> {
        let mut aside = false;
        card(ui, |ui| {
            ui.colored_label(Color32::LIGHT_RED, &self.why);
            ui.monospace(self.path.display().to_string());
            ui.label(format!("Die App überschreibt diese Datei nicht. {purpose} kannst du sie beiseitelegen. Sie bleibt dann im selben Ordner erhalten und endet auf .bad."));
            aside = ui.button("Datei beiseitelegen und neu beginnen").clicked();
        });
        aside.then(|| match storage::set_aside(&self.path) {
            Ok(kept) => Ok(format!("Alte Datei aufbewahrt: {}", kept.display())),
            Err(e) => Err(format!("Die Datei ließ sich nicht beiseitelegen: {e:#}")),
        })
    }
}
