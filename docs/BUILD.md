# Building Prism

## Requirements

- Windows x64, stable Rust MSVC toolchain and the Windows 10/11 SDK.
- PowerShell 7 or later for native regression scripts.
- A separately installed official 64-bit VLC 3.x in the standard Program Files location for playback and native testing.

The 0.2.2 public Windows binary was built with Rust 1.95.0 and the lockfile in this release. The project's Windows SDK resource compiler is discovered by `build.rs`. It embeds the original icon, manifest and product version; no VLC DLL or plugin is included in the repository or release archive.

```powershell
cargo build --release --locked
```

The distributed build additionally remaps the local Windows account directory to a neutral compiler path, to avoid embedding a developer's home/build path in panic strings. To do the same, from PowerShell:

```powershell
$env:CARGO_ENCODED_RUSTFLAGS = "--remap-path-prefix=$env:USERPROFILE=prism-build"
cargo build --release --locked
Remove-Item Env:CARGO_ENCODED_RUSTFLAGS
```

The output is `target\release\prism-player.exe`. Source matching the release is available at its Git tag and in GitHub's automatic source archives. Exact dependency source versions and checksums are recorded in [THIRD-PARTY-NOTICES.md](../licenses/THIRD-PARTY-NOTICES.md) and [Cargo.lock](../Cargo.lock). Builds on different computers/toolchains may not be byte-for-byte identical.

For native tests, keep actual media and preferences separate. Generate a fresh synthetic fixture directory and run the test suites from the repository root:

```powershell
$fixture = Join-Path ([IO.Path]::GetTempPath()) ("Prism-Test-" + [guid]::NewGuid().ToString("N"))
$env:PRISM_THUMB_FIXTURE = [string](& .\scripts\New-PrismAdvancedFixtures.ps1 -Directory $fixture -IncludeMusicFixtures)
cargo test --locked -- --include-ignored --test-threads=1
.\scripts\Verify-PrismBranding.ps1 -Executable .\target\release\prism-player.exe
.\scripts\Test-PrismTransitions.ps1 -Executable .\target\release\prism-player.exe -ExpectReleased
```

Test output may contain local paths, graphics measurements and synthetic captures; review and redact before sharing any output. The fixtures are original geometric video/imagery and silence. No network media catalog or download is required.