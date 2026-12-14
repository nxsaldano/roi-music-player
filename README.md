<p align="center">
  <img src="resources/icon.png" width="96" alt="Roi Music Player icon">
</p>
 
<h1 align="center">Roi Music Player</h1>
 
<p align="center">
  A lightweight, fast and aesthetic local music player for Windows, written in Rust.<br>
</p>
 
<!-- Add a screenshot at docs/screenshot.png (the whole window, with an album playing) -->
<p align="center">
  <img src="docs/screenshot.png" alt="Roi Music Player screenshot">
</p>
 
## Features
 
- **Folder-based library.** Point it at a music folder and it builds the library from the folder structure.
- **Search.** Type to filter albums and artists across the whole library.
- **Playback.** MP3, FLAC, WAV and OGG through [rodio](https://github.com/RustAudio/rodio). 
- **Library management.** Add folders or single files, rescan watched folders, and remove albums or songs (right-click) or clear everything.
- **Remembers everything.** Library, song info, volume, shuffle and repeat are restored on the next start.
- **Smooth animations.** Hover fades and colour waves that spread from the point you click, all drawn with egui. Animations only run while something is moving.
- **Light on resources.** Native Rust (no web view), virtualized lists, lazy loading of covers and song lengths. Built to stay fast with ~8,000 songs on a slow hard drive.
 
## Keyboard shortcuts
 
| Key | Action |
| --- | --- |
| `Space` | Play / pause |
| `Left` / `Right` | Seek 5 seconds back / forward |
| `Ctrl` + `Left` / `Right` | Previous / next song |
| `Up` / `Down` | Volume up / down |
| `M` | Mute / unmute |
| `Ctrl` + `F` | Jump to the search box (`Esc` clears it) |
 
Mouse: click an album to open it, double-click to play it. In an album, click selects a song and double-click plays it. Right-click for more options.
 
## Build and run
 
You need [Rust](https://rustup.rs/) (edition 2024, so a recent stable toolchain).
 
```sh
git clone https://github.com/nxsaldano/roi-music-player.git
cd roi-music-player
cargo run --release
```
 
Developed and tested on Windows with FLAC and MP3 files. Other platforms are untested.
 
The first build downloads and compiles egui and friends, which takes a few minutes. Debug builds are also fast on purpose: `Cargo.toml` compiles the dependencies with optimizations even in debug mode, since egui is very slow otherwise.
 
Run the tests with:
 
```sh
cargo test
```
 
## How it is organized
 
| File | What it does |
| --- | --- |
| `main.rs` | Opens the window and starts the app |
| `app.rs` | The app itself: layout, library actions, shortcuts, background messages |
| `music_source.rs` | The `MusicSource` trait: what any audio source must be able to do |
| `local_player.rs` | `MusicSource` for local files (rodio) |
| `queue.rs` | The play queue: order, shuffle, repeat |
| `autoplay.rs` | Starts the next song when one ends |
| `scanner.rs` | Finds audio files in folders (and rescans them) |
| `metadata.rs` | Reads tags, song lengths and cover art (embedded or `cover.jpg` etc. in the folder) |
| `library.rs` | The folder tree, natural sorting and search |
| `covers.rs` | Background thumbnail maker with a disk cache |
| `palette.rs` | Blurred backdrop and accent color from a cover |
| `theme.rs` | Colors, spacing and the animated accent |
| `widgets.rs` | Custom animated widgets: buttons, rows, tiles, sliders, icons |
 
Slow work (scanning folders, reading tags and covers) runs on background threads and reports back through channels, so the window never freezes. The `MusicSource` trait keeps the player independent from where the music comes from, which leaves room for other sources later.
 
Your data (library, thumbnail cache) is stored in the app data folder (on Windows, under `%APPDATA%\Roi Music Player`). Deleting the `covers` folder there regenerates all thumbnails.
 
## Roadmap
 
- [ ] Windows media keys and the system volume popup
- [ ] Gapless playback
- [ ] Drag and drop folders onto the window
- [ ] A font that covers Japanese and other scripts
- [ ] Sorting and browsing by tags (artist, album, year), not only by folder
- [ ] Verified M4A / AAC support
- [ ] Executable icon and a downloadable release
- [ ] Other music sources through `MusicSource` (streaming services, as far as their APIs allow)
 
## License
 
MIT. See `LICENSE`.
