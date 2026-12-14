use std::error::Error;
use std::fs::File;
use std::sync::Mutex;
use std::time::Duration;

use rodio::{Decoder, OutputStream, OutputStreamBuilder, Sink, Source};

use crate::music_source::MusicSource;

pub struct LocalPlayer {
    // Never read, but it must stay alive or the audio stops
    _stream: OutputStream,
    sink: Sink,
    // Length of the current song (None if unknown). It changes on every
    // load, but our methods only get `&self`, so it sits inside a Mutex.
    duration: Mutex<Option<Duration>>,
}

impl LocalPlayer {
    pub fn new() -> Result<Self, Box<dyn Error>> {
        let stream = OutputStreamBuilder::open_default_stream()?;
        let sink = Sink::connect_new(stream.mixer());
        Ok(Self {
            _stream: stream,
            sink,
            duration: Mutex::new(None),
        })
    }
}

impl MusicSource for LocalPlayer {
    fn load(&self, track: &str) -> Result<(), Box<dyn Error>> {
        let file = File::open(track)?;
        let source = Decoder::try_from(file)?;
        // Ask for the length before `append` takes ownership of `source`
        let duration = source.total_duration();

        // Replace whatever was loaded before, then start playing
        self.sink.clear();
        self.sink.append(source);
        self.sink.play();

        *self.duration.lock().unwrap() = duration;
        Ok(())
    }

    fn play(&self) {
        self.sink.play();
    }

    fn pause(&self) {
        self.sink.pause();
    }

    fn stop(&self) {
        self.sink.clear();
        *self.duration.lock().unwrap() = None;
    }

    fn set_volume(&self, volume: f32) {
        self.sink.set_volume(volume);
    }

    fn is_finished(&self) -> bool {
        self.sink.empty()
    }

    fn position(&self) -> Duration {
        self.sink.get_pos()
    }

    fn duration(&self) -> Option<Duration> {
        *self.duration.lock().unwrap()
    }

    fn seek(&self, position: Duration) -> Result<(), Box<dyn Error>> {
        self.sink.try_seek(position)?;
        Ok(())
    }
}