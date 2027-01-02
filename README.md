# Celestia-X1

**English** · [Bahasa Indonesia](README.id.md)

Celestia-X1 is a Windows 11 shell companion written in Rust and Qt Quick/QML. It can run beside the Windows taskbar or replace it with its own configurable shell bar. The Windows installer defaults to `C:\Program Files\Celestia-X1`; user settings and custom widgets stay in the current user's configuration directory.

## Features

- Two shell modes: Safe Companion keeps the Windows taskbar; Soft Replacement hides it and uses a recovery keeper to restore the original state during shutdown or failure.
- A configurable four-edge shell bar, drawers, popouts, desktop widgets, animated surfaces, wallpaper-aware Material palette, opacity, and corner/frame styles.
- Launcher and Launchpad with app search, pinned shortcuts, file search/actions, groups, and keyboard navigation.
- Running-app grouping, window previews and actions, reorderable bar sections, system-tray icons, and virtual-desktop switching and move shortcuts.
- Desktop Clock, System Monitor, and Now Playing widgets with configurable styles, position, scale, clock format, and automatic placement.
- Folder-based custom QML widgets, optional periodic data providers, and a Widgets Manager for enabling, positioning, resizing, and reloading widgets.
- Media controls, seek, artwork, audio visualizer, and synchronized lyrics from supported providers or local files.
- Notification center and popups, Windows notification actions, previews, dismissal, and on-screen status controls.
- Settings for shell behavior, themes and presentation, bar layout, hotkeys, widgets, wallpaper, weather, crypto, disks, audio, network, and accessibility-related UI behavior.
- Weather and configurable crypto market charts, including long-range history; disk and live network traffic views.
- Internet Usage history for downloads/uploads and per-app usage where Windows provides data. App counters and history are local to this user; Windows may delay or omit attribution for some processes.
- A reversible Windows installer with update rollback, configurable installation location, user-data preservation, and Emergency Rescue support.

Some data depends on Windows services, device support, network access, or permissions. The app does not guarantee that Windows can attribute every network byte to a process. ETW app counters are started on demand; Windows may request administrator approval. Weather and market data use external providers.

## Install

Download the Windows x64 installer from [GitHub Releases](https://github.com/FazrilA/Celestia-X1/releases). Run the installer, review the destination and startup options, then choose a shell mode in Settings. Safe Companion leaves the Windows taskbar visible. Soft Replacement hides it and should be tested with the Emergency Rescue option available before relying on it.

Updating the source or uploading a release does not update an already-installed copy. Install the new release separately. Backups and recovery behavior are described in the installer and `docs/agent-context/KNOWN_ISSUES.md`.

## Add a Custom Widget

Custom widgets are QML folders. A normal custom widget does not require changes to Rust, the IPC protocol, or a Celestia-X1 rebuild.

1. Open **Widgets Manager** from the shell bar and choose **Open Widgets Folder**. The default Windows location is `%USERPROFILE%\.config\Celestia-X1\widgets` (the app falls back to `%APPDATA%\Celestia-X1\widgets` if the user profile path is unavailable).
2. Create a folder whose name is a stable ID, for example `my-status`.
3. Add `manifest.toml` and `Widget.qml` to that folder.
4. Reload widgets in Widgets Manager, enable your widget, and unlock widget positions to move or resize it.

The app creates a `hello-custom` starter folder on first startup. It is the best reference for the current QML context and optional provider format. A minimal manifest is:

```toml
name = "My Status"
author = "Your Name"
width = 252
height = 96
default_x = 368
default_y = 48
```

`width` is clamped to 120–720 and `height` to 60–520. Position values are initial coordinates; the user's saved position takes over after moving the widget. The widget scale is bounded from 70% to 175%.

Create `Widget.qml` as a QML `Item`. `Core` exposes live shell data, `Theme` exposes the current palette, and `widgetData` exposes optional provider output:

```qml
import QtQuick
import QtQuick.Layouts
import CelestiaUI

Item {
    anchors.fill: parent

    ColumnLayout {
        anchors.fill: parent
        anchors.margins: 14

        Text {
            text: Core.timeHm
            color: Theme.textPrimary
            font.pixelSize: 20
            font.bold: true
        }

        Text {
            text: widgetData.host ? "Host: " + widgetData.host : "My widget"
            color: Theme.textSecondary
            wrapMode: Text.WordWrap
        }
    }
}
```

To add live data, optionally add these fields to `manifest.toml`:

```toml
command = "@{ host = $env:COMPUTERNAME } | ConvertTo-Json -Compress"
interval_sec = 30
```

The command runs as the current user in a hidden PowerShell process while the widget is enabled. Poll intervals have a 3-second minimum. Standard output is passed to QML as parsed JSON; non-JSON output is exposed as `widgetData.text`. Only use commands you trust. Keep output small and fast because providers are not a general-purpose service host.

If QML fails to load, the widget shows an error card. Fix `Widget.qml` and use **Hot Reload** in Widgets Manager. Reloading rescans widget folders; it is not an automatic filesystem watcher.

## Contribute a Built-in Feature

Use an existing feature with a similar data flow as the template and keep each change in its existing layer:

1. Define persisted settings in `crates/protocol/src/config.rs`; add validated, serializable IPC snapshot or command types in `crates/protocol/src/ipc.rs` only when needed.
2. Implement Windows data collection and actions in `crates/core/src/`. Keep slow or blocking work off the UI thread and bound retries, queues, and persisted history.
3. Route updates and commands through the Core IPC loop in `crates/core/src/lib.rs`. Add protocol/Core tests for defaults, invalid input, serialization, restart, and failure behavior as applicable.
4. Add the corresponding Qt property, signal, and command method in `ui/src/ipc_client.hpp` and `ui/src/ipc_client.cpp`. The UI registers this client as the QML context object `Core` in `ui/src/main.cpp`.
5. Build the view in `ui/qml/components/`, add new QML or shader resources to `ui/CMakeLists.txt`, and mount the view from the relevant module such as `ui/qml/modules/LeftPopoutWindow.qml` or `ui/qml/Main.qml`.
6. Add user controls to the existing Settings/Widgets Manager patterns, including loading, empty, disconnected, error, keyboard-focus, and small-window states.
7. Add a focused regression test in the existing Rust, JavaScript, or Qt test suite. Run the checks below and review `git diff --check` before submitting.

Prefer the existing line-delimited JSON IPC and `Core` properties over a second service or new dependency. Do not run the packaging, installer, or development-run scripts on a machine with an active Celestia-X1 installation without first checking their side effects; some workflows can stop or replace a running shell.

## Build and Test

The project targets Windows x64. A source build needs Rust, CMake, Ninja, Qt 6.9.3 for MinGW, and the matching MinGW 13.1 toolchain. Configure Qt and compiler paths for your machine; the paths below are examples from the maintainer's workstation.

```powershell
cargo fmt --all -- --check
cargo test --workspace --locked -- --test-threads=1
node --test scripts/test-lyrics.cjs scripts/test-drawer-stability.cjs scripts/test-improvements.cjs scripts/test-surface-layout.cjs scripts/test-bar-layout.cjs scripts/test-widget-styles.cjs
cmake --build ui/build --parallel 4
cmake --build ui/tests/build --parallel 3
```

The Rust suite includes tests that start temporary helper processes, but its fixtures use temporary paths. The Qt fixture suite may create test windows. Do not run the project shell or installer against a live user installation just to validate a source change.

## Repository Map

- `crates/protocol/`: shared configuration and IPC message types.
- `crates/core/`: Windows providers, shell state, IPC server, and feature logic.
- `crates/installer/`, `crates/rescue/`, `crates/watchdog/`, `crates/launcher/`: installer/recovery and process entry points.
- `ui/src/`: Qt IPC client, Windows surface integration, and application startup.
- `ui/qml/`: shell windows, Settings, widgets, and visual components.
- `ui/shaders/` and `ui/tests/`: custom rendering and native regression fixtures.
- `scripts/`: source checks, tests, build and packaging workflows.
- `docs/agent-context/`: architecture, component map, build/test commands, and known limits.

## License and Credits

Celestia-X1 is licensed under GPL-3.0-or-later. See `LICENSE`. Third-party components keep their own licenses.

- [Caelestia Shell](https://github.com/caelestia-dots/shell) inspired the dashboard and frame design. [YASB](https://github.com/amnweb/yasb) informed widget behavior and Launchpad metadata import. The crypto module credits a custom YASB widget as its starting point.
- [Qt](https://www.qt.io/licensing/) supplies the UI framework. Segoe Fluent Icons is provided by Windows. This source tree ships neither the Windows font nor Qt binaries.
- Rust dependencies include [windows-rs](https://github.com/microsoft/windows-rs) and [win-nightlight-lib](https://crates.io/crates/win-nightlight-lib). Before distributing binaries, review the exact dependency licenses, include the applicable notices, and provide corresponding source where required.
