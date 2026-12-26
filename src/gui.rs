use crate::{sound::Mode, Options};
use eframe::egui;
use std::{path::PathBuf, sync::mpsc};

fn pick() -> Option<PathBuf> {
    rfd::FileDialog::new().set_title("Choose a Scratch project").add_filter("Scratch 3 project (.sb3)", &["sb3"]).pick_file()
}

struct App { file: Option<PathBuf>, dither: bool, sound: Mode, log: String, job: Option<mpsc::Receiver<String>> }

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        if let Some(rx) = &self.job {
            if let Ok(text) = rx.try_recv() { self.log = text; self.job = None; }
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        egui::CentralPanel::default().show(ctx, |ui| {
            let idle = self.job.is_none();
            ui.heading("MeowMeowSystem");
            ui.label(self.file.as_ref().map_or("No file selected".into(), |f| f.display().to_string()));
            if ui.add_enabled(idle, egui::Button::new("Choose .sb3 file...")).clicked() { self.file = pick().or(self.file.take()); }
            ui.separator();
            ui.checkbox(&mut self.dither, "Convert SVG and bitmap images with dithering");
            ui.separator();
            ui.label("Sounds (.wav to .dmc):");
            ui.radio_value(&mut self.sound, Mode::Off, "Do not convert sounds");
            ui.radio_value(&mut self.sound, Mode::Short, "Short sounds only, up to 0.5 s (recommended for a real NES)");
            ui.radio_value(&mut self.sound, Mode::All, "All sounds (long ones are cut at 1.9 s)");
            ui.separator();
            if ui.add_enabled(idle && self.file.is_some(), egui::Button::new("Create .nes ROM")).clicked() {
                let src = self.file.clone().unwrap();
                let options = Options { out: src.with_extension("nes"), src: src.display().to_string(), dither: self.dither, sound: self.sound };
                let (tx, rx) = mpsc::channel();
                std::thread::spawn(move || tx.send(crate::report(&options)));
                self.job = Some(rx);
                self.log = "Converting...".into();
            }
            egui::ScrollArea::vertical().show(ui, |ui| ui.label(&self.log));
        });
    }
}

pub fn start() -> Result<(), eframe::Error> {
    let app = App { file: pick(), dither: true, sound: Mode::Off, log: String::new(), job: None };
    let viewport = egui::ViewportBuilder::default().with_inner_size([520.0, 440.0]).with_icon(egui::IconData::default());
    eframe::run_native("MeowMeowSystem", eframe::NativeOptions { viewport, ..Default::default() }, Box::new(|_| Ok(Box::new(app))))
}
