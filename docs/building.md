# Build from source

Use [Rustup](https://rustup.rs/) to pick up the compiler and components pinned
in `rust-toolchain.toml`. Cargo commands use the committed `Cargo.lock`.
Run the commands below from the repository root.

## Desktop

- **macOS:** Install Xcode Command Line Tools for the AppKit bridge.
- **Windows:** Use the MSVC Rust toolchain and Visual Studio C++ Build Tools
  with a Windows SDK.
- **Linux:** Install a C/C++ toolchain, pkg-config, and the window-system
  development libraries. On Ubuntu 24.04, CI installs
  `libxkbcommon-dev`, `libwayland-dev`, and `libegl1-mesa-dev`.

```sh
cargo run --locked
cargo run --locked -- /path/to/folder
cargo build --release --locked
```

You can also pass a saved JSON file to the desktop executable. Pass two files
to open both for comparison.

### Desktop packages

Build the release binary first. Packaging requires Python 3 and the platform
tools: `hdiutil` on macOS, `dpkg-deb` on Linux, and the Inno Setup compiler on Windows.
On Windows, run `. ./scripts/setup-inno.ps1` from the same PowerShell session to
prepare the pinned compiler. Then run:

```sh
python3 scripts/package-desktop.py
```

Packages and checksum manifests are written to `dist/`. The script produces a
portable ZIP plus the platform package: DMG, DEB and TAR.GZ, or Setup.exe.
See [package verification](testing.md#package-checks).

## Android

Install JDK 17, Android SDK command-line tools, and set `ANDROID_HOME`.
The Gradle wrapper and Android Gradle Plugin are pinned in the Android project.
Accept the SDK licenses when prompted.

```sh
rustup target add aarch64-linux-android x86_64-linux-android
cargo install cargo-ndk --version 4.1.2 --locked
"$ANDROID_HOME/cmdline-tools/latest/bin/sdkmanager" "platforms;android-36" "build-tools;36.0.0" "ndk;29.0.14206865"
bash scripts/build-android.sh debug
adb install -r dist/spacemosaic-debug.apk
adb shell am start -n dev.spacemosaic/dev.spacemosaic.StorageActivity
```

The debug build uses development signing. Use the
[Android distribution guide](android-distribution.md) to build a signed release APK.

## iOS

Use an Apple Silicon Mac with full Xcode and the iOS SDK. Select that Xcode
installation before building if you have multiple versions.

```sh
rustup target add aarch64-apple-ios-sim aarch64-apple-ios
bash scripts/build-ios.sh simulator
```

With a simulator booted, install and launch:

```sh
xcrun simctl install booted dist/ios-simulator/Build/Products/Release-iphonesimulator/SpaceMosaic.app
xcrun simctl launch booted dev.spacemosaic
```

`bash scripts/build-ios.sh device` builds an unsigned device app. To install on
a physical device, open `mobile/ios/SpaceMosaic.xcodeproj` and configure
a development team, provisioning, and signing in Xcode.
