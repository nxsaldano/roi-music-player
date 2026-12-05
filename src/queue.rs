pub struct Queue {
    tracks: Vec<String>,
    current: Option<usize>,
}

impl Queue {
    pub fn new() -> Self {
        Self {
            tracks: Vec::new(),
            current: None,
        }
    }

    pub fn add(&mut self, paths: Vec<String>) {
        self.tracks.extend(paths);
    }

    pub fn len(&self) -> usize {
        self.tracks.len()
    }

    pub fn current(&self) -> Option<usize> {
        self.current
    }

    pub fn tracks(&self) -> Vec<String> {
        self.tracks.clone()
    }

    // Path of the current track, if there is one.
    pub fn current_path(&self) -> Option<String> {
        let index = self.current?;
        self.tracks.get(index).cloned()
    }

    // Makes `index` the current track and returns its path.
    // Returns None (and changes nothing) if there is no such track.
    pub fn select(&mut self, index: usize) -> Option<String> {
        let path = self.tracks.get(index)?.clone();
        self.current = Some(index);
        Some(path)
    }

    // Moves to the next track. Returns None at the end of the queue.
    pub fn next(&mut self) -> Option<String> {
        let index = match self.current {
            Some(i) => i + 1,
            None => 0,
        };
        self.select(index)
    }

    // Moves to the previous track (or restarts the first one).
    pub fn previous(&mut self) -> Option<String> {
        let index = match self.current {
            Some(i) => i.saturating_sub(1),
            None => return None,
        };
        self.select(index)
    }
}