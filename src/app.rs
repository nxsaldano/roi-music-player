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
use crate::queue::{Queue, RepeatMode};
use crate::scanner;
use crate::theme;
use crate::widgets::{self, ButtonStyle, Icon};

// Where eframe keeps our saved data
const SAVE_KEY: &str = "roi_state";

// What we remember between sessions
#[derive(Serialize, Deserialize)]
struct SavedState {
    tracks: Vec<String>, // every song in the library
    #[serde(default)]
    roots: Vec<String>, // folders added with "Add folder", for rescanning
    info: HashMap<String, TrackInfo>,
    volume: f32,
    #[serde(default)]
    shuffle: bool,
    #[serde(default)]
    repeat: RepeatMode,
}

// What the background threads send back to the window
enum Message {
    Scanned(Vec<String>),         // a folder scan finished: here are its songs
    Rescanned(Vec<String>),       // a full library rescan finished
    Tags(u64, String, TrackInfo), // the tags of one song were read (with generation)
    Duration(String, u32),        // the length of one song, in seconds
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
    tags_generation: u64,       // bumped on Clear so old tag threads are ignored
    songs: Vec<String>,         // every song in the library
    roots: Vec<String>,         // watched folders for rescanning
    library: Folder,            // the same songs, as a tree of folders
    open_album: Option<String>, // key of the album shown in the middle
    selected_song: Option<String>, // the highlighted song (path)
    paused: bool,               // the user pressed Pause
    shuffle: bool,
    repeat: RepeatMode,
    confirm_clear: bool, // waiting for confirmation before clearing library
    filter: String,      // what is typed in the search box
    focus_search: bool,  // Ctrl+F was pressed: put the cursor in the search box
    duration_requested: HashSet<String>, // songs whose length is being (or was) read
    mute_restore: Option<f32>, // the volume to bring back when un-muting (None: not muted)
    covers: Covers,      // small covers for the grid
    browse: Vec<String>, // keys of the groups we went into (empty: the top)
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
        let mut roots = Vec::new();
        let mut info = HashMap::new();
        let mut shuffle = false;
        let mut repeat = RepeatMode::Off;
        if let Some(saved) = saved {
            songs = saved.tracks;
            roots = saved.roots;
            info = saved.info;
            shuffle = saved.shuffle;
            repeat = saved.repeat;
        }

        let mut initial_queue = Queue::new();
        initial_queue.set_shuffle(shuffle);
        initial_queue.set_repeat(repeat);

        Self {
            source: Box::new(player),
            queue: Mutex::new(initial_queue),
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
            tags_generation: 0,
            library: library::build(&songs),
            songs,
            roots,
            open_album: None,
            selected_song: None,
            paused: false,
            shuffle,
            repeat,
            confirm_clear: false,
            filter: String::new(),
            focus_search: false,
            duration_requested: HashSet::new(),
            mute_restore: None,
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

        let root = folder.to_string_lossy().into_owned();
        let already_tracked = self.roots.iter().any(|existing| {
            if cfg!(windows) {
                existing.eq_ignore_ascii_case(&root)
            } else {
                existing == &root
            }
        });
        if !already_tracked {
            self.roots.push(root);
        }

        // Searching a big folder on a slow disk takes a while,
        // so it happens on a background thread
        self.scanning = true;
        self.confirm_clear = false;
        let sender = self.sender.clone();
        thread::spawn(move || {
            let paths = scanner::find_songs(&folder);
            let _ = sender.send(Message::Scanned(paths));
        });
    }

    fn rescan(&mut self) {
        if self.scanning {
            return;
        }
        self.scanning = true;
        self.confirm_clear = false;
        self.error.clear();
        let roots = self.roots.clone();
        let existing = self.songs.clone();
        let sender = self.sender.clone();
        thread::spawn(move || {
            let paths = scanner::rescan(&roots, &existing);
            let _ = sender.send(Message::Rescanned(paths));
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

        self.read_missing_tags(&new);
        self.songs.extend(new);
        self.rebuild_library();
    }

    // Reads tags in the background for songs we don't have info for yet.
    fn read_missing_tags(&mut self, paths: &[String]) {
        let to_read: Vec<String> = paths
            .iter()
            .filter(|path| !self.info.contains_key(*path))
            .cloned()
            .collect();
        if to_read.is_empty() {
            return;
        }
        self.tags_total += to_read.len();
        let generation = self.tags_generation;
        let sender = self.sender.clone();
        thread::spawn(move || {
            for path in to_read {
                let info = metadata::read_info(&path);
                if sender.send(Message::Tags(generation, path, info)).is_err() {
                    break; // the window was closed
                }
            }
        });
    }

    fn apply_rescan(&mut self, paths: Vec<String>) {
        let valid: HashSet<String> = paths.iter().cloned().collect();
        let removed: HashSet<String> = self
            .songs
            .iter()
            .filter(|p| !valid.contains(*p))
            .cloned()
            .collect();

        let current_removed = self.queue.lock().unwrap().remove_paths(&removed);
        if current_removed {
            self.stop_playback();
        }

        self.info.retain(|path, _| valid.contains(path));
        self.read_missing_tags(&paths);
        self.songs = paths;
        self.rebuild_library();
    }

    fn remove_songs(&mut self, paths: &[String]) {
        let removed: HashSet<String> = paths.iter().cloned().collect();
        if removed.is_empty() {
            return;
        }
        self.songs.retain(|p| !removed.contains(p));
        self.info.retain(|p, _| !removed.contains(p));
        self.roots.retain(|root| {
            self.songs
                .iter()
                .any(|song| scanner::is_under_root(song, root))
        });

        let current_removed = self.queue.lock().unwrap().remove_paths(&removed);
        if current_removed {
            self.stop_playback();
        }
        self.rebuild_library();
    }

    fn clear_library(&mut self) {
        self.songs.clear();
        self.roots.clear();
        self.info.clear();
        self.duration_requested.clear();
        self.tags_total = 0;
        self.tags_done = 0;
        self.tags_generation += 1;
        self.confirm_clear = false;
        self.stop_playback();
        self.rebuild_library();
    }

    fn new_queue(&self) -> Queue {
        let mut queue = Queue::new();
        queue.set_shuffle(self.shuffle);
        queue.set_repeat(self.repeat);
        queue
    }

    fn stop_playback(&mut self) {
        self.source.stop();
        *self.queue.lock().unwrap() = self.new_queue();
        self.paused = false;
        self.seeking = None;
        self.error.clear();
    }

    fn rebuild_library(&mut self) {
        self.library = library::build(&self.songs);
        if self
            .open_album
            .as_ref()
            .is_some_and(|key| self.library.find(key).is_none())
        {
            self.open_album = None;
        }
        if self
            .selected_song
            .as_ref()
            .is_some_and(|path| !self.songs.iter().any(|s| s == path))
        {
            self.selected_song = None;
        }
        if self
            .browse
            .last()
            .is_some_and(|key| self.library.find(key).is_none())
        {
            self.browse.clear();
        }
        self.covers.clear();
    }

    // Replaces what is playing with these songs. When `start` is None and
    // shuffle is on, picks a random first track.
    fn play_songs(&mut self, songs: Vec<String>, start: Option<usize>) {
        let fresh = self.new_queue();
        let path = {
            let mut queue = self.queue.lock().unwrap();
            *queue = fresh;
            queue.add(songs);
            match start {
                Some(index) => queue.select(index),
                None if self.shuffle => queue.start_shuffled(),
                None => queue.select(0),
            }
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
                .and_then(|path| songs.iter().position(|s| s == path));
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

    // Reads the length of these songs in the background
    fn request_durations(&mut self, paths: Vec<String>) {
        if paths.is_empty() {
            return;
        }
        self.duration_requested.extend(paths.iter().cloned());
        let sender = self.sender.clone();
        thread::spawn(move || {
            for path in paths {
                if let Some(seconds) = metadata::read_duration(&path) {
                    if sender.send(Message::Duration(path, seconds)).is_err() {
                        break; // the window was closed
                    }
                }
            }
        });
    }

    // Moves the playback position forward (or back, if negative)
    fn seek_by(&mut self, seconds: f32) {
        if self.queue.lock().unwrap().current().is_none() {
            return;
        }
        let mut target = (self.source.position().as_secs_f32() + seconds).max(0.0);
        if let Some(duration) = self.source.duration() {
            target = target.min(duration.as_secs_f32());
        }
        if let Err(e) = self.source.seek(Duration::from_secs_f32(target)) {
            self.error = e.to_string();
        }
    }

    fn change_volume(&mut self, delta: f32) {
        self.mute_restore = None;
        self.volume = (self.volume + delta).clamp(0.0, 1.0);
        self.source.set_volume(self.volume);
    }

    fn toggle_mute(&mut self) {
        match self.mute_restore.take() {
            Some(before) => self.volume = before,
            None => {
                self.mute_restore = Some(self.volume);
                self.volume = 0.0;
            }
        }
        self.source.set_volume(self.volume);
    }

    // Keyboard shortcuts. Each key is "consumed" when used, so a button that
    // still has focus doesn't also react to it.
    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        use egui::{Key, Modifiers};
        let pressed =
            |modifiers: Modifiers, key: Key| ctx.input_mut(|i| i.consume_key(modifiers, key));

        if pressed(Modifiers::COMMAND, Key::F) {
            self.focus_search = true;
        }
        // While typing in a text box, the other keys belong to it
        if ctx.egui_wants_keyboard_input() {
            return;
        }

        if pressed(Modifiers::NONE, Key::Space) {
            let something_loaded = self.queue.lock().unwrap().current().is_some();
            if something_loaded && !self.paused && !self.source.is_finished() {
                self.source.pause();
                self.paused = true;
            } else {
                self.play();
            }
        }
        // Ctrl+arrows must be checked before the plain arrows
        if pressed(Modifiers::COMMAND, Key::ArrowRight) {
            let path = self.queue.lock().unwrap().next();
            self.load(path);
        }
        if pressed(Modifiers::COMMAND, Key::ArrowLeft) {
            let path = self.queue.lock().unwrap().previous();
            self.load(path);
        }
        if pressed(Modifiers::NONE, Key::ArrowRight) {
            self.seek_by(5.0);
        }
        if pressed(Modifiers::NONE, Key::ArrowLeft) {
            self.seek_by(-5.0);
        }
        if pressed(Modifiers::NONE, Key::ArrowUp) {
            self.change_volume(0.05);
        }
        if pressed(Modifiers::NONE, Key::ArrowDown) {
            self.change_volume(-0.05);
        }
        if pressed(Modifiers::NONE, Key::M) {
            self.toggle_mute();
        }
    }

    // ---- The three areas of the window ----

    fn player_bar(&mut self, ui: &mut egui::Ui, playing: Option<&str>) {
        let is_playing = playing.is_some() && !self.paused && !self.source.is_finished();

        const MAIN_BUTTON: f32 = 34.0;
        const SIDE_BUTTON: f32 = 28.0;
        const BAR_HEIGHT: f32 = 56.0;
        const TIME_WIDTH: f32 = 36.0;

        let total_width = ui.available_width();
        let gap = 16.0;
        let center_width = (total_width * 0.44).clamp(260.0, 680.0).min(total_width);
        let side_width = ((total_width - center_width - gap * 2.0) / 2.0).max(0.0);

        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;

            // ---- Left: cover and song ----
            place_box(
                ui,
                egui::vec2(side_width, BAR_HEIGHT),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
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
                            let (rect, _) =
                                ui.allocate_exact_size(cover_size, egui::Sense::hover());
                            ui.painter().rect_filled(rect, 6.0, theme::HOVER);
                        }
                    }

                    ui.vertical(|ui| {
                        match playing {
                            Some(path) => {
                                let name = self.song_name(path);
                                ui.add(
                                    egui::Label::new(egui::RichText::new(name).strong()).truncate(),
                                );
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
                                if !detail.is_empty() {
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(detail)
                                                .color(theme::TEXT_MUTED)
                                                .size(12.5),
                                        )
                                        .truncate(),
                                    );
                                }
                            }
                            None => {
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new("Nothing playing")
                                            .color(theme::TEXT_MUTED),
                                    )
                                    .truncate(),
                                );
                            }
                        }
                        if !self.error.is_empty() {
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(&self.error)
                                        .color(egui::Color32::LIGHT_RED),
                                )
                                .truncate(),
                            );
                        }
                    });
                },
            );

            // ---- Middle: controls and progress (dead-center of the bar) ----
            place_box(
                ui,
                egui::vec2(center_width, BAR_HEIGHT),
                egui::Layout::top_down(egui::Align::Center),
                |ui| {
                    // `thin_bar` already has 7 px of hitbox padding above its line,
                    // so 1 px row spacing keeps the buttons snug above the bar
                    ui.spacing_mut().item_spacing.y = 1.0;

                    let btn_gap = 12.0;
                    let buttons_width = SIDE_BUTTON * 4.0 + MAIN_BUTTON + 4.0 * btn_gap;
                    place_box(
                        ui,
                        egui::vec2(buttons_width, MAIN_BUTTON),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.spacing_mut().item_spacing.x = btn_gap;
                            if widgets::toggle_icon_button(
                                ui,
                                Icon::Shuffle,
                                SIDE_BUTTON,
                                self.shuffle,
                            )
                            .on_hover_text(if self.shuffle {
                                "Shuffle: On"
                            } else {
                                "Shuffle: Off"
                            })
                            .clicked()
                            {
                                self.shuffle = !self.shuffle;
                                self.queue.lock().unwrap().set_shuffle(self.shuffle);
                            }
                            if widgets::icon_button(ui, Icon::Previous, SIDE_BUTTON, false)
                                .clicked()
                            {
                                let path = self.queue.lock().unwrap().previous();
                                self.load(path);
                            }
                            let main_icon = if is_playing { Icon::Pause } else { Icon::Play };
                            if widgets::icon_button(ui, main_icon, MAIN_BUTTON, true).clicked() {
                                if is_playing {
                                    self.source.pause();
                                    self.paused = true;
                                } else {
                                    self.play();
                                }
                            }
                            if widgets::icon_button(ui, Icon::Next, SIDE_BUTTON, false).clicked() {
                                let path = self.queue.lock().unwrap().next();
                                self.load(path);
                            }
                            let (repeat_icon, repeat_tip) = match self.repeat {
                                RepeatMode::Off => (Icon::Repeat, "Repeat: Off"),
                                RepeatMode::All => (Icon::Repeat, "Repeat: All"),
                                RepeatMode::One => (Icon::RepeatOne, "Repeat: One"),
                            };
                            if widgets::toggle_icon_button(
                                ui,
                                repeat_icon,
                                SIDE_BUTTON,
                                self.repeat != RepeatMode::Off,
                            )
                            .on_hover_text(repeat_tip)
                            .clicked()
                            {
                                self.repeat = self.repeat.next();
                                self.queue.lock().unwrap().set_repeat(self.repeat);
                            }
                        },
                    );

                    // Progress: symmetric time boxes keep the bar centered under the buttons
                    let position = self.source.position().as_secs_f32();
                    let duration = self.source.duration().map(|d| d.as_secs_f32());

                    place_box(
                        ui,
                        egui::vec2(center_width, 18.0),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            let shown = self.seeking.unwrap_or(position);
                            let small = |text: String| {
                                egui::RichText::new(text)
                                    .color(theme::TEXT_MUTED)
                                    .size(12.0)
                            };
                            let spacing = ui.spacing().item_spacing.x;
                            let bar_width = (center_width - 2.0 * (TIME_WIDTH + spacing)).max(50.0);

                            place_box(
                                ui,
                                egui::vec2(TIME_WIDTH, 18.0),
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.label(small(format_time(shown)));
                                },
                            );

                            let (response, moved) = widgets::thin_bar(
                                ui,
                                shown,
                                duration.unwrap_or(1.0),
                                bar_width,
                                duration.is_some(),
                            );
                            if moved.is_some() {
                                self.seeking = moved;
                            }
                            // Seek once the user lets go (or after a plain click)
                            if let Some(target) = self.seeking {
                                if !response.dragged() {
                                    self.seeking = None;
                                    if let Err(e) =
                                        self.source.seek(Duration::from_secs_f32(target))
                                    {
                                        self.error = e.to_string();
                                    }
                                }
                            }

                            place_box(
                                ui,
                                egui::vec2(TIME_WIDTH, 18.0),
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    ui.label(small(
                                        duration.map_or("--:--".to_string(), format_time),
                                    ));
                                },
                            );
                        },
                    );
                },
            );

            // ---- Right: volume ----
            place_box(
                ui,
                egui::vec2(side_width, BAR_HEIGHT),
                egui::Layout::right_to_left(egui::Align::Center),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let (_, moved) = widgets::thin_bar(ui, self.volume, 1.0, 110.0, true);
                    if let Some(volume) = moved {
                        self.mute_restore = None;
                        self.volume = volume;
                        self.source.set_volume(volume);
                    }
                    ui.label(
                        egui::RichText::new("Volume")
                            .color(theme::TEXT_MUTED)
                            .size(12.5),
                    );
                },
            );
        });
    }

    fn library_panel(&mut self, ui: &mut egui::Ui) {
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            if widgets::button(ui, "Add folder", ButtonStyle::Flat).clicked() {
                self.add_folder();
            }
            if widgets::button(ui, "Add files", ButtonStyle::Flat).clicked() {
                self.add_files();
            }
            if !self.scanning && (!self.songs.is_empty() || !self.roots.is_empty()) {
                if widgets::button(ui, "Rescan", ButtonStyle::Flat).clicked() {
                    self.rescan();
                }
            }
            if !self.scanning && !self.songs.is_empty() && !self.confirm_clear {
                if widgets::button(ui, "Clear", ButtonStyle::Flat).clicked() {
                    self.confirm_clear = true;
                }
            }
        });

        if self.confirm_clear {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Clear library?").color(theme::TEXT_MUTED));
                if widgets::button(ui, "Yes", ButtonStyle::Flat).clicked() {
                    self.clear_library();
                }
                if widgets::button(ui, "Cancel", ButtonStyle::Flat).clicked() {
                    self.confirm_clear = false;
                }
            });
        }

        if self.scanning {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Scanning library...");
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

        // Search box: Ctrl+F jumps here, Esc clears it
        let search = ui.add(
            egui::TextEdit::singleline(&mut self.filter)
                .hint_text("Search albums and artists...  (Ctrl+F)")
                .desired_width(f32::INFINITY),
        );
        if self.focus_search {
            search.request_focus();
            self.focus_search = false;
        }
        if search.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.filter.clear();
            search.surrender_focus();
        }
        ui.add_space(6.0);

        // If the folder we were in disappeared (the library changed), go back to the top
        if self
            .browse
            .last()
            .is_some_and(|key| self.library.find(key).is_none())
        {
            self.browse.clear();
        }

        // Typing in the search box shows the matching albums, wherever they are
        let query = self.filter.trim().to_string();
        let searching = !query.is_empty();
        let current = match self.browse.last() {
            Some(key) if !searching => self.library.find(key).unwrap_or(&self.library),
            _ => &self.library,
        };

        // Where we are, and a way back
        if !searching && !self.browse.is_empty() {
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
            loose: bool,     // "the songs right in this folder"
            parent: &'a str, // search results show the folder they were found in
        }
        let mut entries = Vec::new();
        if searching {
            for (folder, parent) in self.library.search(&query) {
                entries.push(Entry {
                    folder,
                    loose: false,
                    parent,
                });
            }
            if entries.is_empty() {
                ui.label(egui::RichText::new("No matches.").color(theme::TEXT_MUTED));
                return;
            }
        } else if current.folders.is_empty() {
            entries.push(Entry {
                folder: current,
                loose: false,
                parent: "",
            });
        } else {
            if current.is_album() {
                entries.push(Entry {
                    folder: current,
                    loose: true,
                    parent: "",
                });
            }
            entries.extend(current.folders.iter().map(|folder| Entry {
                folder,
                loose: false,
                parent: "",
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
        let mut remove = None; // a folder or album was removed via right-click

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
                            let subtitle = if entry.parent.is_empty() {
                                format!("{count} songs")
                            } else {
                                format!("{} - {count} songs", entry.parent)
                            };

                            let response = ui
                                .push_id((&folder.key, entry.loose), |ui| {
                                    widgets::tile(
                                        ui,
                                        tile_width,
                                        selected,
                                        &title,
                                        &subtitle,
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
                            response.context_menu(|ui| {
                                if is_album {
                                    if ui.button("Play").clicked() {
                                        play = Some(folder.songs.clone());
                                        ui.close();
                                    }
                                } else if ui.button("Open").clicked() {
                                    enter = Some(folder.key.clone());
                                    ui.close();
                                }
                                if ui.button("Remove from library").clicked() {
                                    remove = Some(if entry.loose {
                                        folder.songs.clone()
                                    } else {
                                        folder.all_songs()
                                    });
                                    ui.close();
                                }
                            });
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
            self.play_songs(songs, None);
        }
        if let Some(paths) = remove {
            self.remove_songs(&paths);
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
                    self.play_songs(songs.clone(), None);
                }
            });
        });
        ui.add_space(14.0);

        // Click selects, double click plays, right-click removes
        let mut new_selection = None;
        let mut to_play = None;
        let mut to_remove = None;

        // Only the rows that are visible get drawn
        let mut missing: Vec<String> = Vec::new(); // visible songs whose length we don't know yet
        let row_height = ui.spacing().interact_size.y;
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show_rows(ui, row_height, songs.len(), |ui, rows| {
                for index in rows {
                    let path = &songs[index];
                    let text = format!("{:>2}.  {}", index + 1, self.song_name(path));
                    let is_selected = self.selected_song.as_ref() == Some(path);
                    let is_playing = Some(path.as_str()) == playing;
                    let duration = self.info.get(path).and_then(|info| info.duration);
                    if duration.is_none() && !self.duration_requested.contains(path) {
                        missing.push(path.clone());
                    }
                    let detail =
                        duration.map_or(String::new(), |seconds| format_time(seconds as f32));
                    let response = widgets::row(ui, &text, &detail, is_selected, is_playing);
                    if response.clicked() {
                        new_selection = Some(path.clone());
                    }
                    if response.double_clicked() {
                        to_play = Some(index);
                    }
                    response.context_menu(|ui| {
                        if ui.button("Play").clicked() {
                            to_play = Some(index);
                            ui.close();
                        }
                        if ui.button("Remove from library").clicked() {
                            to_remove = Some(path.clone());
                            ui.close();
                        }
                    });
                }
            });

        self.request_durations(missing);
        if new_selection.is_some() {
            self.selected_song = new_selection;
        }
        if let Some(index) = to_play {
            self.play_songs(songs, Some(index));
        }
        if let Some(path) = to_remove {
            self.remove_songs(&[path]);
        }
    }
}

// Reserves an exact `size` box and lays out `add_contents` inside it,
// so unused space still keeps neighboring columns aligned.
fn place_box(
    ui: &mut egui::Ui,
    size: egui::Vec2,
    layout: egui::Layout,
    add_contents: impl FnOnce(&mut egui::Ui),
) {
    let (_, rect) = ui.allocate_space(size);
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(layout));
    child.set_clip_rect(child.clip_rect().intersect(rect));
    add_contents(&mut child);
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
            roots: self.roots.clone(),
            info: self.info.clone(),
            volume: self.mute_restore.unwrap_or(self.volume),
            shuffle: self.shuffle,
            repeat: self.repeat,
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
                Message::Rescanned(paths) => {
                    self.scanning = false;
                    self.apply_rescan(paths);
                }
                Message::Duration(path, seconds) => {
                    self.info.entry(path).or_default().duration = Some(seconds);
                }
                Message::Tags(generation, path, info) => {
                    if generation != self.tags_generation {
                        continue;
                    }
                    // Keep the length if it arrived first
                    let duration = self.info.get(&path).and_then(|old| old.duration);
                    self.info.insert(path, TrackInfo { duration, ..info });
                    self.tags_done += 1;
                    if self.tags_done >= self.tags_total {
                        self.tags_done = 0;
                        self.tags_total = 0;
                    }
                }
            }
        }

        self.handle_shortcuts(ui.ctx());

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
            .frame(
                egui::Frame::new()
                    .fill(theme::GLASS_BAR)
                    .inner_margin(egui::Margin::symmetric(16, 12)),
            )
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn center_box_stays_centered_in_window_regardless_of_left_content_width() {
        let ctx = egui::Context::default();
        for width in [1100.0_f32, 1920.0_f32] {
            let mut center_x = 0.0;
            let mut bar_x = 0.0;
            let mut input = egui::RawInput::default();
            input.screen_rect = Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(width, 200.0),
            ));
            let mut output = ctx.run_ui(input, |ui| {
                egui::Panel::bottom("test_bar")
                    .frame(egui::Frame::new().inner_margin(egui::Margin::symmetric(16, 12)))
                    .show(ui, |ui| {
                        let total_width = ui.available_width();
                        let gap = 16.0;
                        let center_width =
                            (total_width * 0.44).clamp(260.0, 680.0).min(total_width);
                        let side_width = ((total_width - center_width - gap * 2.0) / 2.0).max(0.0);

                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = gap;
                            place_box(
                                ui,
                                egui::vec2(side_width, 56.0),
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    ui.label("Short");
                                },
                            );
                            place_box(
                                ui,
                                egui::vec2(center_width, 56.0),
                                egui::Layout::top_down(egui::Align::Center),
                                |ui| {
                                    center_x = ui.max_rect().center().x;
                                    let (_, rect) = ui.allocate_space(egui::vec2(
                                        center_width - 2.0 * (36.0 + 8.0),
                                        18.0,
                                    ));
                                    bar_x = rect.center().x;
                                },
                            );
                            place_box(
                                ui,
                                egui::vec2(side_width, 56.0),
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.label("Volume");
                                },
                            );
                        });
                    });
            });
            output.textures_delta.clear();

            assert!(
                (center_x - width / 2.0).abs() < 1.0,
                "center_x={center_x}, width={width}"
            );
            assert!(
                (bar_x - width / 2.0).abs() < 1.0,
                "bar_x={bar_x}, width={width}"
            );
        }
    }
}
