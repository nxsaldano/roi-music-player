mod app;
mod autoplay;
mod covers;
mod library;
mod local_player;
mod metadata;
mod music_source;
mod palette;
mod queue;
mod scanner;
mod theme;
mod widgets;

use app::RoiApp;
use eframe::egui;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1100.0, 700.0]),
        ..Default::default()
    };

    eframe::run_native(
        "Roi Music Player",
        options,
        Box::new(|cc| {
            theme::apply(&cc.egui_ctx);
            Ok(Box::new(RoiApp::new(&cc.egui_ctx, cc.storage)))
        }),
    )
}
