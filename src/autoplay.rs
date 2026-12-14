use std::sync::Mutex;

use crate::music_source::MusicSource;
use crate::queue::Queue;

// called every few hundred milliseconds
pub fn advance_if_finished(source: &dyn MusicSource, queue: &Mutex<Queue>) {

    // no other command can change the queue or load a song while we look at it
    let mut queue = queue.lock().unwrap();

    if queue.current().is_none() || !source.is_finished() {
        return;
    }

    // At the end of the queue `auto_next()` returns None and nothing happens
    if let Some(path) = queue.auto_next() {
        // If this file can't be loaded, the queue has still moved on,
        // so the next call will try the song after it
        let _ = source.load(&path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::error::Error;
    use std::time::Duration;

    // A pretend player that records what it was asked to load
    struct FakeSource {
        finished: Mutex<bool>,
        loaded: Mutex<Vec<String>>,
    }

    impl FakeSource {
        fn new(finished: bool) -> Self {
            Self {
                finished: Mutex::new(finished),
                loaded: Mutex::new(Vec::new()),
            }
        }

        fn loaded(&self) -> Vec<String> {
            self.loaded.lock().unwrap().clone()
        }
    }

    impl MusicSource for FakeSource {
        fn load(&self, track: &str) -> Result<(), Box<dyn Error>> {
            self.loaded.lock().unwrap().push(track.to_string());
            if track == "bad.mp3" {
                return Err("cannot decode".into());
            }
            // A real player is busy again after loading a song
            *self.finished.lock().unwrap() = false;
            Ok(())
        }
        fn play(&self) {}
        fn pause(&self) {}
        fn stop(&self) {
            *self.finished.lock().unwrap() = true;
        }
        fn set_volume(&self, _volume: f32) {}
        fn is_finished(&self) -> bool {
            *self.finished.lock().unwrap()
        }
        fn position(&self) -> Duration {
            Duration::ZERO
        }
        fn duration(&self) -> Option<Duration> {
            None
        }
        fn seek(&self, _position: Duration) -> Result<(), Box<dyn Error>> {
            Ok(())
        }
    }

    fn queue_of(names: &[&str]) -> Mutex<Queue> {
        let mut queue = Queue::new();
        queue.add(names.iter().map(|n| n.to_string()).collect());
        Mutex::new(queue)
    }

    #[test]
    fn does_nothing_if_nothing_was_started() {
        let source = FakeSource::new(true);
        let queue = queue_of(&["a.mp3", "b.mp3"]);
        advance_if_finished(&source, &queue);
        assert!(source.loaded().is_empty());
    }

    #[test]
    fn does_nothing_while_a_song_is_playing() {
        let source = FakeSource::new(false);
        let queue = queue_of(&["a.mp3", "b.mp3"]);
        queue.lock().unwrap().select(0);
        advance_if_finished(&source, &queue);
        assert!(source.loaded().is_empty());
    }

    #[test]
    fn starts_the_next_song_when_one_ends() {
        let source = FakeSource::new(true);
        let queue = queue_of(&["a.mp3", "b.mp3", "c.mp3"]);
        queue.lock().unwrap().select(0);

        advance_if_finished(&source, &queue);
        assert_eq!(source.loaded(), vec!["b.mp3"]);
        assert_eq!(queue.lock().unwrap().current(), Some(1));

        // The new song is playing now, so a second call changes nothing
        advance_if_finished(&source, &queue);
        assert_eq!(source.loaded(), vec!["b.mp3"]);
    }

    #[test]
    fn stops_quietly_at_the_end_of_the_queue() {
        let source = FakeSource::new(true);
        let queue = queue_of(&["a.mp3", "b.mp3"]);
        queue.lock().unwrap().select(1);

        for _ in 0..3 {
            advance_if_finished(&source, &queue);
        }
        assert!(source.loaded().is_empty());
        assert_eq!(queue.lock().unwrap().current(), Some(1));
    }

    #[test]
    fn skips_a_file_that_cannot_be_loaded() {
        let source = FakeSource::new(true);
        let queue = queue_of(&["a.mp3", "bad.mp3", "c.mp3"]);
        queue.lock().unwrap().select(0);

        advance_if_finished(&source, &queue); // tries bad.mp3, fails
        advance_if_finished(&source, &queue); // moves on to c.mp3
        assert_eq!(source.loaded(), vec!["bad.mp3", "c.mp3"]);
        assert_eq!(queue.lock().unwrap().current(), Some(2));
    }

    #[test]
    fn repeat_all_wraps_back_to_the_first_song() {
        let source = FakeSource::new(true);
        let queue = queue_of(&["a.mp3", "b.mp3"]);
        {
            let mut q = queue.lock().unwrap();
            q.set_repeat(crate::queue::RepeatMode::All);
            q.select(1);
        }

        advance_if_finished(&source, &queue);
        assert_eq!(source.loaded(), vec!["a.mp3"]);
        assert_eq!(queue.lock().unwrap().current(), Some(0));
    }

    #[test]
    fn repeat_one_replays_the_current_song() {
        let source = FakeSource::new(true);
        let queue = queue_of(&["a.mp3", "b.mp3"]);
        {
            let mut q = queue.lock().unwrap();
            q.set_repeat(crate::queue::RepeatMode::One);
            q.select(0);
        }

        advance_if_finished(&source, &queue);
        assert_eq!(source.loaded(), vec!["a.mp3"]);
        assert_eq!(queue.lock().unwrap().current(), Some(0));
    }
}