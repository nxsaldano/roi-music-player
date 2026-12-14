use std::error::Error;
use std::time::Duration;

pub trait MusicSource: Send + Sync {
    fn load(&self, track: &str) -> Result<(), Box<dyn Error>>;
    fn play(&self);
    fn pause(&self);
    fn stop(&self);
    fn set_volume(&self, volume: f32);
    fn is_finished(&self) -> bool;
    fn position(&self) -> Duration;
    fn duration(&self) -> Option<Duration>;
    fn seek(&self, position: Duration) -> Result<(), Box<dyn Error>>;
}