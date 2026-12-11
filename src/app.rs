use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::Duration;

use eframe::egui;
use serde::{Deserialize, Serialize};

use crate::autoplay;
use crate::covers::{self, Covers};
use crate::library::{self, Folder};
use crate::local_player::LocalPlayer;
use crate::metadata::{self, TrackInfo};
use crate::music_source::MusicSource;
use crate::palette;
use crate::queue::Queue;
use crate::scanner;
use crate::theme;
use crate::widgets::{self, ButtonStyle, Icon};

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

// The blurred cover behind the whole window. When the song changes,
// the new cover fades in over the old one.
struct Backdrop {
    current: Option<egui::TextureHandle>,
    previous: Option<egui::TextureHandle>,
    since: f64, // when the change happened
}

const BACKDROP_FADE_SECONDS: f64 = 0.8;

impl Backdrop {
    fn set(&mut self, ctx: &egui::Context, texture: Option<egui::TextureHandle>) {
        self.previous = self.current.take();
        self.current = texture;
        self.since = ctx.input(|i| i.time);
    }

    fn paint(&mut self, ui: &egui::Ui) {
        let rect = ui.ctx().content_rect();
        let painter = ui.painter();
        painter.rect_filled(rect, 0.0, theme::BACKGROUND);

        let now = ui.input(|i| i.time);
        let progress = ((now - self.since) / BACKDROP_FADE_SECONDS).clamp(0.0, 1.0) as f32;

        // The square picture is zoomed to cover the window (the extra is cropped)
        let aspect = rect.width() / rect.height();
        let uv = if aspect >= 1.0 {
            let margin = (1.0 - 1.0 / aspect) / 2.0;
            egui::Rect::from_min_max(egui::pos2(0.0, margin), egui::pos2(1.0, 1.0 - margin))
        } else {
            let margin = (1.0 - aspect) / 2.0;
            egui::Rect::from_min_max(egui::pos2(margin, 0.0), egui::pos2(1.0 - margin, 1.0))
        };

        if let Some(previous) = &self.previous {
            // If there is no new cover, the old one fades out
            let alpha = if self.current.is_some() {
                1.0
            } else {
                1.0 - progress
            };
            painter.image(
                previous.id(),
                rect,
                uv,
                egui::Color32::WHITE.gamma_multiply(alpha),
            );
        }
        if let Some(current) = &self.current {
            painter.image(
                current.id(),
                rect,
                uv,
                egui::Color32::WHITE.gamma_multiply(progress),
            );
        }
        painter.rect_filled(rect, 0.0, theme::BACKDROP_DIM);

        if progress < 1.0 {
            ui.ctx().request_repaint();
        } else {
            self.previous = None;
        }
    }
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
    covers: Covers,             // small covers for the grid
    browse: Vec<String>,        // keys of the groups we went into (empty: the top)
    backdrop: Backdrop,
    applied_accent: egui::Color32, // the accent the egui style was last updated with
}

impl RoiApp {
    pub fn new(ctx: &egui::Context, storage: Option<&dyn eframe::Storage>) -> Self {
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
            covers: Covers::new(
                ctx,
                eframe::storage_dir("Roi Music Player").map(|dir| dir.join("covers")),
            ),
            browse: Vec::new(),
            backdrop: Backdrop {
                current: None,
                previous: None,
                since: f64::MIN,
            },
            applied_accent: theme::DEFAULT_ACCENT,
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

    // Reloads the cover only when the song changed. The cover also gives
    // the window its blurred background and its accent color.
    fn update_cover(&mut self, ctx: &egui::Context, path: Option<String>) {
        if path == self.cover_path {
            return;
        }
        let look = path
            .as_deref()
            .and_then(metadata::read_cover)
            .and_then(|bytes| palette::analyze(&bytes));

        match look {
            Some(look) => {
                self.cover =
                    Some(ctx.load_texture("cover", look.cover, egui::TextureOptions::LINEAR));
                let backdrop =
                    ctx.load_texture("backdrop", look.backdrop, egui::TextureOptions::LINEAR);
                self.backdrop.set(ctx, Some(backdrop));
                theme::set_accent(ctx, look.accent.unwrap_or(theme::DEFAULT_ACCENT));
            }
            None => {
                self.cover = None;
                self.backdrop.set(ctx, None);
                theme::set_accent(ctx, theme::DEFAULT_ACCENT);
            }
        }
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
                    // Reserve the height of the tallest button first,
                    // or the small ones sit too high
                    ui.set_min_height(44.0);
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
            if widgets::button(ui, "Add folder", ButtonStyle::Flat).clicked() {
                self.add_folder();
            }
            if widgets::button(ui, "Add files", ButtonStyle::Flat).clicked() {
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

        ui.add_space(6.0);

        if self.songs.is_empty() {
            ui.label("Add a folder to build your library.");
            return;
        }

        // If the folder we were in disappeared (the library changed), go back to the top
        if self
            .browse
            .last()
            .is_some_and(|key| self.library.find(key).is_none())
        {
            self.browse.clear();
        }
        let current = match self.browse.last() {
            Some(key) => self.library.find(key).unwrap_or(&self.library),
            None => &self.library,
        };

        // Where we are, and a way back
        if !self.browse.is_empty() {
            ui.horizontal(|ui| {
                if widgets::button(ui, "< Back", ButtonStyle::Flat).clicked() {
                    self.browse.pop();
                }
                ui.label(egui::RichText::new(&current.name).strong());
            });
            ui.add_space(4.0);
        }

        // What the grid shows: a folder holding only songs is one album;
        // otherwise its loose songs (if any) and its subfolders
        struct Entry<'a> {
            folder: &'a Folder,
            loose: bool, // "the songs right in this folder"
        }
        let mut entries = Vec::new();
        if current.folders.is_empty() {
            entries.push(Entry {
                folder: current,
                loose: false,
            });
        } else {
            if current.is_album() {
                entries.push(Entry {
                    folder: current,
                    loose: true,
                });
            }
            entries.extend(current.folders.iter().map(|folder| Entry {
                folder,
                loose: false,
            }));
        }

        // How many tiles fit in a row
        const MIN_TILE: f32 = 120.0;
        const GAP: f32 = 12.0;
        let width = ui.available_width() - 14.0; // room for the scroll bar
        let columns = (((width + GAP) / (MIN_TILE + GAP)) as usize).max(1);
        let tile_width = (width - GAP * (columns - 1) as f32) / columns as f32;
        let rows = entries.len().div_ceil(columns);

        let mut open = None; // an album was clicked
        let mut enter = None; // a group was clicked
        let mut play = None; // an album was double clicked

        ui.spacing_mut().item_spacing = egui::vec2(GAP, GAP);
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show_rows(ui, tile_width + 40.0, rows, |ui, visible_rows| {
                for row in visible_rows {
                    ui.horizontal(|ui| {
                        for entry in entries.iter().skip(row * columns).take(columns) {
                            let folder = entry.folder;
                            let is_album = entry.loose || folder.folders.is_empty();
                            let art = if is_album {
                                self.covers.album_art(folder)
                            } else {
                                self.covers.group_art(folder)
                            };
                            let (title, count) = if entry.loose {
                                ("Songs in this folder".to_string(), folder.songs.len())
                            } else {
                                (folder.name.clone(), folder.song_count())
                            };
                            let selected =
                                is_album && self.open_album.as_deref() == Some(folder.key.as_str());

                            let response = ui
                                .push_id((&folder.key, entry.loose), |ui| {
                                    widgets::tile(
                                        ui,
                                        tile_width,
                                        selected,
                                        &title,
                                        &format!("{count} songs"),
                                        |ui, rect| {
                                            covers::paint(ui, rect, &art);
                                        },
                                    )
                                })
                                .inner;

                            if response.clicked() {
                                if is_album {
                                    open = Some(folder.key.clone());
                                } else {
                                    enter = Some(folder.key.clone());
                                }
                            }
                            if is_album && response.double_clicked() {
                                play = Some(folder.songs.clone());
                            }
                        }
                    });
                }
            });

        if let Some(key) = enter {
            self.browse.push(key);
        }
        if let Some(key) = open {
            self.open_album = Some(key);
        }
        if let Some(songs) = play {
            self.play_songs(songs, 0);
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
        let art = self.covers.album_art(folder);

        ui.add_space(18.0);
        ui.horizontal_top(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(150.0), egui::Sense::hover());
            covers::paint(ui, rect, &art);

            ui.vertical(|ui| {
                ui.add_space(30.0);
                ui.label(egui::RichText::new(name).size(32.0).strong());
                ui.add_space(2.0);
                ui.label(
                    egui::RichText::new(format!("{} songs", songs.len())).color(theme::TEXT_MUTED),
                );
                ui.add_space(10.0);
                if widgets::button(ui, "Play", ButtonStyle::Accent).clicked() {
                    self.play_songs(songs.clone(), 0);
                }
            });
        });
        ui.add_space(14.0);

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
                    let text = format!("{:>2}.  {}", index + 1, self.song_name(path));
                    let is_selected = self.selected_song.as_ref() == Some(path);
                    let is_playing = Some(path.as_str()) == playing;
                    let response = widgets::row(ui, &text, is_selected, is_playing);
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

        // Small covers: receive the new ones, drop the unused
        self.covers.update(ui.ctx());

        // The progress bar and selections use egui's own colors: keep them on the accent
        let accent = theme::accent(ui.ctx());
        if accent != self.applied_accent {
            self.applied_accent = accent;
            let selected = theme::selected(ui.ctx());
            ui.ctx()
                .global_style_mut(|style| style.visuals.selection.bg_fill = selected);
        }

        self.backdrop.paint(ui);

        let frame = |fill, margin: i8| {
            egui::Frame::new()
                .fill(fill)
                .inner_margin(egui::Margin::symmetric(margin, 10))
        };

        egui::Panel::bottom("player_bar")
            .frame(frame(theme::GLASS_BAR, 16))
            .show(ui, |ui| {
                self.player_bar(ui, playing.as_deref());
            });
        egui::Panel::left("library_panel")
            .default_size(420.0)
            .frame(frame(theme::GLASS_SIDEBAR, 14))
            .show(ui, |ui| {
                self.library_panel(ui);
            });
        egui::CentralPanel::default()
            .frame(frame(theme::GLASS_MAIN, 28))
            .show(ui, |ui| {
                self.album_view(ui, playing.as_deref());
            });
    }
}
