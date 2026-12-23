# Celestia-X1 | Arsitektur teknis

Peta dasar audit 13 Desember, diperbarui 23 Desember 2026 untuk DLL loading, IPC dan rendering. Diagram menggambarkan jalur produksi normal dan cabang opsional; angka interval historis di bawah bukan benchmark terbaru. Hasil tes dan batas verifikasi ada di [CURRENT_STATE.md](CURRENT_STATE.md).

## Proses dan lifecycle

```mermaid
flowchart TD
    Start[Celestia-X1.exe] --> C[celestia_core.dll / celestia_run_core]
    C --> S[UiSupervisor]
    S --> U[Celestia-X1.exe --ui]
    U --> Q[celestia_ui.dll / celestia_run_ui]
    C --> G[TaskbarGuard]
    G -->|soft_replacement| W[Celestia-X1.exe --watchdog]
    W --> D[celestia_core.dll / celestia_run_watchdog]
    D -->|ready| G
    G -->|release| D
    C --> H[IpcHub]
    H <-->|NDJSON| I[IpcClient]
    Q --> I
    Q --> N[WinSurfaceHelper]
    Q --> M[CelestiaUI Main]
    M <-->|Core| I
    M -->|WinSurface| N
```

[Launcher Rust](../../crates/launcher/src/main.rs) memakai scoped `LoadLibraryExW` dan `GetProcAddress`. Executable yang sama menjalankan Core secara default, `--ui` memuat export UI, sedangkan `--watchdog` dan `--keyhook` memakai export Core. `--core` tidak diperlukan. ABI `extern "C"` mengembalikan integer. UI menerima `argc, argv`. [Manifest Core](../../crates/core/Cargo.toml) menghasilkan `cdylib`; DLL UI dibangun oleh [CMake](../../ui/CMakeLists.txt). Hanya peran UI yang membutuhkan Qt dalam alur ini. Jumlah proses tidak selalu tiga.

[Loop Core](../../crates/core/src/lib.rs) mengelola mutex instance `Local\CelestiaX1SingleInstance`, config, provider, event shutdown `Local\CelestiaX1Shutdown`, mode taskbar, hotkey, IPC dan UI. [UiSupervisor](../../crates/core/src/supervisor.rs) memakai Job Object dengan `KILL_ON_JOB_CLOSE`. `--no-ui` melewati peluncuran UI tetapi tetap dapat menerapkan mode tersimpan. `--ui-path` memilih executable UI. Tidak ada opsi isolasi profil yang terkonfirmasi pada jalur ini.

Dalam `soft_replacement`, [TaskbarGuard](../../crates/core/src/taskbar.rs) mencari tray milik Explorer, menulis [RuntimeLease](../../crates/protocol/src/lease.rs) berisi PID dan keadaan awal taskbar, membuat event ready/release berbasis PID dan menunggu watchdog siap hingga 4 detik sebelum menyembunyikan taskbar. [Watchdog](../../crates/core/src/watchdog_mode.rs) menunggu handle proses induk atau event release lewat `WaitForMultipleObjects`. Kematian induk memicu pemulihan. Release normal menyerahkan pemulihan ke Core. [Program standalone](../../crates/watchdog/src/main.rs) masih ada sebagai jalur alternatif.

Saat `QuitShell` atau shutdown normal, Core mematikan visualizer, menyiarkan `Shutdown`, memberi jeda 120 ms, memanggil `terminate_ui()` dan `disable_soft_replacement()`, lalu melepas event dan guard instance. [Host Qt](../../ui/src/main.cpp) menghubungkan `shutdownRequested` dan `aboutToQuit` ke pelepasan AppBar serta penghentian IPC. `RestartShell` menjalankan executable lagi dengan argumen yang diteruskan setelah pelepasan guard. [Rescue](../../crates/rescue/src/main.rs) merupakan jalur pemulihan darurat terpisah.

## Aliran data dan thread

[CoreState](../../crates/core/src/state.rs) berada di balik `Arc<Mutex<CoreState>>`. Loop utama menggabungkan perintah, hasil provider dan tick ke state. `snapshot()` membentuk `ShellStateSnapshot` termasuk versi Cargo, PID, status watchdog, konfigurasi, palette dan daftar fitur. `time_sec` sengaja kosong. Jam detik ditangani timer lokal `IpcClient`.

- [IpcHub](../../crates/core/src/ipc_server.rs) membuka pipe lokal `\\.\pipe\CelestiaX1Core` dengan duplex, byte mode, overlapped I/O dan `PIPE_REJECT_REMOTE_CLIENTS`. Thread accept memasukkan `RequestSnapshot` saat koneksi diterima. Thread pembaca per koneksi mengumpulkan byte sampai newline, mendeserialisasi `UiToCore` dan meneruskan ke kanal `cmd_tx`.
- [IpcClient](../../ui/src/ipc_client.cpp) menjalankan pipe I/O pada worker Qt, mengirim `hello` berisi `ui_pid`, memecah baris JSON dan menjadwalkan perubahan objek Qt melalui `Qt::QueuedConnection`. `sendJsonLine` memasukkan command ke antrean bounded, bukan menunggu write di GUI. Core menyalin daftar klien sebelum broadcast dan membatasi write per klien lambat ke 250 ms. Fan-out masih berurutan; lihat [batas backpressure](KNOWN_ISSUES.md).
- [Definisi pesan](../../crates/protocol/src/ipc.rs) memakai tag `type` dan nama `snake_case`. Satu objek JSON UTF-8 per baris. `request_snapshot` memaksa pengiriman snapshot. Core membandingkan JSON snapshot dengan kiriman sebelumnya saat state ditandai berubah. Broadcast dapat diterima beberapa klien. Jangan memasangkan respons dengan permintaan semata-mata berdasarkan urutan baca.
- [HotkeyGuard](../../crates/core/src/hotkey.rs) menangani `RegisterHotKey` dan opsi hook keyboard di mode replacement. Loop Core memetakan event hotkey ke pesan UI. [Main.qml](../../ui/qml/Main.qml) merutekan `shortcutTriggered(action)` ke window terkait. `PinShellWindows` memakai [virtual desktop](../../crates/core/src/virtual_desktop.rs) untuk pinning HWND. Logika click-away berada pada window QML.
- Cache provider asinkron dibaca ulang saat `async_dirty_rx` memberi sinyal. [MediaController](../../crates/core/src/media.rs) menjadwalkan pemanggilan GSMTC di worker COM MTA dan mengambil hasil cache. [LyricsManager](../../crates/core/src/lyrics.rs) menerbitkan sumber manual dan hasil provider secara bertahap dengan pemeriksaan generasi agar hasil lagu lama tidak menggantikan lagu baru.

### Frekuensi kerja

Angka dari loop [lib.rs](../../crates/core/src/lib.rs) sekitar baris 1770-2004 adalah interval pemeriksaan dalam milidetik. Latensi akhir juga dipengaruhi kerja provider, sleep dan antrean.

| Aktivitas | Normal | Gaming aktif |
| --- | ---: | ---: |
| Poll fullscreen di samping event | 250 | 140 |
| Media dan progres lirik | 100 | 180 |
| Fast tick | 500 | 1500 |
| Jeda minimum event window | 150 | 1500 |
| Sinkronisasi window cadangan | 5000 | 10000 |
| Perf bila diperlukan | 1500 | dijeda |
| Slow tick termasuk disk dan auto-rotate | 3000 | dijeda |
| Sleep loop | 30 | 60 |

`gaming_low_usage`, status fullscreen dan apakah dashboard/popout terbuka ikut menentukan pekerjaan aktif. Worker mandiri memiliki jadwal sendiri. [Running apps](../../crates/core/src/running_apps.rs) memakai WinEvent dan enumerasi cadangan. [System providers](../../crates/core/src/system_providers.rs) memasok status foreground, fullscreen, audio, jaringan dan baterai.

## Kontrak frontend dan backend

| Pesan Core ke UI | Penerima dan efek |
| --- | --- |
| `state_snapshot` | `applySnapshot` memperbarui [properti IpcClient](../../ui/src/ipc_client.hpp), memancarkan `stateChanged` dan sinyal khusus seperti `layoutConfigChanged`, `desktopWidgetsChanged`, `widgetDataMapChanged` sesuai perubahan. |
| `media_lyrics_update` | Membawa `MediaInfo` dan `LyricsProgress`. `mediaChanged` dan `lyricsProgressChanged` terpisah dari `lyricsContentChanged` untuk isi daftar dari snapshot. |
| `perf_update`, `audio_spectrum` | Metrik dan traffic memakai `perfChanged`. Bar audio memakai `spectrumChanged`. |
| `launcher_results`, `toggle_launcher`, `trigger_shortcut` | Hasil pencarian berisi query dan item. Toggle dan shortcut memicu interaksi QML. |
| `show_osd`, `toast`, `shutdown` | Indikator sistem, sinyal `toastReceived` dan permintaan keluar. Daftar notifikasi Windows berasal dari field `notifications` di snapshot. |

Contoh alur setting dari [PresentationSettingsView](../../ui/qml/components/PresentationSettingsView.qml) melalui [bridge](../../ui/src/ipc_client.cpp) sampai [handler Rust](../../crates/core/src/lib.rs) baris 550-575.

```mermaid
sequenceDiagram
    participant V as PresentationSettingsView
    participant I as IpcClient
    participant H as IpcHub
    participant C as Core loop
    participant F as ShellConfig
    V->>I: updatePresentationConfig(patch)
    I->>H: update_presentation_config
    H->>C: UiToCore via channel
    C->>C: Merge known keys and deserialize
    alt Valid patch
        C->>F: normalize presentation and save_atomic
        C->>H: Broadcast changed state_snapshot
        H->>I: NDJSON
        I->>V: Property notifications on Qt thread
    else Invalid field type
        C->>C: Log warning
    end
```

Contoh payload satu baris yang juga diuji di [protocol](../../crates/protocol/src/lib.rs).

```json
{"type":"update_presentation_config","patch":{"notification_position":"bottom_center"}}
```

Field asing dilewati. Jika penulisan gagal, nilai valid sudah masuk memori dan Core menulis warning. Snapshot yang berubah belum membuktikan persistence. `SetDashboardOpen`, `SetDashboardTab` dan `SetPopoutState` melaporkan keadaan UI untuk mengatur kerja provider. Untuk preview, `IpcClient::testNotification()` hanya memancarkan `testNotificationRequested()` ke [popup](../../ui/qml/modules/TopRightNotifWindow.qml).

## Konfigurasi dan data

[config_dir()](../../crates/protocol/src/lib.rs) memilih `%USERPROFILE%\.config\Celestia-X1`, lalu `%APPDATA%\Celestia-X1`, lalu `.celestia-config` relatif. Migrasi Roaming menyalin berkas yang belum ada bila config tujuan belum tersedia. `state_dir()` memilih `%LOCALAPPDATA%\Celestia-X1` atau `.celestia-state`. Lease sementara dan manifest installer memiliki lifecycle berbeda.

[ShellConfig::load_or_create](../../crates/protocol/src/config.rs) menulis default pada pemakaian pertama. Kesalahan parsing TOML menghasilkan default aman dan `config_warning` tanpa mengganti file rusak pada langkah tersebut. Error I/O tetap dapat diteruskan. `save_atomic` menulis file sementara lalu rename. [Watcher](../../crates/core/src/config_watch.rs) dan perintah `ReloadConfig` memiliki cakupan penerapan berbeda. Cek juga handler setting spesifik sebelum mengandalkan reload.

| Bagian TOML | Kontrak utama |
| --- | --- |
| Root | `mode`, `gaming_low_usage=true`, `low_memory_render_loop=false`. Saat aktif Core memasang `QSG_RENDER_LOOP=basic` sebelum proses UI baru dimulai. |
| `bar`, `border`, `drawers` | Posisi, ketebalan bar, AppBar, edge dashboard, gaya frame, hover, `media_style` dan `visualizer_whitelist`. |
| `widgets` | `normalize_bar_layout()` menyaring ID asing dan duplikat, memperbaiki section, melengkapi 15 slot dan mengambil visibilitas dari `widgets.visibility`. `show_lyrics` terpisah dari slot. `widgets.items` memuat id, enabled, x, y dan scale. `widgets.lyrics` memuat bahasa, font, layer dan timing. |
| `theme`, `presentation` | Palette dan opacity, posisi, animasi serta bentuk bar. `PresentationConfig::normalize()` membatasi pilihan dan rentang. |
| `hotkeys`, `visualizer`, `wallpaper` | Binding keyboard dan takeover, parameter Canvas, folder dan rotasi wallpaper. Autostart dibaca dari Windows lewat [autostart.rs](../../crates/core/src/autostart.rs). |

## Rendering dan Windows

[main.cpp](../../ui/src/main.cpp) meminta Per-Monitor DPI v2, PassThrough dan Direct3D 11 sebelum membuat `QGuiApplication`. `QQmlApplicationEngine` menyediakan `Core`, `WinSurface` dan [image provider appicon](../../ui/src/app_icon_provider.cpp), memulai IPC lalu memuat `CelestiaUI/Main`. Menutup jendela terakhir tidak otomatis menghentikan shell.

[WinSurfaceHelper](../../ui/src/win_surface.cpp) mengatur style HWND, aktivasi, AppBar, thumbnail DWM dan urutan layer. `monitorMetrics` menyuplai batas monitor dan area kerja. `placeFlushOnScreen` memosisikan window tanpa menyusun ulang z-order. `enforceZOrder` mengelompokkan perubahan lewat keluarga `DeferWindowPos`. Widget desktop mendapat perlakuan khusus melalui `nativeEventFilter`.

Qt mengompilasi enam fragment shader lewat `qt_add_shaders`. Enam host panel memakai body fill lokal [RoundedSurface](../../ui/qml/components/RoundedSurface.qml) melalui `surface_fill.frag`, terpisah dari fade konten dan dikompensasi menurut occluder/native layer. [Frame](../../ui/qml/modules/ScreenFrameWindow.qml) menerima rect/radii aktual dari `Main` untuk bar dan residual liquid connection, bukan body kedua. Fill, frame dan mask berbagi rumus jarak/sudut; fill/rim memperhitungkan premultiplied color uniform Qt. WinEvent reorder hook lintas proses menjadwalkan coalesced native layer repair. [Pedoman desain](DESIGN_GUIDELINES.md) menjelaskan kontrak koordinat/opacity, dan [peta UI](UI_COMPONENT_MAP.md) menghubungkan fitur dengan provider serta pemilik window.
