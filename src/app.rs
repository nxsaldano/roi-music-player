use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::Duration;

use eframe::egui;
use serde::{Deserialize, Serialize};

use crate::autoplay;
use crate::library::{self, Folder};
use crate::local_player::LocalPlayer;
use crate::metadata::{self, TrackInfo};
use crate::music_source::MusicSource;
use crate::queue::Queue;
use crate::scanner;
use crate::theme;
use crate::widgets::{self, Icon};

// Where eframe keeps our saved data
const SAVE_KEY: &str = "roi_state";

// What we remember between sessions
#[derive(Serialize, Deserialize)]
struct SavedState {
    tracks: Vec<String>, // every song in the library
    info: HashMap<String, TrackInfo>,
    volume: f32,
}

// What the background threads send back to the window
enum Message {
    Scanned(Vec<String>),    // a folder scan finished: here are its songs
    Tags(String, TrackInfo), // the tags of one song were read
}

pub struct RoiApp {
    source: Box<dyn MusicSource>,
    queue: Mutex<Queue>, // what is playing now: the album being played
    error: String,
    volume: f32,
    seeking: Option<f32>, // seconds, while the user drags the progress bar
    cover: Option<egui::TextureHandle>,
    cover_path: Option<String>, // the song the current cover belongs to
    info: HashMap<String, TrackInfo>, // tags of each song, by path
    sender: Sender<Message>,    // given to the background threads
    receiver: Receiver<Message>, // messages arriving from them
    scanning: bool,             // a folder is being searched
    tags_total: usize,          // songs whose tags are being read...
    tags_done: usize,           // ...and how many are finished
    songs: Vec<String>,         // every song in the library
    library: Folder,            // the same songs, as a tree of folders
    open_album: Option<String>, // key of the album shown in the middle
    selected_song: Option<String>, // the highlighted song (path)
    paused: bool,               // the user pressed Pause
}

impl RoiApp {
    pub fn new(storage: Option<&dyn eframe::Storage>) -> Self {
        let player = LocalPlayer::new().expect("could not open the audio device");
        let (sender, receiver) = mpsc::channel();

        // Bring back what we saved last time, if anything
        let saved: Option<SavedState> = storage.and_then(|s| eframe::get_value(s, SAVE_KEY));
        let volume = saved.as_ref().map_or(1.0, |s| s.volume);
        player.set_volume(volume);

        let mut songs = Vec::new();
        let mut info = HashMap::new();
        if let Some(saved) = saved {
            songs = saved.tracks;
            info = saved.info;
        }

        Self {
            source: Box::new(player),
            queue: Mutex::new(Queue::new()),
            error: String::new(),
            volume,
            seeking: None,
            cover: None,
            cover_path: None,
            info,
            sender,
            receiver,
            scanning: false,
            tags_total: 0,
            tags_done: 0,
            library: library::build(&songs),
            songs,
            open_album: None,
            selected_song: None,
            paused: false,
        }
    }

    // Loads a song into the player, remembering the error text if it fails.
    fn load(&mut self, path: Option<String>) {
        if let Some(path) = path {
            self.error = match self.source.load(&path) {
                Ok(()) => {
                    self.paused = false;
                    String::new()
                }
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
        self.add_songs(paths);
    }

    fn add_folder(&mut self) {
        let Some(folder) = rfd::FileDialog::new().pick_folder() else {
            return; // the user cancelled
        };

        // Searching a big folder on a slow disk takes a while,
        // so it happens on a background thread
        self.scanning = true;
        let sender = self.sender.clone();
        thread::spawn(move || {
            let paths = scanner::find_songs(&folder);
            let _ = sender.send(Message::Scanned(paths));
        });
    }

    // Adds songs to the library (the ones it doesn't have yet)
    fn add_songs(&mut self, paths: Vec<String>) {
        let new: Vec<String> = {
            let known: HashSet<&String> = self.songs.iter().collect();
            paths.into_iter().filter(|p| !known.contains(p)).collect()
        };
        if new.is_empty() {
            return;
        }

        // Read the tags in the background, so the window doesn't freeze.
        // Songs whose tags we already know (from last time) are skipped.
        let to_read: Vec<String> = new
            .iter()
            .filter(|path| !self.info.contains_key(*path))
            .cloned()
            .collect();
        self.tags_total += to_read.len();
        let sender = self.sender.clone();
        thread::spawn(move || {
            for path in to_read {
                let info = metadata::read_info(&path);
                if sender.send(Message::Tags(path, info)).is_err() {
                    break; // the window was closed
                }
            }
        });

        self.songs.extend(new);
        self.library = library::build(&self.songs);
    }

    // Replaces what is playing with these songs, starting at `start`
    fn play_songs(&mut self, songs: Vec<String>, start: usize) {
        let path = {
            let mut queue = self.queue.lock().unwrap();
            *queue = Queue::new();
            queue.add(songs);
            queue.select(start)
        };
        self.load(path);
    }

    // The songs of the album open in the middle
    fn open_album_songs(&self) -> Vec<String> {
        let Some(key) = &self.open_album else {
            return Vec::new();
        };
        match self.library.find(key) {
            Some(folder) => folder.songs.clone(),
            None => Vec::new(),
        }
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

    // Just the song's own name, for the list inside an album
    fn song_name(&self, path: &str) -> String {
        match self.info.get(path).and_then(|info| info.title.clone()) {
            Some(title) => title,
            None => file_name(path).to_string(),
        }
    }

    fn play(&mut self) {
        let nothing_started = self.queue.lock().unwrap().current().is_none();
        if nothing_started {
            // E.g. right after opening the app: play the open album,
            // starting at the highlighted song
            let songs = self.open_album_songs();
            let start = self
                .selected_song
                .as_ref()
                .and_then(|path| songs.iter().position(|s| s == path))
                .unwrap_or(0);
            self.play_songs(songs, start);
            return;
        }

        // If the song already ended, Play starts it again
        if self.source.is_finished() {
            let path = self.queue.lock().unwrap().current_path();
            self.load(path);
        }
        self.source.play();
        self.paused = false;
    }

    // ---- The three areas of the window ----

    fn player_bar(&mut self, ui: &mut egui::Ui, playing: Option<&str>) {
        let is_playing = playing.is_some() && !self.paused && !self.source.is_finished();

        ui.columns(3, |columns| {
            // ---- Left: cover and song ----
            columns[0].horizontal(|ui| {
                let cover_size = egui::vec2(56.0, 56.0);
                match &self.cover {
                    Some(texture) => {
                        ui.add(
                            egui::Image::new(texture)
                                .fit_to_exact_size(cover_size)
                                .corner_radius(6.0),
                        );
                    }
                    None => {
                        let (rect, _) = ui.allocate_exact_size(cover_size, egui::Sense::hover());
                        ui.painter().rect_filled(rect, 6.0, theme::HOVER);
                    }
                }

                ui.vertical(|ui| {
                    ui.add_space(4.0);
                    match playing {
                        Some(path) => {
                            let name = self.song_name(path);
                            ui.label(egui::RichText::new(name).strong());
                            let info = self.info.get(path);
                            let detail = match (
                                info.and_then(|i| i.artist.as_ref()),
                                info.and_then(|i| i.album.as_ref()),
                            ) {
                                (Some(artist), Some(album)) => format!("{artist} - {album}"),
                                (Some(artist), None) => artist.clone(),
                                (None, Some(album)) => album.clone(),
                                (None, None) => String::new(),
                            };
                            ui.label(
                                egui::RichText::new(detail)
                                    .color(theme::TEXT_MUTED)
                                    .size(12.5),
                            );
                        }
                        None => {
                            ui.label(
                                egui::RichText::new("Nothing playing").color(theme::TEXT_MUTED),
                            );
                        }
                    }
                    if !self.error.is_empty() {
                        ui.colored_label(egui::Color32::LIGHT_RED, &self.error);
                    }
                });
            });

            // ---- Middle: controls and progress ----
            columns[1].vertical(|ui| {
                ui.horizontal(|ui| {
                    // Centered: the three buttons are 32 + 44 + 32 wide, plus gaps
                    let buttons_width = 32.0 + 44.0 + 32.0 + 2.0 * ui.spacing().item_spacing.x;
                    ui.add_space(((ui.available_width() - buttons_width) / 2.0).max(0.0));

                    if widgets::icon_button(ui, Icon::Previous, 32.0, false).clicked() {
                        let path = self.queue.lock().unwrap().previous();
                        self.load(path);
                    }
                    let main_icon = if is_playing { Icon::Pause } else { Icon::Play };
                    if widgets::icon_button(ui, main_icon, 44.0, true).clicked() {
                        if is_playing {
                            self.source.pause();
                            self.paused = true;
                        } else {
                            self.play();
                        }
                    }
                    if widgets::icon_button(ui, Icon::Next, 32.0, false).clicked() {
                        let path = self.queue.lock().unwrap().next();
                        self.load(path);
                    }
                });

                // Progress
                let position = self.source.position().as_secs_f32();
                let duration = self.source.duration().map(|d| d.as_secs_f32());

                ui.horizontal(|ui| {
                    let shown = self.seeking.unwrap_or(position);
                    let small = |text: String| {
                        egui::RichText::new(text)
                            .color(theme::TEXT_MUTED)
                            .size(12.0)
                    };

                    ui.label(small(format_time(shown)));
                    let width = (ui.available_width() - 48.0).max(50.0);
                    let (response, moved) = widgets::thin_bar(
                        ui,
                        shown,
                        duration.unwrap_or(1.0),
                        width,
                        duration.is_some(),
                    );
                    if moved.is_some() {
                        self.seeking = moved;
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
                    ui.label(small(duration.map_or("--:--".to_string(), format_time)));
                });
            });

            // ---- Right: volume ----
            columns[2].with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let (_, moved) = widgets::thin_bar(ui, self.volume, 1.0, 110.0, true);
                if let Some(volume) = moved {
                    self.volume = volume;
                    self.source.set_volume(volume);
                }
                ui.label(
                    egui::RichText::new("Volume")
                        .color(theme::TEXT_MUTED)
                        .size(12.5),
                );
            });
        });
    }

    fn library_panel(&mut self, ui: &mut egui::Ui) {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui.button("Add folder").clicked() {
                self.add_folder();
            }
            if ui.button("Add files").clicked() {
                self.add_files();
            }
        });

        if self.scanning {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Searching the folder...");
            });
        }
        if self.tags_total > 0 {
            let done = self.tags_done as f32 / self.tags_total as f32;
            ui.add(egui::ProgressBar::new(done).text(format!(
                "Reading song info: {} / {}",
                self.tags_done, self.tags_total
            )));
        }

        ui.separator();

        if self.songs.is_empty() {
            ui.label("Add a folder to build your library.");
            return;
        }

        let mut clicked = None;
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                show_folder(
                    ui,
                    &self.library,
                    self.open_album.as_deref(),
                    &mut clicked,
                    true,
                );
            });
        if clicked.is_some() {
            self.open_album = clicked;
        }
    }

    fn album_view(&mut self, ui: &mut egui::Ui, playing: Option<&str>) {
        let Some(folder) = self
            .open_album
            .as_ref()
            .and_then(|key| self.library.find(key))
        else {
            ui.add_space(20.0);
            ui.label("Pick an album on the left.");
            return;
        };
        let name = folder.name.clone();
        let songs = folder.songs.clone();

        ui.add_space(18.0);
        ui.label(egui::RichText::new(name).size(32.0).strong());
        ui.add_space(2.0);
        ui.label(egui::RichText::new(format!("{} songs", songs.len())).color(theme::TEXT_MUTED));
        ui.add_space(8.0);
        let play_button = egui::Button::new(
            egui::RichText::new("Play")
                .color(egui::Color32::BLACK)
                .strong(),
        )
        .fill(theme::ACCENT)
        .corner_radius(18.0)
        .min_size(egui::vec2(110.0, 36.0));
        if ui.add(play_button).clicked() {
            self.play_songs(songs.clone(), 0);
        }
        ui.add_space(12.0);

        // Click selects, double click plays
        let mut new_selection = None;
        let mut to_play = None;

        // Only the rows that are visible get drawn
        let row_height = ui.spacing().interact_size.y;
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show_rows(ui, row_height, songs.len(), |ui, rows| {
                for index in rows {
                    let path = &songs[index];
                    let mut text =
                        egui::RichText::new(format!("{:>2}.  {}", index + 1, self.song_name(path)));
                    if Some(path.as_str()) == playing {
                        // The song that is playing
                        text = text.strong().color(theme::ACCENT);
                    }

                    let is_selected = self.selected_song.as_ref() == Some(path);
                    let response = ui.selectable_label(is_selected, text);
                    if response.clicked() {
                        new_selection = Some(path.clone());
                    }
                    if response.double_clicked() {
                        to_play = Some(index);
                    }
                }
            });

        if new_selection.is_some() {
            self.selected_song = new_selection;
        }
        if let Some(index) = to_play {
            self.play_songs(songs, index);
        }
    }
}

// Draws a folder of the library: groups open and close, albums can be clicked
fn show_folder(
    ui: &mut egui::Ui,
    folder: &Folder,
    open: Option<&str>,
    clicked: &mut Option<String>,
    start_open: bool,
) {
    let label = format!("{} ({})", folder.name, folder.song_count());

    if folder.folders.is_empty() {
        // An album: a plain row
        if ui
            .selectable_label(open == Some(folder.key.as_str()), label)
            .clicked()
        {
            *clicked = Some(folder.key.clone());
        }
        return;
    }

    egui::CollapsingHeader::new(label)
        .id_salt(&folder.key)
        .default_open(start_open)
        .show(ui, |ui| {
            if folder.is_album() {
                // A folder with both songs and subfolders
                let text = format!("Songs in this folder ({})", folder.songs.len());
                if ui
                    .selectable_label(open == Some(folder.key.as_str()), text)
                    .clicked()
                {
                    *clicked = Some(folder.key.clone());
                }
            }
            for child in &folder.folders {
                show_folder(ui, child, open, clicked, false);
            }
        });
}

// Decodes image bytes and shrinks them to at most 512x512 pixels,
// so a huge embedded cover doesn't waste memory.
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

// 75.4 seconds -> "1:15"
fn format_time(seconds: f32) -> String {
    let total = seconds as u32;
    format!("{}:{:02}", total / 60, total % 60)
}

// "C:\Music\song.mp3" -> "song.mp3"
fn file_name(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}

impl eframe::App for RoiApp {
    // eframe calls this every 30 seconds and when the window closes
    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        let state = SavedState {
            tracks: self.songs.clone(),
            info: self.info.clone(),
            volume: self.volume,
        };
        eframe::set_value(storage, SAVE_KEY, &state);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        // Redraw at least every 250 ms, so auto-advance keeps running
        ui.ctx().request_repaint_after(Duration::from_millis(250));
        autoplay::advance_if_finished(self.source.as_ref(), &self.queue);

        // Collect what the background threads have sent
        while let Ok(message) = self.receiver.try_recv() {
            match message {
                Message::Scanned(paths) => {
                    self.scanning = false;
                    if paths.is_empty() {
                        self.error = "No songs found in that folder".to_string();
                    } else {
                        self.add_songs(paths);
                    }
                }
                Message::Tags(path, info) => {
                    self.info.insert(path, info);
                    self.tags_done += 1;
                    if self.tags_done >= self.tags_total {
                        self.tags_done = 0;
                        self.tags_total = 0;
                    }
                }
            }
        }

        let playing = self.queue.lock().unwrap().current_path();
        self.update_cover(ui.ctx(), playing.clone());

        let frame = |fill, margin: i8| {
            egui::Frame::new()
                .fill(fill)
                .inner_margin(egui::Margin::symmetric(margin, 10))
        };

        egui::Panel::bottom("player_bar")
            .frame(frame(theme::BAR, 16))
            .show(ui, |ui| {
                self.player_bar(ui, playing.as_deref());
            });
        egui::Panel::left("library_panel")
            .default_size(320.0)
            .frame(frame(theme::SIDEBAR, 14))
            .show(ui, |ui| {
                self.library_panel(ui);
            });
        egui::CentralPanel::default()
            .frame(frame(theme::BACKGROUND, 28))
            .show(ui, |ui| {
                self.album_view(ui, playing.as_deref());
            });
    }
}
