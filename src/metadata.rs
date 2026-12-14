use std::fs;
use std::path::Path;

use lofty::config::ParseOptions;
use lofty::picture::PictureType;
use lofty::prelude::*;
use lofty::probe::Probe;
use lofty::read_from_path;
use serde::{Deserialize, Serialize};

// File names (without extension) that people commonly use for album art
const FOLDER_ART_NAMES: [&str; 4] = ["cover", "folder", "front", "album"];
const IMAGE_EXTENSIONS: [&str; 3] = ["jpg", "jpeg", "png"];

#[derive(Default, Clone, Serialize, Deserialize)]
pub struct TrackInfo {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    #[serde(default)] // libraries saved before this field existed still load
    pub duration: Option<u32>, // seconds
}

pub fn read_info(path: &str) -> TrackInfo {
    let options = ParseOptions::new()
        .read_properties(false)
        .read_cover_art(false);
    let Ok(tagged_file) = Probe::open(path).and_then(|probe| probe.options(options).read()) else {
        return TrackInfo::default();
    };
    let Some(tag) = tagged_file
        .primary_tag()
        .or_else(|| tagged_file.first_tag())
    else {
        return TrackInfo::default();
    };

    TrackInfo {
        title: tag.title().map(|t| t.to_string()),
        artist: tag.artist().map(|a| a.to_string()),
        album: tag.album().map(|a| a.to_string()),
        duration: None, // read later, only for the albums that get opened
    }
}

// The length of a song in whole seconds (None if it can't be read)
pub fn read_duration(path: &str) -> Option<u32> {
    let options = ParseOptions::new().read_tags(false).read_cover_art(false);
    let tagged_file = Probe::open(path).ok()?.options(options).read().ok()?;
    let seconds = tagged_file.properties().duration().as_secs() as u32;
    (seconds > 0).then_some(seconds)
}

pub fn read_cover(path: &str) -> Option<Vec<u8>> {
    embedded_cover(path).or_else(|| folder_cover(path))
}

fn embedded_cover(path: &str) -> Option<Vec<u8>> {
    let tagged_file = read_from_path(path).ok()?;
    let tag = tagged_file
        .primary_tag()
        .or_else(|| tagged_file.first_tag())?;

    // Prefer the picture marked as "front cover", otherwise take the first one
    let pictures = tag.pictures();
    let picture = pictures
        .iter()
        .find(|p| p.pic_type() == PictureType::CoverFront)
        .or_else(|| pictures.first())?;

    Some(picture.data().to_vec())
}

fn folder_cover(path: &str) -> Option<Vec<u8>> {
    let folder = Path::new(path).parent()?;
    for entry in fs::read_dir(folder).ok()?.flatten() {
        let file = entry.path();
        if is_cover_file(&file) {
            return fs::read(file).ok();
        }
    }
    None
}

// True for names like "cover.jpg" or "Folder.PNG"
fn is_cover_file(file: &Path) -> bool {
    let Some(stem) = file.file_stem().and_then(|s| s.to_str()) else {
        return false;
    };
    let Some(extension) = file.extension().and_then(|s| s.to_str()) else {
        return false;
    };

    FOLDER_ART_NAMES.contains(&stem.to_lowercase().as_str())
        && IMAGE_EXTENSIONS.contains(&extension.to_lowercase().as_str())
}
