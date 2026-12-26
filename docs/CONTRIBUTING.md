# Contributing to Prism

Prism is a native Rust media player for Windows. Contributions are welcome, particularly improvements to playback reliability, native UI quality, accessibility, compatibility, resource use and local-file privacy.

## Development setup

Use PowerShell 7 or later for the native test scripts.

- Windows 10 or 11 x64.
- Stable Rust for the Windows MSVC target and a Windows 10/11 SDK.
- Official VLC 3.x x64 in its standard Program Files location. Prism dynamically uses the installed LibVLC rather than bundling VLC binaries.

Run from the repository root:

```powershell
cargo build --release --locked
cargo test --locked -- --test-threads=1
```

Add `--offline` once the Rust dependencies are cached. The built executable is `target\release\prism-player.exe`.

## Verify your change

- Prefer small, reviewable Rust changes with a focused regression test.
- Format the affected source with `cargo fmt` and check for compiler warnings.
- Test UI changes through the native Windows controls, including narrow windows, keyboard focus and the ordinary playback path.
- Use only files you own or original synthetic media. The [scripts/](../scripts/) directory includes fixture generators, native interface and playback tests, and an executable branding verifier. For example:

```powershell
.\scripts\Test-PrismPlayer.ps1 -Executable .\target\release\prism-player.exe
.\scripts\Verify-PrismBranding.ps1 -Executable .\target\release\prism-player.exe
```

These workflows use local fixtures. Do not run experimental tests against irreplaceable media or a regular user's preferences. Native rendering tests may require a usable Windows graphics session.

## Report bugs

Open an [issue](https://github.com/trywudfn/Prism-Media-Player/issues) with:

- Prism version, Windows version and installed VLC version/architecture.
- Steps to reproduce, expected result and observed result.
- Relevant media container/codec details, if known.
- For resource issues, the workload, timing and measured counter (working set or private bytes).

Remove personal file paths, names, private media, account details and other sensitive information from reports, screenshots and logs. Do not commit raw generated QA report directories or fixture media. A small synthetic fixture that reproduces a problem is preferable to uploading your own media.

## Scope and licensing

Keep Prism local-first. Avoid introducing hidden networking, remote media imports, account or telemetry dependencies, or unbounded background scans. Preserve the existing native interface and keep third-party dependencies clearly documented. Do not add media you do not own or have permission to share.

Contributions to Prism are distributed under the repository's [GPL-3.0 license](../LICENSE). Separately licensed dependencies retain their original terms.
