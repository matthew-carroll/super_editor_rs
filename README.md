# super_editor_rs

An incremental, native-first realization of the Super Editor vision in Rust—designed to power rich document editing across macOS, iOS, visionOS, Android, Windows, and Linux.

## Repository Layout

```text
super_editor_rs/
├── Cargo.toml                  # Rust workspace root + workspace-wide lint policy
├── clippy.toml                 # Clippy test-relaxation config
├── rust-toolchain.toml         # Pinned stable Rust toolchain (rustfmt + clippy)
├── rustfmt.toml                # Formatting configuration
├── .editorconfig               # Cross-IDE whitespace & line-ending rules
├── LICENSE                     # MIT License
├── crates/
│   └── attributed_text/        # Pure-Rust rendering-agnostic attributed text
├── scripts/                    # Local build & launch scripts for example apps
└── apps/
    ├── macos/                  # Native AppKit example app (Xcode / Swift)
    ├── ios/                    # Native UIKit example app (Xcode / Swift)
    ├── visionos/               # Native SwiftUI/UIKit example app (Xcode / Swift)
    ├── android/                # Native Android example app (Gradle / Kotlin)
    ├── windows/                # Native Win32 example app (CMake / C++)
    └── linux/                  # Native GTK4 example app (CMake / C)
```

## Rust Workspace

Install Rust via [rustup](https://rustup.rs/), then run:

```sh
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps
```

To check API compatibility locally against a previous release tag (also run automatically on `<crate>-v*` release tags via `.github/workflows/release-check.yml`):

```sh
cargo install cargo-semver-checks --locked
cargo semver-checks --package attributed_text --baseline-rev attributed_text-v0.1.0
```

### Cross-Compilation Targets (for later FFI/native linking)

```sh
# macOS & iOS
rustup target add aarch64-apple-darwin x86_64-apple-darwin
rustup target add aarch64-apple-ios aarch64-apple-ios-sim

# Android
rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android

# Windows & Linux
rustup target add x86_64-pc-windows-msvc aarch64-pc-windows-msvc
rustup target add x86_64-unknown-linux-gnu aarch64-unknown-linux-gnu
```

*(visionOS targets such as `aarch64-apple-visionos` are Tier 3 in Rust and require nightly with `-Z build-std`.)*

## Platform Example Apps

| Platform | Path | Native Framework | Build / Open |
| --- | --- | --- | --- |
| macOS | `apps/macos/` | AppKit (`NSView` / `NSTextInputClient`) | RustRover **macOS Example** or `./scripts/run-macos.sh` |
| iOS | `apps/ios/` | UIKit (`UIView` / `UITextInput`) | RustRover **iOS Example (Simulator)** or `./scripts/run-ios.sh` |
| visionOS | `apps/visionos/` | SwiftUI + UIKit (`UITextInput`) | Open `SuperEditorVisionOSExample.xcodeproj` in Xcode |
| Android | `apps/android/` | Android SDK (`View` / `InputConnection`) | RustRover **Android Example (Emulator)** or `./scripts/run-android.sh` |
| Windows | `apps/windows/` | Win32 (`HWND` / TSF `ITextStoreACP`) | `cmake -S apps/windows -B apps/windows/build && cmake --build apps/windows/build` |
| Linux | `apps/linux/` | GTK4 (`GtkIMContext`) | `cmake -S apps/linux -B apps/linux/build && cmake --build apps/linux/build` |

### RustRover Run Configurations

Shared run configurations are checked into `.run/` (`*.run.xml`) and appear automatically in RustRover's Run toolbar:

* **macOS Example** (`scripts/run-macos.sh`) — Builds and runs the native AppKit app directly on macOS.
* **iOS Example (Simulator)** (`scripts/run-ios.sh`) — Boots an available iOS Simulator (or reuses an already-booted one; override via `IOS_SIMULATOR_UDID`), builds, installs, and launches the UIKit app.
* **Android Example (Emulator)** (`scripts/run-android.sh`) — Builds the debug APK via Gradle, boots an available AVD if no device/emulator is connected (override via `ANDROID_AVD` or `ANDROID_SERIAL`), installs, and launches `MainActivity`.

## License

MIT — see [LICENSE](./LICENSE).
