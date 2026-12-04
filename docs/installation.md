# Installation

Choose a package for your operating system from [GitHub Releases](https://github.com/0then0/spacemosaic/releases).
The release page lists the files and their checksums. See [Build from source](building.md)
if you need a development build.

## macOS

Use the Apple Silicon DMG and drag SpaceMosaic into **Applications**, or extract
the Apple Silicon ZIP and open SpaceMosaic.app. The app uses ad-hoc signing and
ships without Apple notarization. macOS may require approval in **System
Settings → Privacy & Security** after the first launch attempt.

## Windows

Use the x86-64 **Setup.exe** for a per-user installation with a Start menu
shortcut and an uninstaller. For portable use, extract the complete ZIP and run
`spacemosaic.exe`. The current distribution uses unsigned Windows binaries.

## Linux

The x86-64 packages are built on Ubuntu 24.04. Install the DEB with
`sudo apt install ./spacemosaic-linux-x86_64.deb`, or extract a portable archive
and run `spacemosaic`. Portable packages require compatible system libraries.
If a ZIP extractor strips the executable bit, restore it with
`chmod +x spacemosaic`.

## Android

Install the release APK on Android 8.0 or later (arm64-v8a or x86_64).
An in-place update requires the same signing identity and a higher version code.
If you are switching from a published alpha debug APK, export any wanted
results first. Replacing the debug APK requires uninstalling it, which removes
settings and retained folder grants. Select the folders again after installing.
See [Android APK compatibility](android-distribution.md#apk-compatibility).

## iOS

The device ZIP contains an unsigned app for iOS 16 or later. Installation on a
physical device requires provisioning and signing in Xcode. The simulator ZIP
is for an Apple Silicon iOS simulator. See [iOS builds](building.md#ios).

## Verify a download

Download `SHA256SUMS` from the same release. Compare the hash of each downloaded
file with its entry in that manifest. Replace the filename in the example with
the name of your download:

```sh
shasum -a 256 spacemosaic-darwin-arm64.dmg
```

In Windows PowerShell:

```powershell
Get-FileHash -Algorithm SHA256 .\spacemosaic-windows-amd64.zip
```
