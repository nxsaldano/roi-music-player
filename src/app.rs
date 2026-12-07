use std::sync::Mutex;
use std::time::Duration;
use std::collections::HashMap;

use eframe::egui;

use crate::autoplay;
use crate::local_player::LocalPlayer;
use crate::metadata::{self, TrackInfo};
use crate::music_source::MusicSource;
use crate::queue::Queue;
use crate::scanner;


pub struct RoiApp {
    source: Box<dyn MusicSource>,
    queue: Mutex<Queue>,
    error: String,
    volume: f32,
    seeking: Option<f32>, // seconds, while the user drags the progress bar
    cover: Option<egui::TextureHandle>,
    cover_path: Option<String>, // the song the current cover belongs to
    info: HashMap<String, TrackInfo>, // tags of each song, by path
}

impl RoiApp {
    pub fn new() -> Self {
        let player = LocalPlayer::new().expect("could not open the audio device");
        Self {
            source: Box::new(player),
            queue: Mutex::new(Queue::new()),
            error: String::new(),
            volume: 1.0,
            seeking: None,
            cover: None,
            cover_path: None,
            info: HashMap::new(),
        }
    }

    // Loads a song into the player, remembering the error text if it fails.
    fn load(&mut self, path: Option<String>) {
        if let Some(path) = path {
            self.error = match self.source.load(&path) {
                Ok(()) => String::new(),
                Err(e) => e.to_string(),
            };
        }
    }

    fn add_files(&mut self) {
        let Some(files) = rfd::FileDialog::new()
            .add_filter("Audio", &scanner::AUDIO_EXTENSIONS)
            .pick_files()
        else {
            return; // the user cancelled
        };

        let paths = files
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect();
        self.add_paths(paths);
    }

    fn add_folder(&mut self) {
        let Some(folder) = rfd::FileDialog::new().pick_folder() else {
            return; // the user cancelled
        };

        let paths = scanner::find_songs(&folder);
        if paths.is_empty() {
            self.error = "No songs found in that folder".to_string();
        } else {
            self.add_paths(paths);
        }
    }

    // Puts songs at the end of the queue. If nothing was playing,
    // the first of them starts.
    fn add_paths(&mut self, paths: Vec<String>) {
        // Read the tags of the new songs
        for path in &paths {
            self.info.insert(path.clone(), metadata::read_info(path));
        }

        let mut queue = self.queue.lock().unwrap();
        let first_new = queue.len();
        queue.add(paths);
        let to_load = if queue.current().is_none() {
            queue.select(first_new)
        } else {
            None
        };
        drop(queue); // release the lock before calling self.load
        self.load(to_load);
    }

    // Reloads the cover only when the song changed
    fn update_cover(&mut self, ctx: &egui::Context, path: Option<String>) {
        if path == self.cover_path {
            return;
        }
        self.cover = path
            .as_deref()
            .and_then(metadata::read_cover)
            .and_then(|bytes| decode_cover(&bytes))
            .map(|image| ctx.load_texture("cover", image, egui::TextureOptions::LINEAR));
        self.cover_path = path;
    }

    fn title(&self, path: &str) -> String {
        let Some(info) = self.info.get(path) else {
            return file_name(path).to_string();
        };
        match (&info.artist, &info.title) {
            (Some(artist), Some(title)) => format!("{artist} - {title}"),
            (None, Some(title)) => title.clone(),
            _ => file_name(path).to_string(),
        }
    }

    fn play(&mut self) {
        // If the song already ended, Play starts it again
        if self.source.is_finished() {
            let path = self.queue.lock().unwrap().current_path();
            self.load(path);
        }
        self.source.play();
    }
}

// util functions
// "C:\Music\song.mp3" -> "song.mp3"
fn file_name(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}

// 75.4 seconds -> "1:15"
fn format_time(seconds: f32) -> String {
    let total = seconds as u32;
    format!("{}:{:02}", total / 60, total % 60)
}

fn decode_cover(bytes: &[u8]) -> Option<egui::ColorImage> {
    let image = image::load_from_memory(bytes)
        .ok()?
        .thumbnail(512, 512)
        .to_rgba8();
    let size = [image.width() as usize, image.height() as usize];
    Some(egui::ColorImage::from_rgba_unmultiplied(
        size,
        image.as_raw(),
    ))
}

impl eframe::App for RoiApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        // Redraw at least every 250 ms, so auto-advance keeps running
        ui.ctx().request_repaint_after(Duration::from_millis(250));
        autoplay::advance_if_finished(self.source.as_ref(), &self.queue);

        // Copy what we need, so the lock isn't held while drawing
        let (tracks, current) = {
            let queue = self.queue.lock().unwrap();
            (queue.tracks(), queue.current())
        };

        let current_path = current.map(|i| tracks[i].clone());
        self.update_cover(ui.ctx(), current_path);

        ui.heading("Roi");

        let cover_size = egui::vec2(220.0, 220.0);
        match &self.cover {
            Some(texture) => {
                ui.add(
                    egui::Image::new(texture)
                        .fit_to_exact_size(cover_size)
                        .corner_radius(12.0),
                );
            }
            None => {
                let (rect, _) = ui.allocate_exact_size(cover_size, egui::Sense::hover());
                ui.painter()
                    .rect_filled(rect, 12.0, egui::Color32::from_gray(35));
            }
        }

        match current {
            Some(i) => {
                ui.label(self.title(&tracks[i]));
                if let Some(album) = self.info.get(&tracks[i]).and_then(|info| info.album.as_ref()) {
                    ui.weak(album);
                }
            }
            None => {
                ui.label("No song loaded");
            }
        }

        ui.horizontal(|ui| {
            if ui.button("Add files").clicked() {
                self.add_files();
            }
            if ui.button("Add folder").clicked() {
                self.add_folder();
            }
            if ui.button("Prev").clicked() {
                let path = self.queue.lock().unwrap().previous();
                self.load(path);
            }
            if ui.button("Play").clicked() {
                self.play();
            }
            if ui.button("Pause").clicked() {
                self.source.pause();
            }
            if ui.button("Next").clicked() {
                let path = self.queue.lock().unwrap().next();
                self.load(path);
            }
        });

        if !self.error.is_empty() {
            ui.colored_label(egui::Color32::LIGHT_RED, &self.error);
        }

        // ---- Progress bar ----
        let position = self.source.position().as_secs_f32();
        let duration = self.source.duration().map(|d| d.as_secs_f32());

        ui.horizontal(|ui| {
            let shown = self.seeking.unwrap_or(position);
            ui.label(format_time(shown));

            let mut value = shown;
            let response = ui.add_enabled(
                duration.is_some(),
                egui::Slider::new(&mut value, 0.0..=duration.unwrap_or(1.0)).show_value(false),
            );
            if response.changed() {
                self.seeking = Some(value);
            }
            // Seek once the user lets go (or after a plain click)
            if let Some(target) = self.seeking {
                if !response.dragged() {
                    self.seeking = None;
                    if let Err(e) = self.source.seek(Duration::from_secs_f32(target)) {
                        self.error = e.to_string();
                    }
                }
            }

            ui.label(duration.map_or("--:--".to_string(), format_time));
        });

        // ---- Volume ----
        ui.horizontal(|ui| {
            ui.label("Volume");
            let response = ui.add(egui::Slider::new(&mut self.volume, 0.0..=1.0).show_value(false));
            if response.changed() {
                self.source.set_volume(self.volume);
            }
        });

        ui.separator();

        let mut clicked = None;
        egui::ScrollArea::vertical().show(ui, |ui| {
            for (index, path) in tracks.iter().enumerate() {
                if ui
                    .selectable_label(Some(index) == current, self.title(path))
                    .clicked()
                {
                    clicked = Some(index);
                }
            }
        });
        if let Some(index) = clicked {
            let path = self.queue.lock().unwrap().select(index);
            self.load(path);
        }
    }
}
