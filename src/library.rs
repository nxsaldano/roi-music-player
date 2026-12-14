// A folder in the music library. It can hold songs (then it is an
// "album") and/or other folders (then it is a "group", like an artist).
#[derive(Default)]
pub struct Folder {
    pub name: String,
    pub key: String, // unique id: the names of all its parent folders
    pub folders: Vec<Folder>,
    pub songs: Vec<String>, // full paths
}

impl Folder {
    fn new(name: &str, key: String) -> Self {
        Self {
            name: name.to_string(),
            key,
            ..Self::default()
        }
    }

    // A folder that directly contains songs
    pub fn is_album(&self) -> bool {
        !self.songs.is_empty()
    }

    // Songs in this folder and everything under it
    pub fn song_count(&self) -> usize {
        self.songs.len() + self.folders.iter().map(|f| f.song_count()).sum::<usize>()
    }

    // All song paths in this folder and everything under it
    pub fn all_songs(&self) -> Vec<String> {
        let mut all = self.songs.clone();
        for child in &self.folders {
            all.extend(child.all_songs());
        }
        all
    }

    // The first `count` albums found here or below (depth first):
    // they give a group its mosaic of covers
    pub fn sample_albums(&self, count: usize) -> Vec<&Folder> {
        let mut found = Vec::new();
        self.collect_albums(count, &mut found);
        found
    }

    fn collect_albums<'a>(&'a self, count: usize, found: &mut Vec<&'a Folder>) {
        if found.len() >= count {
            return;
        }
        if self.is_album() {
            found.push(self);
        }
        for child in &self.folders {
            child.collect_albums(count, found);
        }
    }

    // Looks for the folder with this key, here or anywhere below
    pub fn find(&self, key: &str) -> Option<&Folder> {
        if self.key == key {
            return Some(self);
        }
        self.folders.iter().find_map(|f| f.find(key))
    }
}

// Builds the tree from a flat list of song paths. The folders every song
// shares (like "D:\Music") are dropped: the returned folder is the first
// one where the music actually branches out.
pub fn build(paths: &[String]) -> Folder {
    let mut root = Folder::new("", String::new());
    for path in paths {
        let mut parts: Vec<&str> = path.split(['\\', '/']).filter(|p| !p.is_empty()).collect();
        if parts.pop().is_none() {
            continue; // an empty path
        }

        // Walk down, creating each folder the first time we meet it
        let mut folder = &mut root;
        for name in parts {
            let index = match folder.folders.iter().position(|f| f.name == name) {
                Some(index) => index,
                None => {
                    let key = format!("{}/{}", folder.key, name);
                    folder.folders.push(Folder::new(name, key));
                    folder.folders.len() - 1
                }
            };
            folder = &mut folder.folders[index];
        }
        folder.songs.push(path.clone());
    }

    sort(&mut root);

    // Skip the folders that only lead to one other folder
    while root.songs.is_empty() && root.folders.len() == 1 {
        root = root.folders.remove(0);
    }
    root
}

fn sort(folder: &mut Folder) {
    folder.folders.sort_by_key(|f| f.name.to_lowercase());
    folder.songs.sort_by_key(|s| s.to_lowercase());
    for child in &mut folder.folders {
        sort(child);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(list: &[&str]) -> Vec<String> {
        list.iter().map(|p| p.to_string()).collect()
    }

    #[test]
    fn groups_songs_into_albums_and_artists() {
        let tree = build(&paths(&[
            r"D:\Music\Lossy\Alex Mauer\Eat People\01.flac",
            r"D:\Music\Lossy\Alex Mauer\Eat People\02.flac",
            r"D:\Music\Lossy\Alex Mauer\Vegavox II\01.flac",
            r"D:\Music\Lossy\Akira Ifukube\01.flac",
        ]));

        // "D:\Music" is shared by everything, so the root is "Lossy"
        assert_eq!(tree.name, "Lossy");
        assert_eq!(tree.song_count(), 4);

        // Folders come out sorted, ignoring upper/lower case
        let names: Vec<&str> = tree.folders.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, vec!["Akira Ifukube", "Alex Mauer"]);

        let alex = &tree.folders[1];
        assert!(!alex.is_album()); // it only holds albums
        assert_eq!(alex.folders.len(), 2);
        assert!(alex.folders[0].is_album());
        assert_eq!(alex.folders[0].name, "Eat People");
        assert_eq!(alex.folders[0].songs.len(), 2);
    }

    #[test]
    fn finds_a_folder_by_its_key() {
        let tree = build(&paths(&[
            r"D:\Music\Lossy\Alex Mauer\Eat People\01.flac",
            r"D:\Music\Lossy\Akira Ifukube\01.flac",
        ]));
        let key = tree.folders[1].folders[0].key.clone();
        assert_eq!(tree.find(&key).unwrap().name, "Eat People");
        assert!(tree.find("/nope").is_none());
    }

    #[test]
    fn samples_the_first_albums() {
        let tree = build(&paths(&[
            r"D:\M\A\one\1.mp3",
            r"D:\M\A\two\1.mp3",
            r"D:\M\B\three\1.mp3",
        ]));
        let names: Vec<&str> = tree
            .sample_albums(2)
            .iter()
            .map(|f| f.name.as_str())
            .collect();
        assert_eq!(names, vec!["one", "two"]);
        assert_eq!(tree.sample_albums(10).len(), 3);
    }

    #[test]
    fn works_with_forward_slashes_too() {
        let tree = build(&paths(&["/music/a/x.mp3", "/music/b/y.mp3"]));
        assert_eq!(tree.name, "music");
        assert_eq!(tree.folders.len(), 2);
    }

    #[test]
    fn a_single_album_is_just_that_album() {
        let tree = build(&paths(&[r"C:\Music\Album\1.mp3", r"C:\Music\Album\2.mp3"]));
        assert_eq!(tree.name, "Album");
        assert!(tree.is_album());
        assert!(tree.folders.is_empty());
    }

    #[test]
    fn no_songs_gives_an_empty_tree() {
        let tree = build(&[]);
        assert_eq!(tree.song_count(), 0);
    }

    #[test]
    fn collects_all_songs_under_a_folder() {
        let tree = build(&paths(&[
            r"D:\Music\Artist\One\1.mp3",
            r"D:\Music\Artist\Two\2.mp3",
            r"D:\Music\Other\3.mp3",
        ]));
        let artist = tree.folders.iter().find(|f| f.name == "Artist").unwrap();
        assert_eq!(
            artist.all_songs(),
            vec![
                r"D:\Music\Artist\One\1.mp3",
                r"D:\Music\Artist\Two\2.mp3",
            ]
        );
    }
}
