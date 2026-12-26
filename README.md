<p align="center">
  <img src="assets/prism.png" alt="Prism player logo" width="112">
</p>

<h1 align="center">Prism Media Player</h1>
<p align="center"><strong>A lightweight, local-first media player for Windows.</strong></p>
<p align="center">
  <a href="https://github.com/trywudfn/Prism-Media-Player/releases/latest">Download latest release</a>
  &nbsp;·&nbsp;
  <a href="CHANGELOG.md">Changelog</a>
  &nbsp;·&nbsp;
  <a href="CONTRIBUTING.md">Contributing</a>
  &nbsp;·&nbsp;
  <a href="LICENSE">GPL-3.0</a>
</p>

Prism is a native Rust desktop application built around the idea that a media player should get out of the way. It uses Windows controls and the established LibVLC playback engine, without running a browser-based interface or opening a separate VLC window. The focus is local video, music, images, playlists and a compact, responsive desktop experience.

## Interface

The following screenshots show the actual native client of version 0.2.2, captured during synthetic-media testing. The compact capture shows its controls and video area; the test harness does not capture decoded video pixels.

<p align="center">
  <img src="docs/screenshots/Prism-0.2.2-render-idle.png" alt="Prism native idle client" width="780">
  <br><em>Native idle client</em>
</p>
<p align="center">
  <img src="docs/screenshots/Prism-0.2.2-render-compact.png" alt="Prism compact native controls with black video area" width="544">
  <br><em>Compact native controls</em>
</p>

<p align="center">
  <img src="docs/screenshots/Prism-0.2.2-render-music.png" alt="Native music player with synthetic geometric cover art" width="780">
  <br><em>Music playback with synthetic test artwork</em>
</p>

## Download

| | Requirement |
|---|---|
| Platform | Windows 10 or 11, x64 |
| Playback engine | Official **64-bit VLC 3.x**, installed in its standard Program Files location |
| Release | [Download the latest portable Windows ZIP](https://github.com/trywudfn/Prism-Media-Player/releases/latest) |

1. Install [VLC from VideoLAN](https://www.videolan.org/vlc/) if you do not already have VLC 3.x (64-bit).
2. Download the portable Windows ZIP from the release assets (version 0.2.2: `Prism-0.2.2-windows-x64.zip`).
3. Extract the ZIP to a folder, keeping the included license notices and checksum. Verify the executable against the provided checksum.
4. Open `Prism Player.exe`, then select or drag in a local media file.

Prism loads `C:\Program Files\VideoLAN\VLC\libvlc.dll`. The decoder engine and its plugins are **not bundled** with Prism, so a separate supported VLC installation is required. VLC 4.x and 32-bit installations are not supported by this build. Prism's executable is unsigned; Windows may display a reputation warning. Always obtain the package from the official repository and verify the included executable checksum. Do not disable your Windows security tools.

## Features

| Playback | Desktop experience |
|---|---|
| Local video, music and image playback | Native Windows transport controls |
| Seek, volume, mute and playback speed | Minimal video-first interface |
| Audio tracks and external subtitles | Fullscreen with optional auto-hidden controls |
| Audio and subtitle synchronization | Compact music mode and floating picture-in-picture |
| Aspect ratio, crop and zoom presets | Always-on-top mode |
| Forward frame stepping and A-B loop | Dark/light themes and custom accent |
| Local M3U/M3U8 playlists | Customizable keyboard shortcuts |
| On-demand video timeline thumbnails | Local resume positions with clear/disable controls |
| Song metadata, embedded cover artwork and EQ presets | No account required |

Compatible formats depend on the installed VLC engine and its plugins. Common examples include MP4, MKV, MOV, WebM, AVI, MPEG, MP3, AAC, FLAC, WAV and Ogg. Local compatible embedded MP3/FLAC artwork is supported. Unusual codecs, damaged media, unsupported previews or copy-protected content may not play. Playback settings such as crop, zoom, sync and frame stepping can also depend on the underlying codec and output.

## Privacy and performance

- Prism's own application does not implement an account system, advertising, analytics or telemetry.
- Media selection and playlists are local. Network paths and remote playlist entries are not supported, and the application asks LibVLC not to retrieve metadata over the network. Prism does not provide a network sandbox for every third-party decoder or plugin.
- Preferences are kept in a local JSON file under `%LOCALAPPDATA%\PrismPlayer`. Resume is enabled on first use and can be disabled or cleared in Settings. Resume entries contain an opaque SHA-256 file identity and playback position, not the original filename, path or title. A hash is not encryption or a guarantee against guessing.
- Prism 0.2.2 releases its decoder after natural end-of-file, preserving the selected item for replay.

### Measured resource use

In an isolated Windows test using synthetic geometric video and silent audio, eight seconds after natural playback ended:

| Build | Private bytes | Working set |
|---|---:|---:|
| Previous baseline | 76.38 MiB | 69.86 MiB |
| Prism 0.2.2 | **22.84 MiB** | **39.75 MiB** |

This is one measured workload, not a universal RAM claim or a maximum during playback. Memory use depends on the media, codecs, hardware and output configuration.

## Build from source

Requirements: Rust stable with the Windows MSVC toolchain, a Windows 10/11 SDK, and an existing VLC 3.x x64 installation for playback/testing.

```powershell
cargo build --release --locked
```

The executable is created at `target\release\prism-player.exe`. If dependencies are already cached, an offline build is possible:

```powershell
cargo build --release --locked --offline
```

`build.rs` links the original Windows icon, version information and manifest using the installed SDK resource compiler. Run `cargo test --locked -- --test-threads=1` for standard tests. The repository also contains native Windows test scripts and synthetic fixture generators in [scripts/](scripts/). See [Contributing](CONTRIBUTING.md) and the [build guide](docs/BUILD.md) for reproduction guidance.

For more help, see the [User guide](docs/USER-GUIDE.md).

## License

Prism is released under the [GNU General Public License, version 3](LICENSE). VideoLAN's LibVLC is a separately installed third-party playback dependency and retains its own licensing. See [third-party notices and exact dependency source links](THIRD-PARTY-NOTICES.md). See [LibVLC documentation](https://videolan.videolan.me/vlc-3.0/) for the playback interface.

Prism is an independent media player; it is not affiliated with VideoLAN.
