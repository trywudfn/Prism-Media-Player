# Changelog

Notable changes to Prism Media Player. The current release uses the native Windows interface and the separately installed VLC 3.x x64 playback engine.

## [0.2.2](https://github.com/trywudfn/Prism-Media-Player/releases/tag/v0.2.2) — Reliability and memory

### Playback and controls
- Release the active decoder at natural end-of-file or a terminal error, while retaining the current queue item for replay.
- Reconcile volume and mute with the newly initialized native audio output without repeatedly overriding later mixer changes.
- Preserve the original file identity for resume and restore the actual decoder position safely.
- Recover A-B looping if playback reaches end-of-file before a requested loop seek completes.
- Restore supported playback adjustments after a loop restart, clear stale track metadata, and avoid attaching subtitles to stopped or audio-only media.

### Interface and files
- Restore keyboard focus when a native control becomes unavailable and honor explicit keyboard remaps without changing normal button and slider shortcuts.
- Keep the black video matte and continuous progress rail; keep controls from overlapping at exceptionally small transient window sizes.
- Correct Windows file dialog selection parsing and bound aggregate local playlist scans.
- Preserve the first-run resume default but leave resume disabled if an existing settings file cannot be read or validated.
- Improve supported embedded artwork parsing and clean up canceled/stale thumbnail previews.

### Validation
- 53 Rust tests passed, including synthetic native decoder, artwork, thumbnail, interface and settings coverage.
- Additional native Windows playback-transition, fullscreen/maximize, control and visual checks passed with generated geometric video and silent PCM audio.
- In one synthetic test, private bytes sampled eight seconds after natural end-of-file improved from 76.38 MiB to 22.84 MiB. This is a workload-specific measurement, not a universal memory guarantee.
- Not every codec, output combination, accessibility workflow or monitor DPI arrangement has been independently tested.

## 0.2.1 — Video rendering
- Consistent black matte around the video surface.
- Continuous progress rail with native seek behavior preserved.

## 0.2.0 — Advanced playback
- Compact music mode, picture-in-picture, always-on-top and fullscreen auto-hide.
- Dark/light palettes and editable accent color.
- Audio/subtitle synchronization, native aspect/crop/zoom controls and frame stepping.
- A-B looping, optional local video resume, on-demand timeline thumbnails and customizable keyboard shortcuts.

## 0.1.4 — Volume controls
- Refine the native transport and volume interface.

## 0.1.3 — Native interface
- Native Windows button and trackbar controls.
- Compact music presentation and video-first layout.

## 0.1.2 — Local music presentation
- Local title, artist and album information; compatible embedded MP3/FLAC cover artwork.
- Native equalizer presets, media details, seek previews and focused media-key controls.
- Separate local audio, video, image and playlist file-picker filters.

## 0.1.1 — Video-first layout
- Remove the permanent header and queue sidebar.
- Keep a compact transport area with menu-based actions.

## 0.1.0 — Initial Windows player
- Local audio, video and image playback through installed LibVLC.
- Original Prism application icon, native Windows interface and playback controls.
