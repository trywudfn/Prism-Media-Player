# Prism Player user guide

Prism is a native video and audio player for 64-bit Windows 10/11. It uses VideoLAN's installed LibVLC engine for media decoding rather than bundling another copy of VLC.

## 1. Get started

1. Install the official **64-bit VLC 3.x** for Windows from [VideoLAN](https://www.videolan.org/vlc/). Use the usual installation directory, `C:\Program Files\VideoLAN\VLC`. Prism currently looks for `libvlc.dll` there and checks that its version is 3.x.
2. Download the portable Windows ZIP from [Releases](https://github.com/trywudfn/Prism-Media-Player/releases), then extract the entire folder, keeping the included license notices.
3. Open `Prism Player.exe` from the extracted folder. Nothing needs to be signed in, and VLC's normal application does not need to be running.
4. Choose **Open** (or press **Ctrl+O**) and select your media.

Keep VLC installed and up to date; Prism uses its codecs. If Prism says the playback engine was not found or is incompatible, check the VLC architecture, version, and install location. Do not obtain individual DLL files from unofficial download sites.

Prism is a standalone application executable, not a system-wide codec pack. It does not need to replace the Windows default media player. When downloading any executable, use the project's official release page and verify its published integrity hash if available.

## 2. Open and manage media

| Action | How |
| --- | --- |
| Open files | Choose **Open**, press Ctrl+O, or drop supported local files onto the player. A new selection replaces the current queue. |
| Add files | Open the bottom-right media menu and select **Add files**, or use Ctrl+Shift+O. This appends to the current queue. |
| Choose an item | Select **Play playlist item** in the media menu, or use Ctrl+L. |
| Previous/next | Use the transport buttons or P/N. |
| Remove an item | Use **Remove current playlist item**; the file itself is not deleted. |
| Clear the queue | Use **Clear playlist**. This stops playback and clears the in-memory queue, not the original files. |

The file dialog separates video, audio, images, and local playlists. An imported M3U/M3U8 file must be UTF-8 and contain ordinary local file paths. Relative paths are interpreted relative to the playlist. Remote entries, nested playlists, network locations, and unsuitable path types are not supported. The queue retains up to 512 items for the current session. It is not a streaming playlist player or a permanent media library.

### Format compatibility

Common accepted extensions include:

- **Video:** MP4, MKV, MOV, WebM, AVI, MPEG, and TS.
- **Audio:** MP3, AAC/M4A, FLAC, WAV, Opus, Ogg, and WMA.
- **Images:** common local image types, including PNG, JPEG, BMP, and GIF where the installed decoder can handle them.
- **Subtitles:** SRT, ASS, SSA, VTT, and other supported local subtitle formats.

The filename extension is only an initial selection check. Actual playback depends on the codecs, container, file integrity, and capabilities of the installed VLC engine. Not every codec, uncommon variant, or damaged file is supported. Prism does not bypass DRM or download music or streaming-service catalogs.

## 3. Playback and display

The slim bottom bar contains the native playback, volume, seek, fullscreen, and media-menu controls. Drag the seek thumb to preview a position, then release it to seek. When a file is seekable, keyboard shortcuts can also move through it.

- **Video:** The media surface fills the window above the control bar. Black margins may remain to preserve the video's original aspect ratio. Use **Video display** in the media menu for aspect ratio, crop, and zoom presets.
- **Music:** Supported tags display local title, artist, and album information; compatible embedded MP3/FLAC PNG or JPEG artwork may be shown. Missing or unsupported artwork falls back to the player's ordinary presentation. No online metadata or artwork service is involved.
- **Fullscreen:** Press F11 or use the fullscreen button. While video is playing, the controls can automatically hide after a short idle period. Move the pointer or press an applicable shortcut to reveal them. Escape exits fullscreen. This option is configurable.
- **Compact music / picture-in-picture:** Use the corresponding options in the media menu. These resize the same native player into a compact, always-on-top window. Picture-in-picture is not a separate decoder or second video stream. Escape returns to the previous window mode. Normal-window always-on-top is separately configurable.
- **Timeline thumbnails:** When enabled, hover over the video's seek bar to request a bounded preview. This uses a separate local decode and does not seek the main playback position. Some files, codecs, or frames may not produce a preview.

### Audio, subtitles and advanced controls

Open the bottom-right media menu:

- **Playback speed:** choose a supported rate (normal speed is 1×).
- **Audio track / Subtitles:** select an available track. To load an external subtitle, select **Subtitles**, then **Load local subtitle**. Automatic subtitle discovery is disabled in Prism.
- **Audio equalizer:** select a native LibVLC preset or choose **Off** to return to the original sound.
- **Audio & subtitle synchronization:** adjust the selected input delay in positive or negative 100 ms increments, or reset it to zero. Decoder/track capability determines whether an adjustment is available.
- **Media information:** display the selected file's name, local tags, format extension, and known duration.
- **Next video frame:** request a frame step on compatible video. Actual decoding behavior depends on VLC.
- **A-B loop:** set point A, play or seek to a later point, then set B. The points must be at least half a second apart and leave a small margin before the file's end. **Clear A-B loop** removes the range. Use **Repeat current item** to repeat the whole file instead. If a decoder must reopen the media after a missed loop boundary, compatible tuning is restored on a best-effort basis.

## 4. Default keyboard shortcuts

These shortcuts are configurable through **Customize shortcuts** in the media menu. The current assigned combinations appear in the application's **Keyboard shortcuts** help.

| Shortcut | Action |
| --- | --- |
| Ctrl+O | Open files |
| Ctrl+Shift+O | Add files |
| Ctrl+L | Choose a playlist item |
| Shift+F10 / Menu key | Media menu |
| Space | Play or pause |
| S | Stop |
| P / N | Previous / next |
| Left / Right | Seek backward / forward 5 seconds |
| Up / Down | Volume up / down |
| M | Mute / unmute |
| F11 | Fullscreen |
| Escape | Exit fullscreen or compact mode |
| Ctrl+Right | Next video frame |
| Ctrl+Shift+A | Set A (loop start) |
| Ctrl+Shift+B | Set B (loop end) |
| Ctrl+Shift+C | Clear A-B loop |
| Ctrl+Shift+M | Compact music mode |
| Ctrl+Shift+P | Picture-in-picture mode |
| Ctrl+Shift+T | Toggle normal-window always-on-top |

Tab and Shift+Tab move keyboard focus among enabled native controls. With a native button or slider focused, unmodified Space and arrow keys normally operate that control; an explicit custom remap to a different action can override the default. Supported media keys work when the player receives the relevant input.

## 5. Appearance, resume and privacy

Open the media menu:

- **Appearance**: choose Dark or Light, select a custom accent, or reset the accent.
- **Hide controls in fullscreen** and **Timeline thumbnails**: switch these optional behaviors on or off.
- **Resume video position**: enabled by default for matching, seekable local videos. Prism stores a recent position and tries to continue when the same file is reopened. Positions near the beginning or end are not retained, and changed file identity does not inherit the previous position.
- **Clear saved resume positions** removes the stored positions. Turning resume off also clears the resume records when preferences are saved.

The normal settings location is:

```text
%LOCALAPPDATA%\PrismPlayer\settings.json
```

This small local file stores preferences and optional resume records. A resume record contains an opaque SHA-256 file-identity digest and playback position, not a filename, title, raw media path, or media content. It is not encrypted. The digest is based on local file identity, not a hash of the complete media contents. The queue itself is in-memory only.

Prism has no account requirement, built-in analytics or media catalog. It disables VLC's network metadata fetching, but it does not place the decoder in a network or process security sandbox. Windows and VLC may have their own behavior outside Prism's settings. Keep the system and decoder updated and play files from trusted sources.

## 6. Troubleshooting

| Problem | Check |
| --- | --- |
| Playback engine unavailable | Confirm that the official x64 VLC 3.x is installed under its usual Program Files location. |
| Video or audio will not play | Test the same local file in VLC itself. The installed decoder may not support its codec/container, or the file may be damaged. |
| Missing album cover | The file may have no supported embedded cover artwork. Prism intentionally does not download one. |
| Subtitle missing | Explicitly load a compatible local subtitle from the media menu. Check the chosen subtitle track and delay. |
| Black bars in video | This is often ordinary aspect-ratio preservation, not a rendering failure. Review the aspect, crop and zoom options if needed. |
| Media resumes unexpectedly | Disable resume or use **Clear saved resume positions**. |
| Thumbnail unavailable | Some formats cannot produce a local preview; the main file may still play normally. |

For a reproducible bug, use [GitHub Issues](https://github.com/trywudfn/Prism-Media-Player/issues). Include the Prism and VLC versions, Windows version, steps, and the behavior you expected. For security concerns, follow the [security policy](../SECURITY.md). Do not attach private files, copyrighted media, personal paths, or secrets.
