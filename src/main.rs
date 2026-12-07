mod app;
mod autoplay;
mod local_player;
mod metadata;
mod music_source;
mod queue;
mod scanner;

use app::RoiApp;

fn main() -> eframe::Result {
    eframe::run_native(
        "Roi Music Player",
        eframe::NativeOptions::default(),
        Box::new(|_cc| Ok(Box::new(RoiApp::new()))),
    )
}