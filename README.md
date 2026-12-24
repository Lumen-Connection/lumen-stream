<div align="center">

<h1>
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/brand/logo-fundo-escuro.svg">
  <img src="assets/brand/logo-fundo-claro.svg" alt="Volumen" width="420">
</picture>
</h1>

**Download, convert and listen. One native app for your media, with no accounts and no tracking.**

Video and audio from every site `yt-dlp` supports, a full music library and player, sync with your phone over your own Wi-Fi, and native PDF conversion.

![Rust](https://img.shields.io/badge/Rust-2024-CE422B?logo=rust&logoColor=white)
![egui](https://img.shields.io/badge/egui%20%2F%20eframe-0.38-2FE6C8)
![Windows](https://img.shields.io/badge/Windows-x64-0078D6?logo=windows&logoColor=white)
![SQLite](https://img.shields.io/badge/SQLite-local-003B57?logo=sqlite&logoColor=white)
![License](https://img.shields.io/badge/license-AGPL--3.0-blue)

</div>

![Volumen home screen](assets/screenshots/home.png)

| Songs and queue | Full-screen player | Themes |
| --- | --- | --- |
| ![Song list with the queue panel](assets/screenshots/library.png) | ![Full-screen player](assets/screenshots/player.png) | ![Theme gallery](assets/screenshots/themes.png) |

## About

**Volumen** is a native desktop app that centralizes media downloading in one efficient
place. You paste a link, pick a format, and it fetches the file through `yt-dlp` + `ffmpeg`,
organizing everything into a local library you fully control. No accounts, no telemetry — your
history stays on your machine, in a local SQLite database.

Volumen is the new name of **Lumen Stream**. Update as usual: files, history and settings stay where they
are. The executable, the data folder and the repository keep the old name so nothing breaks.

Since 2.0 it also includes everything **Lumen Music** did. On first run it copies the library,
playlists, likes and paired phones from Lumen Music, and leaves the old app's data untouched.

It is the community "media" project of the [Lumen Connection](https://lumenconnection.com.br/)
ecosystem, built to stop the abusive monetization of media download hubs by offering a free, open,
tracking-free alternative. Written in **Rust** with an immediate-mode UI for native performance and
low memory use.

## Features

### Downloading
- **Video and audio** from every source `yt-dlp` supports, with format and quality selection
- **Subtitles**, playlists, and **batch** downloads from a list of links
- **Spotify metadata** resolved automatically (title/artist) for cleaner filenames
- **Live stream recording** straight to disk
- **Direct links** to images and GIFs saved as the original file, and any video clipped into a GIF

### Music
- **Library** by song, album and artist, from your folders and from what you download
- **Artist pages** with top songs, albums and features, and corrections you can undo when a credit is split wrong
- **Search palette** (Ctrl + K) with covers, grouped by song, artist, album and playlist
- **Playlists**, pin the ones you want in the sidebar, likes, play queue with drag to reorder, shuffle, repeat and sleep timer
- **Import playlists** from public Spotify or YouTube links, matching each song before downloading
- **Synced lyrics** from embedded tags, `.lrc` files or LRCLIB, with a translation you paste, search by line and a verse saved as a picture
- **Mood radio**, a **path between two songs** and **sorting by tempo and key**, from an analysis done on your computer
- **Library to-dos**: fill in album, year, genre and credits from MusicBrainz, or identify a song by sound with AcoustID. Online searches are off until you turn them on, and you review every change
- **Gapless playback**, with an optional crossfade of up to 12 seconds, or skipping the silence between songs
- **Automatic playlists**: a new one every Monday, most played, recently added, forgotten likes and never played, plus your own built from rules
- **Followed playlists**: check a Spotify or YouTube link again and download only what is new
- **Song radio**, M3U import and export, and a sleep timer that can stop at the end of the song
- **Mini player** always on top, with the current lyric line, and optional playback from the system tray
- **Library repair**: find missing files, duplicates and wrong durations
- **Backup and restore** of your library, playlists, history and settings in one file
- **Recap** of your listening per month and year, with a card or festival poster you can save as PNG, and a time machine to replay any month
- **Playlist folders**
- **Edit a song** and its **cover** right in the file: title, artist, album, genre, year, track, key and BPM. Edit many at once, with undo
- **Media keys** and system media controls, plus a full-screen player with a vinyl mode
- **Music videos**: watch a song's video in the full-screen player, from a file or found on YouTube
- **Phone sync** over your local network, paired with a one-time PIN. Off by default. The phone can also be the remote control

### Appearance
- **54 themes**, dark and light, or follow the system
- **Any accent colour**, or let it follow the cover of the song playing
- **Theme editor** with live preview; copy a theme as text and share it

### Queue and organization
- **Resumable queue** with rate limiting, concurrent fragments, and automatic retry
- **Automatic organization** into folders, with optional copy to a cloud folder
- **Tracked folders** you can open, rename, and manage from inside the app

### Conversion
- **Video, audio and images** to the common formats (MP4, MKV, WebM, MOV, AVI, MP3, M4A, FLAC, Opus, WAV, AIFF, PNG, JPG, WebP, AVIF, GIF, ICO, PDF and more), with `ffmpeg` under the hood
- **Native PDF conversion** for documents and spreadsheets — no LibreOffice required

### History
- **Gallery** of everything you've downloaded, with thumbnails
- Favorites, statistics, and audio transcription (Whisper)
- **Safe deletion** — files go to the system Recycle Bin (recoverable) before anything is erased

### Privacy and safety
- **Zero tracking.** No telemetry, analytics, or beacons of any kind
- **Everything local.** History (downloads and listening) and settings live in SQLite and JSON under your user directory
- **Music videos are searched only on request.** The app shows the exact text before sending it to YouTube, and
  you can turn the search off
- Interface available in **Portuguese and English**

## Tech stack

- **Language:** Rust (2024 edition)
- **UI:** egui / eframe (immediate mode)
- **Storage:** SQLite (local database) + JSON config
- **Media:** `yt-dlp` + `ffmpeg`, fetched on demand on first use
- **Audio:** decoded by `ffmpeg`, played through rodio / WASAPI

## Requirements

- Windows 10 or later
- [Visual C++ for Visual Studio 2015–2022 x64](https://aka.ms/vs/17/release/vc_redist.x64.exe)
- [Rust toolchain](https://rustup.rs/) (only for building from source)

## Building

```sh
cargo build --release
```

The `lumen-stream.exe` binary lands in `target/release/`. On first run, the helper binaries
(`yt-dlp`, `ffmpeg`) are downloaded automatically as needed.

To try a build without touching your real data, point `LUMEN_DATA_DIR` at an empty folder before
starting it.

## Brand

Logo files, colours and usage rules are in [`assets/brand`](assets/brand), with a
[manual in Portuguese](assets/brand/manual-volumen.pdf).

## Credits

The 2.0 layout was inspired by [Kopuz](https://github.com/Kopuz-org/kopuz). No code was copied.

## License

Built by [Lumen Connection](https://lumenconnection.com.br/), distributed under the
[AGPL-3.0](LICENSE) license. Free, copyleft, and non-commercial software — designed to
decentralize digital control and protect the user.

<div align="center">

Made with Rust • ◆ Lumen Connection

</div>
