use std::collections::HashSet;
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

// Re-walks all watched `roots` and drops any `existing` songs whose files no
// longer exist on disk.
pub fn rescan(roots: &[String], existing: &[String]) -> Vec<String> {
    let mut found = HashSet::new();
    for root in roots {
        let path = Path::new(root);
        if path.is_dir() {
            for song in find_songs(path) {
                found.insert(song);
            }
        }
    }

    for song in existing {
        let managed = roots.iter().any(|root| is_under_root(song, root));
        if !managed && Path::new(song).is_file() {
            found.insert(song.clone());
        }
    }

    let mut songs: Vec<String> = found.into_iter().collect();
    songs.sort_by_key(|path| path.to_lowercase());
    songs
}

// True if `song` lives inside `root` (comparing folder names, not raw text,
// so "D:\Music" does not match "D:\Music2").
pub fn is_under_root(song: &str, root: &str) -> bool {
    let parts = |path: &str| -> Vec<String> {
        path.split(['\\', '/'])
            .filter(|part| !part.is_empty())
            .map(|part| {
                if cfg!(windows) {
                    part.to_lowercase()
                } else {
                    part.to_string()
                }
            })
            .collect()
    };
    let song_parts = parts(song);
    let root_parts = parts(root);
    !root_parts.is_empty() && song_parts.starts_with(&root_parts)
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

    #[test]
    fn rescan_picks_up_new_files_and_drops_deleted_ones() {
        let base = std::env::temp_dir().join(format!("roi_rescan_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let watched = base.join("Music");
        let loose_dir = base.join("Downloads");
        fs::create_dir_all(&watched).unwrap();
        fs::create_dir_all(&loose_dir).unwrap();

        let kept = watched.join("kept.mp3");
        let deleted_in_root = watched.join("gone.mp3");
        let added = watched.join("added.flac");
        let loose_kept = loose_dir.join("single.mp3");
        let loose_gone = loose_dir.join("missing.mp3");

        fs::write(&kept, b"").unwrap();
        fs::write(&added, b"").unwrap();
        fs::write(&loose_kept, b"").unwrap();

        let roots = vec![watched.to_string_lossy().into_owned()];
        let existing = vec![
            kept.to_string_lossy().into_owned(),
            deleted_in_root.to_string_lossy().into_owned(),
            loose_kept.to_string_lossy().into_owned(),
            loose_gone.to_string_lossy().into_owned(),
        ];

        let result = rescan(&roots, &existing);
        let names: Vec<&str> = result
            .iter()
            .map(|path| path.rsplit(['\\', '/']).next().unwrap())
            .collect();
        fs::remove_dir_all(&base).unwrap();

        assert_eq!(names, vec!["single.mp3", "added.flac", "kept.mp3"]);
    }

    #[test]
    fn root_matching_does_not_confuse_similar_folder_names() {
        assert!(is_under_root(r"D:\Music\Album\1.mp3", r"D:\Music"));
        assert!(!is_under_root(r"D:\Music2\Album\1.mp3", r"D:\Music"));
    }
}