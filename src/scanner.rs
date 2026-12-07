use std::path::Path;

use walkdir::WalkDir;

pub const AUDIO_EXTENSIONS: [&str; 5] = ["mp3", "flac", "wav", "ogg", "m4a"];

pub fn find_songs(folder: &Path) -> Vec<String> {
    let mut songs: Vec<String> = WalkDir::new(folder)
        .into_iter()
        .filter_map(|entry| entry.ok()) // skip folders we can't read
        .filter(|entry| entry.file_type().is_file())
        .filter(|entry| is_audio(entry.path()))
        .map(|entry| entry.path().to_string_lossy().into_owned())
        .collect();

    songs.sort_by_key(|path| path.to_lowercase());
    songs
}

fn is_audio(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| AUDIO_EXTENSIONS.contains(&ext.to_lowercase().as_str()))
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn finds_audio_files_in_subfolders_and_ignores_the_rest() {
        let root = std::env::temp_dir().join(format!("roi_scanner_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("album")).unwrap();
        for file in ["b.mp3", "A.FLAC", "notes.txt", "album/c.ogg", "album/cover.jpg"] {
            fs::write(root.join(file), b"").unwrap();
        }

        let songs = find_songs(&root);
        let names: Vec<&str> = songs
            .iter()
            .map(|path| path.rsplit(['\\', '/']).next().unwrap())
            .collect();
        fs::remove_dir_all(&root).unwrap();

        // "album/c.ogg" sorts first because "album" comes before "b.mp3"
        assert_eq!(names, vec!["A.FLAC", "c.ogg", "b.mp3"]);
    }

    #[test]
    fn a_missing_folder_gives_an_empty_list() {
        assert!(find_songs(Path::new("/this/folder/does/not/exist")).is_empty());
    }
}