use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;

use eframe::egui::{self, Color32, ColorImage, CornerRadius, Pos2, Rect, TextureHandle, Ui, Vec2};

use crate::library::Folder;
use crate::metadata;
use crate::theme;

const THUMB_SIZE: u32 = 224; // thumbnails are at most this many pixels wide
const MAX_TEXTURES: usize = 120; // above this, covers that are off screen are dropped
const WORKERS: usize = 2; // threads that read covers

// A request to the background threads: "make a thumbnail for this album"
struct Request {
    key: String,  // the album's folder key
    song: String, // one of its songs (the cover is read from it)
}

struct Answer {
    key: String,
    image: Option<ColorImage>, // None: this album has no cover
}

enum Slot {
    Loading,
    Missing,
    Ready {
        texture: TextureHandle,
        last_used: u64,
    },
}

// What a tile should show
pub enum Art {
    Loading,
    Disc,   // an album without a cover
    Folder, // a group without any cover
    Single(TextureHandle),
    Mosaic([Option<TextureHandle>; 4]),
}

// Small covers for the library grid. They are made by background threads,
// saved on disk (so the next start is instant) and only the ones on
// screen are kept in memory.
pub struct Covers {
    slots: HashMap<String, Slot>,
    requests: Sender<Request>,
    answers: Receiver<Answer>,
    frame: u64,
}

impl Covers {
    pub fn new(ctx: &egui::Context, cache_dir: Option<PathBuf>) -> Self {
        if let Some(dir) = &cache_dir {
            let _ = fs::create_dir_all(dir);
        }
        let (requests, request_receiver) = mpsc::channel::<Request>();
        let (answer_sender, answers) = mpsc::channel::<Answer>();

        // The workers share one queue of requests
        let queue = Arc::new(Mutex::new(request_receiver));
        for _ in 0..WORKERS {
            let queue = Arc::clone(&queue);
            let answer_sender = answer_sender.clone();
            let cache_dir = cache_dir.clone();
            let ctx = ctx.clone();
            thread::spawn(move || {
                loop {
                    // Wait for the next request (the lock is released right after)
                    let Ok(request) = queue.lock().unwrap().recv() else {
                        break; // the app closed
                    };
                    let image = make_thumbnail(cache_dir.as_deref(), &request.key, &request.song);
                    if answer_sender
                        .send(Answer {
                            key: request.key,
                            image,
                        })
                        .is_err()
                    {
                        break;
                    }
                    ctx.request_repaint(); // wake the window up to show it
                }
            });
        }

        Self {
            slots: HashMap::new(),
            requests,
            answers,
            frame: 0,
        }
    }

    // Call once per frame, before drawing: receives finished thumbnails
    // and drops the ones that are not on screen anymore
    pub fn update(&mut self, ctx: &egui::Context) {
        self.frame += 1;
        while let Ok(answer) = self.answers.try_recv() {
            let slot = match answer.image {
                Some(image) => Slot::Ready {
                    texture: ctx.load_texture(&answer.key, image, egui::TextureOptions::LINEAR),
                    last_used: self.frame,
                },
                None => Slot::Missing,
            };
            self.slots.insert(answer.key, slot);
        }

        let ready = self
            .slots
            .values()
            .filter(|s| matches!(s, Slot::Ready { .. }))
            .count();
        if ready > MAX_TEXTURES {
            let frame = self.frame;
            // Removing a slot frees its texture; it is asked for again if it comes back
            self.slots.retain(|_, slot| match slot {
                Slot::Ready { last_used, .. } => *last_used + 1 >= frame,
                _ => true,
            });
        }
    }

    // The state of one album's cover (asking for it the first time)
    fn lookup(&mut self, key: &str, song: &str) -> Option<Option<TextureHandle>> {
        match self.slots.get_mut(key) {
            Some(Slot::Ready { texture, last_used }) => {
                *last_used = self.frame;
                Some(Some(texture.clone()))
            }
            Some(Slot::Missing) => Some(None),
            Some(Slot::Loading) => None,
            None => {
                self.slots.insert(key.to_string(), Slot::Loading);
                let _ = self.requests.send(Request {
                    key: key.to_string(),
                    song: song.to_string(),
                });
                None
            }
        }
    }

    // `Some(Some(t))`: ready, `Some(None)`: no cover, `None`: still loading
    pub fn album_art(&mut self, album: &Folder) -> Art {
        let Some(song) = album.songs.first() else {
            return Art::Disc;
        };
        match self.lookup(&album.key, song) {
            Some(Some(texture)) => Art::Single(texture),
            Some(None) => Art::Disc,
            None => Art::Loading,
        }
    }

    // A group (an artist, say): up to four of its albums, as a mosaic
    pub fn group_art(&mut self, group: &Folder) -> Art {
        let mut textures: [Option<TextureHandle>; 4] = [None, None, None, None];
        let mut loading = false;
        for (slot, album) in textures.iter_mut().zip(group.sample_albums(4)) {
            let Some(song) = album.songs.first() else {
                continue;
            };
            match self.lookup(&album.key, song) {
                Some(found) => *slot = found,
                None => loading = true,
            }
        }

        let found = textures.iter().flatten().count();
        match (found, loading) {
            (0, true) => Art::Loading,
            (0, false) => Art::Folder,
            (1, false) => Art::Single(textures.into_iter().flatten().next().unwrap()),
            _ => Art::Mosaic(textures),
        }
    }

    // Drops all in-memory cover textures (disk cache stays intact)
    pub fn clear(&mut self) {
        self.slots.clear();
    }
}

// Cache file names: a stable hash of the album's key
fn hash(text: &str) -> u64 {
    let mut value: u64 = 0xcbf29ce484222325; // FNV-1a
    for byte in text.bytes() {
        value ^= byte as u64;
        value = value.wrapping_mul(0x100000001b3);
    }
    value
}

// Reads the thumbnail from the disk cache or makes it (and saves it)
fn make_thumbnail(
    cache_dir: Option<&std::path::Path>,
    key: &str,
    song: &str,
) -> Option<ColorImage> {
    let name = format!("{:016x}", hash(key));
    let file = cache_dir.map(|dir| dir.join(format!("{name}.jpg")));
    let none_marker = cache_dir.map(|dir| dir.join(format!("{name}.none")));

    if let Some(file) = &file {
        if let Ok(image) = image::open(file) {
            return Some(to_color_image(&image.to_rgba8()));
        }
    }
    if none_marker.as_ref().is_some_and(|m| m.exists()) {
        return None; // we already know this album has no cover
    }

    let thumbnail = metadata::read_cover(song)
        .and_then(|bytes| image::load_from_memory(&bytes).ok())
        .map(|image| image.thumbnail(THUMB_SIZE, THUMB_SIZE));

    match thumbnail {
        Some(thumbnail) => {
            if let Some(file) = &file {
                let _ = thumbnail.to_rgb8().save(file); // JPEG has no transparency
            }
            Some(to_color_image(&thumbnail.to_rgba8()))
        }
        None => {
            if let Some(marker) = &none_marker {
                let _ = fs::write(marker, b"");
            }
            None
        }
    }
}

fn to_color_image(image: &image::RgbaImage) -> ColorImage {
    let size = [image.width() as usize, image.height() as usize];
    ColorImage::from_rgba_unmultiplied(size, image.as_raw())
}

// ---- Drawing ----

const RADIUS: u8 = 8;

pub fn paint(ui: &Ui, rect: Rect, art: &Art) {
    let painter = ui.painter();
    let round = CornerRadius::same(RADIUS);
    let muted = theme::TEXT_MUTED.gamma_multiply(0.5);
    let full_uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));

    match art {
        Art::Single(texture) => {
            egui::Image::new(texture)
                .corner_radius(round)
                .paint_at(ui, rect);
        }
        Art::Mosaic(textures) => {
            painter.rect_filled(rect, round, Color32::from_white_alpha(14));
            let half = rect.size() / 2.0;
            for (index, texture) in textures.iter().enumerate() {
                let Some(texture) = texture else { continue };
                let (column, row) = ((index % 2) as f32, (index / 2) as f32);
                let cell =
                    Rect::from_min_size(rect.min + Vec2::new(column * half.x, row * half.y), half);
                // Only the outer corner of each cell is rounded
                let r = RADIUS;
                let corner = match index {
                    0 => CornerRadius {
                        nw: r,
                        ne: 0,
                        sw: 0,
                        se: 0,
                    },
                    1 => CornerRadius {
                        nw: 0,
                        ne: r,
                        sw: 0,
                        se: 0,
                    },
                    2 => CornerRadius {
                        nw: 0,
                        ne: 0,
                        sw: r,
                        se: 0,
                    },
                    _ => CornerRadius {
                        nw: 0,
                        ne: 0,
                        sw: 0,
                        se: r,
                    },
                };
                egui::Image::new(texture)
                    .uv(full_uv)
                    .corner_radius(corner)
                    .paint_at(ui, cell);
            }
        }
        Art::Loading => {
            painter.rect_filled(rect, round, Color32::from_white_alpha(14));
        }
        Art::Disc => {
            painter.rect_filled(rect, round, Color32::from_white_alpha(14));
            let radius = rect.width() * 0.28;
            painter.circle_stroke(rect.center(), radius, egui::Stroke::new(2.0, muted));
            painter.circle_filled(rect.center(), radius * 0.22, muted);
        }
        Art::Folder => {
            painter.rect_filled(rect, round, Color32::from_white_alpha(14));
            let w = rect.width() * 0.5;
            let h = w * 0.7;
            let body =
                Rect::from_center_size(rect.center() + Vec2::new(0.0, h * 0.1), Vec2::new(w, h));
            let tab = Rect::from_min_size(
                body.left_top() - Vec2::new(0.0, h * 0.18),
                Vec2::new(w * 0.4, h * 0.22),
            );
            painter.rect_filled(tab, 3.0, muted);
            painter.rect_filled(body, 4.0, muted);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn makes_a_thumbnail_caches_it_and_remembers_missing_covers() {
        let root = std::env::temp_dir().join(format!("roi-covers-test-{}", std::process::id()));
        let cache = root.join("cache");
        let album = root.join("album");
        fs::create_dir_all(&cache).unwrap();
        fs::create_dir_all(&album).unwrap();

        // An album whose folder has a cover.png (a big red square)
        image::RgbImage::from_pixel(600, 600, image::Rgb([200, 30, 30]))
            .save(album.join("cover.png"))
            .unwrap();
        let song = album.join("01.mp3").to_string_lossy().into_owned();

        let first = make_thumbnail(Some(&cache), "/a", &song).expect("cover found");
        assert_eq!(
            first.resolution(),
            [THUMB_SIZE as usize, THUMB_SIZE as usize]
        );
        assert!(cache.join(format!("{:016x}.jpg", hash("/a"))).exists());

        // The second time it comes from the cache, even if the source is gone
        fs::remove_file(album.join("cover.png")).unwrap();
        assert!(make_thumbnail(Some(&cache), "/a", &song).is_some());

        // An album without a cover is remembered as such
        assert!(make_thumbnail(Some(&cache), "/b", &song).is_none());
        assert!(cache.join(format!("{:016x}.none", hash("/b"))).exists());

        let _ = fs::remove_dir_all(&root);
    }
}
