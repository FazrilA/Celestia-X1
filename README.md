# Celestia-X1

Celestia-X1 is a desktop shell for Windows 11 x64. It brings running apps, a launcher, Quick Settings, notifications, media controls and desktop widgets together in a configurable bar and dashboard.

`Celestia-X1.exe` launches the Rust core, watchdog and Qt Quick UI in separate processes. The core uses Windows APIs, named pipes and Job Objects. The C++20 and QML interface uses Direct3D 11 and supports per-monitor DPI scaling.

## Build from source

Use Windows PowerShell from the repository root. Install Rust stable with the `x86_64-pc-windows-gnu` toolchain, CMake 3.21 or newer, Ninja and Qt 6.8 or newer. The tested Qt kit is 6.9.3 MinGW x64 with MinGW 13.1. Include Qt Quick, QML, Quick Controls 2, Concurrent, Shader Tools and `windeployqt`. Cargo resolves the Rust dependencies from [Cargo.lock](Cargo.lock).

Adjust the two Qt paths for your installation. These commands compile the workspace and UI without launching the shell.

```powershell
$QtRoot = 'C:\Qt\6.9.3\mingw_64'
$MingwBin = 'C:\Qt\Tools\mingw1310_64\bin'
$env:PATH = "$MingwBin;$QtRoot\bin;$env:PATH"
cargo build --workspace --locked --release
cmake -S ui -B ui/build -G Ninja "-DCMAKE_PREFIX_PATH=$QtRoot" -DCMAKE_BUILD_TYPE=Release
cmake --build ui/build --parallel 3
```

## Run locally

**Exit any running Celestia instance first.** The build script force-stops matching processes by name and replaces files in `dist/`. In the same PowerShell session, stage the executable, DLLs and Qt runtime, then launch the shell.

```powershell
.\scripts\build.ps1 -Release -QtRoot $QtRoot -MingwBin $MingwBin
.\scripts\run-dev.ps1
```

New profiles default to Safe Companion mode. Existing profiles keep their settings, which may hide the Windows taskbar. The shell watches `%USERPROFILE%\.config\Celestia-X1\config.toml` for changes. The watchdog uses `%LOCALAPPDATA%\Celestia-X1\runtime-lease.json`.

Weather can use IP-based geolocation. Lyrics and market data lookups can send track information and asset queries to external services. Keep local configuration, shortcuts, media and logs out of commits.

## Emergency recovery

If the desktop becomes inaccessible, run the recovery utility from the staged distribution. It can stop shell processes and restore Explorer as the current user's shell. Review [known issues](docs/agent-context/KNOWN_ISSUES.md) before using it with a custom Windows shell.

```powershell
.\dist\celestia-rescue.exe
```

## Tests and documentation

Run Rust tests on Windows and layout tests with Node.js 20 or newer. Native tests may create temporary windows.

```powershell
cargo test --workspace --locked -- --test-threads=1
node --test scripts/test-bar-layout.cjs scripts/test-surface-layout.cjs scripts/test-widget-styles.cjs
```

The [architecture](docs/agent-context/ARCHITECTURE.md), [UI component map](docs/agent-context/UI_COMPONENT_MAP.md) and [design guidelines](docs/agent-context/DESIGN_GUIDELINES.md) are historical technical notes in Indonesian.

## License and credits

The Cargo workspace declares [GNU GPL version 3 or later](LICENSE). Third-party components retain their own licenses.

- [Caelestia Shell](https://github.com/caelestia-dots/shell) inspired the dashboard and frame design. [YASB](https://github.com/amnweb/yasb) informed widget behavior and Launchpad metadata import. The crypto module credits a custom YASB widget as its starting point.
- [Qt](https://www.qt.io/licensing/) supplies the UI framework. Segoe Fluent Icons is provided by Windows. This source tree does not include the Windows font or Qt binaries.
- Rust dependencies include [windows-rs](https://github.com/microsoft/windows-rs) and [win-nightlight-lib](https://crates.io/crates/win-nightlight-lib). Before distributing binaries, review the exact dependency licenses, include applicable notices and provide corresponding source as required.
