<p align="center"><img src="https://raw.githubusercontent.com/0then0/spacemosaic/main/assets/icon.svg" width="96" height="96" alt="SpaceMosaic"></p>

# SpaceMosaic

[![CI](https://img.shields.io/github/actions/workflow/status/0then0/spacemosaic/ci.yml?label=CI)](https://github.com/0then0/spacemosaic/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/0then0/spacemosaic)](https://github.com/0then0/spacemosaic/releases)
[![License](https://img.shields.io/badge/license-Apache--2.0-blue)](LICENSE)

SpaceMosaic is a read-only storage explorer. Open a folder to see which files
take up space, inspect them in a tree or an interactive map, and compare saved
scans to see what changed.

- Browse the directory tree, search by name, and find large files or file types.
- Save a scan as JSON, then reopen it or compare it with another scan.
- Export file-type summaries and desktop comparisons as CSV.

## Get started

Download a build from [GitHub Releases](https://github.com/0then0/spacemosaic/releases).
Packages are available for macOS (Apple Silicon), Windows (x86-64),
Linux (x86-64, built on Ubuntu 24.04), Android (8.0+), and iOS (16+).
The iOS download for physical devices requires signing.
See the [installation guide](https://github.com/0then0/spacemosaic/blob/main/docs/installation.md)
for package, signing and checksum details.

1. Open SpaceMosaic and choose a folder. On desktop, you can also drop a folder onto the window.
2. Select a file or folder to see its sizes. Use **Largest files** or the map to find large items.
3. Export JSON to keep a snapshot. To compare two snapshots later, open both and choose which is **Before** and which is **After**.

Scanning uses file metadata and leaves source files intact. Exports can contain
private file names and paths. See the
[user guide](https://github.com/0then0/spacemosaic/blob/main/docs/user-guide.md)
for size metrics, partial scans, folder exclusions and privacy.

## Build and contribute

From a checkout with [Rustup](https://rustup.rs/) and the platform build
prerequisites installed, run the desktop app with the pinned toolchain:

```sh
cargo run --locked
```

- [Build from source](https://github.com/0then0/spacemosaic/blob/main/docs/building.md) for desktop and mobile prerequisites.
- [Contribute](https://github.com/0then0/spacemosaic/blob/main/CONTRIBUTING.md) for development checks and review guidelines.
- [Documentation](https://github.com/0then0/spacemosaic/tree/main/docs) for user guides and technical references.
- [Changelog](https://github.com/0then0/spacemosaic/blob/main/CHANGELOG.md),
  [security policy](https://github.com/0then0/spacemosaic/blob/main/SECURITY.md), and
  [code of conduct](https://github.com/0then0/spacemosaic/blob/main/CODE_OF_CONDUCT.md).

SpaceMosaic is licensed under [Apache 2.0](LICENSE).
See [third-party notices](THIRD_PARTY_NOTICES.txt) for bundled components.
