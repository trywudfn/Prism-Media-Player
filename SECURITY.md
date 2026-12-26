# Security policy

Prism Player is a local Windows media player that uses the separately installed VideoLAN LibVLC playback engine. It is not a security or anonymity tool, and it is not an operating-system sandbox for untrusted media.

## Supported release

Please reproduce reports on the latest published Prism release and a compatible, up-to-date official 64-bit VLC 3.x installation. Older Prism releases may lack corrections. There is no guaranteed security maintenance schedule.

## Report a security issue

- If **Report a vulnerability** is available in this repository's [Security tab](https://github.com/trywudfn/Prism-Media-Player/security), please use it for sensitive findings.
- If private vulnerability reporting is unavailable, open a brief, non-sensitive [GitHub issue](https://github.com/trywudfn/Prism-Media-Player/issues) asking the repository owner how to share the details. Do not post exploit details, private files, credentials, or personal information publicly.

Useful reports include the Prism release, Windows version, installed VLC version, a description of the unexpected behavior, and the smallest reproducible steps. If a media file is necessary, prefer a harmless, synthetic reproduction that you have permission to share. Do not publish files containing private or copyrighted media, device-specific paths, or secrets.

Ordinary crashes and playback/UI bugs that do not involve sensitive security information can be reported in GitHub Issues.

## Security and privacy boundaries

- Prism is designed for local file playback. Its picker rejects unsupported, nonlocal, and unsuitable redirected paths, and its playlist importer does not pass playlist URLs to the decoder.
- Prism disables LibVLC network metadata fetching and automatic subtitle discovery. These settings are **not** an operating-system network or process isolation guarantee. Malformed files and vulnerabilities in native decoders remain a risk.
- No account is necessary and Prism does not include built-in analytics or telemetry. Optional resume records are stored on the computer; they are not an encrypted vault.
- Playback and image decoding rely on external native components. Obtain VLC from [VideoLAN](https://www.videolan.org/vlc/), keep Windows and VLC patched, and use media from sources you trust.

For a finding specific to VLC/LibVLC rather than Prism, consider VideoLAN's upstream reporting channels as appropriate. Do not test security issues against other people's systems without permission.
