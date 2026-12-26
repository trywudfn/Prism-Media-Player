# Third-party notices

Prism Media Player is licensed under GPL-3.0-only (see [LICENSE](LICENSE)). Third-party components retain their respective licenses and copyright notices. These notices describe the locked dependencies and the tested Windows x86-64 MSVC release; they do not imply that every locked package is linked into the executable.

## Rust dependencies

The exact dependency graph is pinned by [Cargo.lock](Cargo.lock), whose SHA-256 for this release is `3ffd58d5eed158bbe23512c8d8ca175c6ca7e1091c31a0a6eafe8b88ac8a4dce`. The table records the source archive and SHA-256 from the lock file. The active dependency graph was checked using Cargo's locked, offline Windows x86-64 MSVC target. Build-time packages do not necessarily appear in the runtime executable.

The license choices used here are permissive licenses compatible with GPLv3: MIT where available, including memchr's MIT option, and the additional required Unicode-3.0 terms for unicode-ident. Both alternative license texts are preserved wherever provided. See [Apache's GPL compatibility explanation](https://apache.org/licenses/GPL-compatibility.html) and the [Unicode license policy](https://unicode.org/policies/licensing_policy.html). The original license notices are preserved without changing the packages' licensing terms.

| Package | Version | License expression | Scope | Exact source archive | SHA-256 | Notices |
|---|---|---|---|---|---|---|
| `itoa` | 1.0.19 | MIT OR Apache-2.0 | Active graph | [archive](https://static.crates.io/crates/itoa/itoa-1.0.19.crate) | `3bd1574e617a9a6c1f8f8181bd7e841e1f20e4277607ef28945765188d6284d4` | [files](licenses/itoa-1.0.19/) |
| `memchr` | 2.8.4 | Unlicense OR MIT | Active graph | [archive](https://static.crates.io/crates/memchr/memchr-2.8.4.crate) | `4566d79b1fa17cb1520b5ec00f8d8865b2121b8e2e27a6ebbac504f45d86eb36` | [files](licenses/memchr-2.8.4/) |
| `proc-macro2` | 1.0.107 | MIT OR Apache-2.0 | Build-time | [archive](https://static.crates.io/crates/proc-macro2/proc-macro2-1.0.107.crate) | `985e7ec9bb745e6ce6535b544d84d6cd6f7ad8bd711c398938ae983b91a766d9` | [files](licenses/proc-macro2-1.0.107/) |
| `quote` | 1.0.47 | MIT OR Apache-2.0 | Build-time | [archive](https://static.crates.io/crates/quote/quote-1.0.47.crate) | `1fbf4db142a473a8d80c26bbf18454ed458bf8d26c8219c331daecfdbd079001` | [files](licenses/quote-1.0.47/) |
| `serde` | 1.0.230 | MIT OR Apache-2.0 | Active graph | [archive](https://static.crates.io/crates/serde/serde-1.0.230.crate) | `8437a8b4601ee770ce0c773480d21c760ee62f8fd64acfa662c4ab70a984f7a9` | [files](licenses/serde-1.0.230/) |
| `serde_core` | 1.0.230 | MIT OR Apache-2.0 | Active graph | [archive](https://static.crates.io/crates/serde_core/serde_core-1.0.230.crate) | `10d1b8f4d9b0d838d1d99669695e4f1624eee663c864b8082bf19e9ee97d9d28` | [files](licenses/serde_core-1.0.230/) |
| `serde_derive` | 1.0.230 | MIT OR Apache-2.0 | Build-time | [archive](https://static.crates.io/crates/serde_derive/serde_derive-1.0.230.crate) | `b0ae7ca74a3d1f19b1f0505dd53c9be96d8f4b54175516764124da7422cfb85e` | [files](licenses/serde_derive-1.0.230/) |
| `serde_json` | 1.0.157 | MIT OR Apache-2.0 | Active graph | [archive](https://static.crates.io/crates/serde_json/serde_json-1.0.157.crate) | `debc07d7854b58dfc9e9b75c1ed833dbc8fa7e5a1458fc0c7e33d217567eb9cc` | [files](licenses/serde_json-1.0.157/) |
| `syn` | 3.0.10 | MIT OR Apache-2.0 | Build-time | [archive](https://static.crates.io/crates/syn/syn-3.0.10.crate) | `4ae9ccbea3a7b0b09443036490c8f34a8b1b760fd345e5c0dae0aac718faea79` | [files](licenses/syn-3.0.10/) |
| `unicode-ident` | 1.0.27 | (MIT OR Apache-2.0) AND Unicode-3.0 | Build-time | [archive](https://static.crates.io/crates/unicode-ident/unicode-ident-1.0.27.crate) | `a2c754d6c33795a1c324727428e5a7dedb5b06195f9890bdbcba760d3e246563` | [files](licenses/unicode-ident-1.0.27/) |
| `windows-sys` | 0.52.0 | MIT OR Apache-2.0 | Active graph | [archive](https://static.crates.io/crates/windows-sys/windows-sys-0.52.0.crate) | `282be5f36a8ce781fad8c8ae18fa3f9beff57ec1b52cb3de0789201425d9a33d` | [files](licenses/windows-sys-0.52.0/) |
| `windows-targets` | 0.52.6 | MIT OR Apache-2.0 | Active graph | [archive](https://static.crates.io/crates/windows-targets/windows-targets-0.52.6.crate) | `9b724f72796e036ab90c1021d4780d4d3d648aca59e491e6b98e725b84e99973` | [files](licenses/windows-targets-0.52.6/) |
| `windows_aarch64_gnullvm` | 0.52.6 | MIT OR Apache-2.0 | Other target (not built) | [archive](https://static.crates.io/crates/windows_aarch64_gnullvm/windows_aarch64_gnullvm-0.52.6.crate) | `32a4622180e7a0ec044bb555404c800bc9fd9ec262ec147edd5989ccd0c02cd3` | [files](licenses/windows_x86_64_msvc-0.52.6/) |
| `windows_aarch64_msvc` | 0.52.6 | MIT OR Apache-2.0 | Other target (not built) | [archive](https://static.crates.io/crates/windows_aarch64_msvc/windows_aarch64_msvc-0.52.6.crate) | `09ec2a7bb152e2252b53fa7803150007879548bc709c039df7627cabbd05d469` | [files](licenses/windows_x86_64_msvc-0.52.6/) |
| `windows_i686_gnu` | 0.52.6 | MIT OR Apache-2.0 | Other target (not built) | [archive](https://static.crates.io/crates/windows_i686_gnu/windows_i686_gnu-0.52.6.crate) | `8e9b5ad5ab802e97eb8e295ac6720e509ee4c243f69d781394014ebfe8bbfa0b` | [files](licenses/windows_x86_64_msvc-0.52.6/) |
| `windows_i686_gnullvm` | 0.52.6 | MIT OR Apache-2.0 | Other target (not built) | [archive](https://static.crates.io/crates/windows_i686_gnullvm/windows_i686_gnullvm-0.52.6.crate) | `0eee52d38c090b3caa76c563b86c3a4bd71ef1a819287c19d586d7334ae8ed66` | [files](licenses/windows_x86_64_msvc-0.52.6/) |
| `windows_i686_msvc` | 0.52.6 | MIT OR Apache-2.0 | Other target (not built) | [archive](https://static.crates.io/crates/windows_i686_msvc/windows_i686_msvc-0.52.6.crate) | `240948bc05c5e7c6dabba28bf89d89ffce3e303022809e73deaefe4f6ec56c66` | [files](licenses/windows_x86_64_msvc-0.52.6/) |
| `windows_x86_64_gnu` | 0.52.6 | MIT OR Apache-2.0 | Other target (not built) | [archive](https://static.crates.io/crates/windows_x86_64_gnu/windows_x86_64_gnu-0.52.6.crate) | `147a5c80aabfbf0c7d901cb5895d1de30ef2907eb21fbbab29ca94c5b08b1a78` | [files](licenses/windows_x86_64_msvc-0.52.6/) |
| `windows_x86_64_gnullvm` | 0.52.6 | MIT OR Apache-2.0 | Other target (not built) | [archive](https://static.crates.io/crates/windows_x86_64_gnullvm/windows_x86_64_gnullvm-0.52.6.crate) | `24d5b23dc417412679681396f2b49f3de8c1473deb516bd34410872eff51ed0d` | [files](licenses/windows_x86_64_msvc-0.52.6/) |
| `windows_x86_64_msvc` | 0.52.6 | MIT OR Apache-2.0 | Active graph | [archive](https://static.crates.io/crates/windows_x86_64_msvc/windows_x86_64_msvc-0.52.6.crate) | `589f6da84c646204747d1270a2a5661ea66ed1cced2631d546fdfb155959f9ec` | [files](licenses/windows_x86_64_msvc-0.52.6/) |
| `zmij` | 1.0.23 | MIT | Active graph | [archive](https://static.crates.io/crates/zmij/zmij-1.0.23.crate) | `29666d0abbfad1e3dc4dcf6144730dd3a3ab225bbbdac83319345b1b44ccfc1b` | [files](licenses/zmij-1.0.23/) |

The 14 active crate archives were checked against their lock-file hashes, and their license files were copied from those exact archives. The seven inactive Windows target packages share byte-identical MIT and Apache-2.0 texts with the active Windows x64 target package, as checked against the exact upstream [windows-rs source revision](https://github.com/microsoft/windows-rs/tree/db06b51c2ebb743efb544d40e3064efa49f28d38); they link to that shared notice directory.

Additional source attributions:
- serde_json includes lexical conversion code credited to Alexander Huszagh; its [original source attribution](licenses/serde_json-1.0.157/ATTRIBUTION-lexical.txt) is preserved.
- zmij is a Rust port of [Victor Zverovich's C++ implementation](https://github.com/vitaut/zmij/tree/b32688a1849d1b8f092c1740c61a6b05ea4679ae); its [original MIT copyright notice](licenses/zmij-1.0.23/UPSTREAM-CPP-MIT.txt) is preserved in addition to the Rust package's own license.

## Rust standard library

The Windows x86-64 release was built using Rust 1.95.0 (commit `59807616e1fa2540724bfbac14d7976d7e4a3860`). Rust's standard library is linked into the application; the compiler itself is not shipped. The full [installed toolchain standard-library copyright report](licenses/rust-std-1.95.0/COPYRIGHT-library.html) and accompanying [license texts](licenses/rust-std-1.95.0/) are preserved as supplied. The report includes cross-platform components and does not imply that each listed component is present in the Windows build.

The exact Rust standard-library source component in the installed toolchain's official distribution manifest is [rust-src-1.95.0.tar.xz](https://static.rust-lang.org/dist/2026-04-16/rust-src-1.95.0.tar.xz), SHA-256 `67b09138c8db96afc4bbfc69ea771ac9a091fd777698acb43f6dfd9fb7dea363`. The [Rust 1.95.0 release announcement](https://blog.rust-lang.org/2026/04/16/Rust-1.95.0/) provides release context.

## External VideoLAN VLC / LibVLC

Prism uses the public LibVLC 3.x API by dynamically loading separately installed 64-bit VLC. VLC, its executable, LibVLC DLLs, plugins, codecs, installer, and source are **not included** in the Prism portable package. VLC and LibVLC remain independently maintained by the VideoLAN project and their respective copyright holders. Prism is not affiliated with VideoLAN.

The LibVLC core is licensed under LGPL-2.1-or-later; individual VLC modules may have different licenses. See the [official core LGPL text](https://github.com/videolan/vlc/blob/3.0.x/COPYING.LIB) and [LibVLC API header](https://github.com/videolan/vlc/blob/3.0.x/include/vlc/libvlc.h). The tested official VLC version was 3.0.24. Its [exact source archive](https://download.videolan.org/pub/videolan/vlc/3.0.24/vlc-3.0.24.tar.xz) is available from VideoLAN; the [official VLC source index](https://download.videolan.org/pub/videolan/vlc/) contains other separately installed versions. Install VLC separately from the [official Windows download page](https://www.videolan.org/vlc/download-windows.html).

## Corresponding source and notice integrity

The matching Prism release source archive must be available alongside the portable binary on the release page, including the exact Cargo.lock, source files, resources and build scripts needed to rebuild it. The exact dependency source archives and Rust source component are identified above. Retain equivalent source access alongside the object code under GPLv3 section 6(d); if an external archive stops being available, provide a mirror of that exact source. See [LICENSE](LICENSE). The notice file hashes are recorded in [licenses/SHA256SUMS.txt](licenses/SHA256SUMS.txt).

