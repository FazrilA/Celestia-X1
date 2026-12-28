# Celestia-X1 | Panduan awal untuk agent

Diperbarui 27 Desember 2026. Dokumen ini adalah titik masuk sesi baru, bukan perintah untuk melanjutkan pekerjaan lama tanpa permintaan pengguna. Tautan relatif berangkat dari `docs/agent-context/`; command dijalankan dari root proyek.

## Baca pertama

1. Baca [AGENTS.md](../../AGENTS.md), dokumen ini, lalu bagian terbaru [CURRENT_STATE.md](CURRENT_STATE.md).
2. Gunakan [BUILD_AND_TEST.md](BUILD_AND_TEST.md) untuk command aman yang sudah dipakai. Bagian historisnya bukan izin deployment.
3. Baca [ARCHITECTURE.md](ARCHITECTURE.md), [UI_COMPONENT_MAP.md](UI_COMPONENT_MAP.md), [DESIGN_GUIDELINES.md](DESIGN_GUIDELINES.md) dan [KNOWN_ISSUES.md](KNOWN_ISSUES.md) sesuai task. Keempatnya sudah diselaraskan untuk patch 23 Desember; bagian historis tetap bukan audit ulang seluruh implementasi.
4. Periksa `git status --short`, diff terkait dan source aktual sebelum mengedit. Angka tes dan path di dokumen adalah snapshot, bukan kondisi yang dijamin untuk sesi mendatang.

## Lokasi dan batas operasional

| Lokasi | Perlakuan |
| --- | --- |
| `E:\Project\Windows 11 themes shell` | Checkout kerja ini. Ada `.git`, branch lokal `Perf-test` pada commit `a4ffc4b`, object format lokal `sha1` saat dicek 25 Desember. Workspace editor `E:\` bukan root proyek. |
| `E:\Apps\Celestia-X1` | Instalasi pengguna. Jangan timpa DLL, restart, stop proses atau deploy tanpa instruksi eksplisit baru. |
| `E:\Project\Celestia-X1` | Checkout lain; jangan dipakai sebagai pengganti atau diubah diam-diam. |
| `C:\Users\Fazril\.config\Celestia-X1\config.toml` | Konfigurasi pengguna; jangan ubah untuk membuat tes lulus atau salin isinya ke laporan/commit. |
| `C:\Users\Fazril\AppData\Local\Temp\kilo` | Laporan tes dan scratch lokal. Bukan bagian distribusi; isinya dapat hilang. |
| `ui/build/`, `ui/tests/build/`, `target/`, `release/` | Artefak generated. Jangan edit generated QML/C++ atau menghapus build/release hanya untuk cleanup. |

- Jangan menjalankan `scripts/build.ps1` atau `scripts/package-release.ps1` dalam alur perbaikan biasa: keduanya dapat masuk ke staging/build yang menghentikan proses pengguna. Gunakan command build langsung di panduan build.
- Jangan menjalankan `run-dev.ps1`, installer, uninstall, Rescue, `quit_shell`, atau manipulasi taskbar/registry sebagai smoke test rutin. Build berhasil bukan izin untuk launch atau install.
- Worktree yang harus dipertahankan: `.kilo\worktrees\puddle-chrysanthemum` dan `C:\Users\Fazril\.gemini\antigravity\worktrees\Windows 11 themes shell\Windows-11-themes-shell-fork-20261217-2130-bd88eeea`.
- Periksa status Git aktual untuk perubahan yang belum commit. Jangan revert, stash, reset, checkout file, atau membersihkan perubahan yang bukan milik task baru. Commit/push/package hanya bila diminta.
- Jawab dalam bahasa Indonesia, langsung dan teknis. Ikuti prinsip ponytail: perubahan terkecil yang lengkap, reuse komponen, tanpa dependency/polling/abstraksi baru yang tidak diperlukan. Akhiri laporan dengan batas verifikasi/risiko.

## Produk dan batasnya

Celestia-X1 adalah shell desktop Windows 11 yang terinspirasi Caelestia Shell. Pengguna mengakses aplikasi, virtual desktop, tray, media, lirik, notifikasi, pengaturan sistem dan widget lewat bar di salah satu dari empat sisi layar, drawer dan jendela transparan. Explorer tetap berjalan. [ShellMode](../../crates/protocol/src/config.rs) menentukan perlakuan terhadap taskbar Windows.

- `safe_companion` adalah default instalasi baru. Taskbar asli tetap tersedia. Bar Celestia dapat memesan area kerja lewat AppBar.
- `soft_replacement` menyembunyikan taskbar dengan lease dan proses watchdog. Konfigurasi tersimpan berlaku saat startup; mode pengguna saat ini tidak diperiksa ulang saat handoff. Jangan menganggap menjalankan salinan dev selalu aman.

## Status yang perlu diketahui

Versi workspace `0.1.0` tidak mengidentifikasi revisi DLL secara unik. Gunakan source, diff, identitas artefak dan laporan tes; jangan memakai nomor fase atau bagian awal [PROGRESS_SUMMARY.md](../../PROGRESS_SUMMARY.md) sebagai status terbaru.

- Lyrics tetap terlihat dengan teks kosong pada jeda bertimestamp; panel panjang mengikuti baris kosong, termasuk backward seek. Parser hanya menambahkan jeda dari akhir baris nyata, bukan durasi perkiraan.
- Dashboard, shared popout widget, Search, Launchpad mode drawer, OSD dan notifikasi memiliki fill lokal di window kontennya. Frame memasok liquid shoulders; overlap alpha dikompensasi berdasarkan urutan native layer.
- Perbaikan terakhir menyamakan fill notifikasi dengan drawer dan mengoreksi RGB premultiplied Qt yang sebelumnya terkena alpha dua kali saat opacity diturunkan. Jangan kembalikan pola `fillColor.rgb * alpha` tanpa memperhitungkan premultiplication.
- Patch terbaru khusus performa Soft Replacement tercatat di [CURRENT_STATE.md](CURRENT_STATE.md), termasuk tes WinEvent, konfirmasi Mode 2 dari pengguna, build uji dan paket v0.5.0. Detail tanggal itu adalah bukti historis, periksa ulang artefak sebelum menyatakan isinya berlaku untuk build baru.
- Catatan implementasi 27 Desember mencakup detail file Launcher, pemindahan app antar desktop, editor shortcut Settings, dan Cheat sheet. Default pemindahan window sekarang `Win+Ctrl+1–9`, draft editor tidak lagi mengikuti snapshot saat mengetik, dan Core tetap memakai hook lokal sampai helper elevated mengirim konfirmasi bahwa konfigurasi hotkey pertamanya sudah diterapkan. Cheat sheet membedakan `Win+Ctrl+D` untuk membuat desktop dari `Win+D` untuk menampilkan desktop. Pengguna telah mengonfirmasi shortcut pindah aplikasi bekerja pada desktopnya. Verifikasi dan batas lengkap tercatat di [CURRENT_STATE.md](CURRENT_STATE.md).
- Widget Crypto mendukung rentang chart `1D`, `7D`, `30D`, dan `1Y` (`365` hari). Sumbu 1Y menyertakan tahun pada label tanggal.
- Perubahan visual dan timing lyrics terdahulu berada pada leluhur commit `a4ffc4b`. Jangan anggap salinan DLL di `ui/build`, `target/release` atau instalasi pengguna otomatis cocok dengan source saat ini. Hak baca DLL instalasi ditolak pada pengecekan 25 Desember.
- Snapshot suite penuh 23 Desember: surface D3D11/threaded 39 lulus, target OpenGL/basic 7 lulus, enam suite JS 70 lulus. Verifikasi patch terbaru 27 Desember hanya mencakup 76 tes JS, tes Rust terarah dan 2 tes Settings Qt. Jangan menganggap suite penuh telah dijalankan ulang; detail ada di [CURRENT_STATE.md](CURRENT_STATE.md).

## Peta proyek

| Jalur | Tanggung jawab |
| --- | --- |
| [Cargo.toml](../../Cargo.toml), [Cargo.lock](../../Cargo.lock) | Workspace enam crate, Rust 2021, GPL-3.0-or-later. `windows` 0.58 untuk Win32/COM/WinRT, serde, JSON, TOML, notify, chrono, image dan tracing. |
| [launcher](../../crates/launcher/src/main.rs) | `Celestia-X1.exe` memuat DLL dari direktori executable. Tanpa argumen menjalankan Core, `--ui` menjalankan Qt, `--watchdog` dan `--keyhook` memakai export DLL Core. Image executable sama dipakai beberapa proses; jangan mengasumsikan jumlah proses selalu tiga. |
| [core](../../crates/core/src/lib.rs), [state](../../crates/core/src/state.rs) | `celestia_core.dll` mengatur lifecycle, provider, hotkey, config dan state. Bedakan crate launcher dari [pencarian aplikasi](../../crates/core/src/launcher.rs) dan [koleksi shortcut](../../crates/core/src/launchpad.rs). |
| [protocol](../../crates/protocol/src/lib.rs) | Nama pipe, lokasi data, [schema pesan](../../crates/protocol/src/ipc.rs), [default TOML](../../crates/protocol/src/config.rs) dan [lease](../../crates/protocol/src/lease.rs). |
| [watchdog](../../crates/watchdog/src/main.rs), [rescue](../../crates/rescue/src/main.rs), [installer](../../crates/installer/src/main.rs) | Watchdog standalone masih punya source. Bundle memakai [watchdog terpadu](../../crates/core/src/watchdog_mode.rs). Rescue dan Setup adalah program terpisah dengan efek pada Windows. |
| [ui/CMakeLists.txt](../../ui/CMakeLists.txt), [ui/src](../../ui/src/) | C++20 dan Qt Quick 6 membangun `celestia_ui.dll`. Modul `CelestiaUI` menyertakan QML, JavaScript dan shader QSB. |
| [Main.qml](../../ui/qml/Main.qml), [modules](../../ui/qml/modules/), [components](../../ui/qml/components/), [theme](../../ui/qml/theme/), [shaders](../../ui/shaders/) | Koordinator jendela, tampilan fitur, komponen reusable, token dan rendering Direct3D 11. Nama `Left` atau `Top` sering bersifat historis. |
| [assets](../../assets/), [scripts](../../scripts/) | Ikon dan resource Windows, build, staging, packaging, setup serta tes JS. `dist/` adalah staging bila dibuat; tidak selalu ada. |
| [ui/tests/CMakeLists.txt](../../ui/tests/CMakeLists.txt), [surface_test.cpp](../../ui/tests/surface_test.cpp) | Proyek CMake tes terpisah; memuat tipe QML dari DLL UI dengan fixture Core disconnected. Ada juga IPC dan Settings activation tests. |

Alur utama: QML mengakses context `Core` (`IpcClient`) -> antrean command bounded pada worker pipe -> JSON newline di `\\.\pipe\CelestiaX1Core` -> handler Rust -> `CoreState` -> snapshot/update khusus -> properti Qt di GUI thread. `WinSurface` juga memanggil Win32 langsung untuk HWND/fokus/mask; tidak semua tindakan melalui IPC.

`Main.qml` saat ini menargetkan `Qt.application.screens[0]`, bukan membuat set window per monitor. `UiSupervisor` mengelola lifetime proses, bukan respawn otomatis. Watchdog memantau kematian parent/release event, bukan heartbeat atau UI hang. `--no-ui` tetap menjalankan Core dengan profil pengguna; bukan mode pengujian yang aman secara otomatis.

`ARCHITECTURE.md` sudah dikoreksi untuk `LoadLibraryExW`, antrean command IPC bounded dan enam fragment shader. Detail interval/provider yang diwarisi audit lama tetap perlu diverifikasi pada source sebelum dijadikan klaim runtime terbaru.

## Peta perubahan terbaru

| Area | Source utama dan hal yang harus dipertahankan |
| --- | --- |
| Timing lyrics | `crates/core/src/lyrics.rs`: `parse_lrc()`, resolver, `end_ms`, blank rows, seek/offset. `crates/protocol/src/ipc.rs` membawa timing ke UI. |
| Lyrics UI | `ui/qml/modules/TopLyricsWindow.qml`: visibility tidak mensyaratkan teks, status note hanya saat tanpa lyrics, ListView memilih blank row, backing/mask tidak mengecil setiap frame. |
| Koordinasi geometry | `ui/qml/Main.qml`, `components/SurfaceLayout.js`: rect monitor-local, avoidance tanpa feedback loop, radii/contact dan daftar background occluder. |
| Native window | `ui/src/win_surface.cpp/.hpp`: layer band, cross-process reorder hook, HWND recreation, fokus, click-through dan mask. Jangan hapus layer repair karena fill sudah lokal. |
| Background | `modules/ScreenFrameWindow.qml`, `components/RoundedSurface.qml`, `shaders/caelestia_frame.frag`, `surface_fill.frag`, `surface_mask.frag`, `surface_sdf.glsl`. Fill terpisah dari fade teks/controls. |
| Host drawer | `TopDrawerWindow.qml`, `LeftPopoutWindow.qml`, `BottomLauncherWindow.qml`, `LaunchpadWindow.qml`, `OsdWindow.qml`, `TopRightNotifWindow.qml`. Nama sisi bersifat historis, tetap uji empat sisi. |
| Regresi | `ui/tests/surface_test.cpp`, `scripts/test-drawer-stability.cjs`, `test-surface-layout.cjs`, `test-improvements.cjs`, `test-lyrics.cjs`. Tes alpha saja tidak cukup: RGB juga harus diperiksa. |

## Toolchain mesin ini

Path berikut dicek 23 Desember 2026. Jangan menganggap semuanya sudah ada di PATH sesi baru; jangan memasang ulang tool tanpa kebutuhan.

| Tool | Lokasi |
| --- | --- |
| Rust/Cargo | `E:\Dev\Fazril\Cargo\bin\rustc.exe`, `cargo.exe`; host `x86_64-pc-windows-gnu`, rustc `1.100.1` saat dicek. |
| Qt kit | `E:\Dev\Qt\6.9.3\mingw_64`; `bin\` memuat runtime Qt, `qsb.exe`, `qmllint.exe`, `qmlformat.exe`, `windeployqt.exe`. |
| Compiler C++ yang cocok Qt | `E:\Dev\Qt\Tools\mingw1310_64\bin\g++.exe`; prioritaskan direktori ini sebelum compiler MinGW lain. |
| CMake/Ninja | `E:\Dev\Fazril\WinLibs\mingw64\bin\cmake.exe`, `ninja.exe` ditemukan oleh `Get-Command`. Ini lokasi executable build tool, bukan alasan mengganti compiler Qt. |
| Node.js | `C:\Program Files\nodejs\node.exe`; tes memakai `node:test`, tanpa npm install tambahan. |
| Git | `C:\Program Files\Git\cmd\git.exe`. |
| PowerShell | Gunakan terminal PowerShell host; command panduan kompatibel tanpa `&&`. Quote path yang mengandung spasi. |

`rg` dan `kilo` tidak ditemukan oleh `Get-Command` pada PATH proses audit ini. Gunakan tool pencarian agent atau verifikasi lokasi binary sendiri; jangan menebak path. `Get-Command cargo,rustc,cmake,ninja,node,git` dan `rustc -vV` dapat mengecek ulang toolchain.

## Skill dan tool agent

| Skill | Lokasi / kapan dipakai |
| --- | --- |
| `ponytail` | `C:\Users\Fazril\.kilo\skills\ponytail\SKILL.md`; salinan repo ada di `skills/ponytail/SKILL.md`. Prinsip minimal juga sudah diwajibkan `AGENTS.md`. Pakai untuk solusi minimal, bukan alasan melewatkan validasi. |
| `graphify` | `C:\Users\Fazril\.config\kilo\skills\graphify\SKILL.md`. Untuk penelusuran hubungan source. `graphify-out/graph.json` tidak ada saat dicek; lookup terarah cukup dengan Grep/Glob/Read, jangan membangun graph besar tanpa alasan. |
| `kilo-config` | Skill bawaan Kilo, panggil `skill` dengan nama `kilo-config`. Untuk konfigurasi, agent, command, MCP dan Agent Manager; tidak ada path file lokal yang diverifikasi. |
| `reverse-engineer-anything` | `C:\Users\Fazril\.agents\skills\reverse-engineer-anything\SKILL.md`. Hanya bila task menyangkut artifact shipped, binary, runtime atau REA; bukan untuk membaca arsitektur source biasa. |

Dalam pekerjaan terakhir, prinsip ponytail dan alur lookup graphify dipakai untuk perubahan source; `kilo-config` dipakai untuk handoff konfigurasi. REA tidak diperlukan untuk patch lyrics/background terakhir. Ketersediaan skill/tool tergantung client sesi baru: bila loader skill tidak tersedia, baca `SKILL.md` yang relevan; path di atas bukan perintah untuk mengubah permission atau instalasi.

- Tool source: gunakan `read`, `glob`, `grep`; semua edit manual melalui `apply_patch`. Gunakan `bash`/terminal untuk Git/CMake/Cargo/Node, bukan untuk menulis ulang source.
- REA tersedia melalui MCP bernama `rea` bila client menghubungkannya, berupa tool `rea_*`. Tool MCP bukan file executable di repository. Endpoint/path binary REA lokal belum diverifikasi; jangan mengarang atau menyalin credential dari config. Tutup target dengan `rea_close_binary` bila selesai memakai sesi binary.
- Delegasi internal dapat memakai `task`. Jangan membuat Agent Manager session/worktree baru tanpa permintaan atau persetujuan pengguna. Untuk sesi terkelola gunakan API `agent_manager`; jangan edit `.kilo/agent-manager.json`.
- Config Kilo proyek berada di `.kilo/kilo.json`, global di `C:\Users\Fazril\.config\kilo\`. Taruh command/agent baru di `.kilo/command/` atau `.kilo/agent/` bila diminta, bukan `.kilocode/` atau `.opencode/`.
- `.kilo/kilo.json` berisi `snapshot: false`; ini tidak membuktikan backend sesi aktif sudah menerapkannya. Jangan menghapus cache/snapshot atau mengklaim sudah nonaktif efektif tanpa verifikasi.
- Handoff ini, `CURRENT_STATE.md`, `BUILD_AND_TEST.md`, `AGENTS.md` dan `Prompt for next agent.txt` cocok dengan ignore rules repo. Kelimanya dipilih eksplisit untuk publikasi dokumentasi 23 Desember tanpa mengubah `.gitignore`; cek `git ls-files` untuk status tracked aktual. Ignore rules bukan izin untuk stage config, cache atau artefak lain.
- Checkout lokal memakai SHA-1, sedangkan remote `origin` memakai SHA-256 saat dicek. Publikasi perlu checkout sementara dengan format remote dan penerapan patch yang ditinjau; jangan mengubah format checkout asli atau force-push. Hash commit lintas format memang berbeda; cocokkan isi tree dan remote ref.

## Cara menelusuri perubahan

1. Catat gejala, revisi DLL yang benar-benar dimuat, sisi bar, mode, skala dan langkah reproduksi. Bandingkan konfigurasi aktual dengan default. Lokasi utama adalah `%USERPROFILE%\.config\Celestia-X1\config.toml`. State sementara berada di `%LOCALAPPDATA%\Celestia-X1`. Hindari membagikan snapshot penuh yang berisi data pengguna.
2. Pilih jendela dari [peta UI](UI_COMPONENT_MAP.md). `Main.qml` bertipe `QtObject` dan mengikat beberapa `Window`. Periksa juga Loader, sinyal dan kondisi visibilitas. Untuk masalah kontur, bandingkan rect konten, backdrop frame dan posisi HWND pada waktu animasi yang sama.
3. Ikuti event dari QML ke `Core` yang dipasang oleh [main.cpp](../../ui/src/main.cpp). [IpcClient](../../ui/src/ipc_client.cpp) mengirim JSON per baris ke `\\.\pipe\CelestiaX1Core`. [IpcHub](../../crates/core/src/ipc_server.rs) meneruskan perintah ke loop Rust. Telusuri handler `UiToCore`, lalu snapshot atau pembaruan spesifik ke properti Qt. `WinSurface` di [win_surface.cpp](../../ui/src/win_surface.cpp) juga dapat memanggil Windows langsung dari proses UI.
4. Tentukan bukti yang diperlukan sebelum mengedit. Pisahkan source, artefak build, instalasi dan profil pengguna. Periksa diff awal dan akhir; pertahankan perubahan lain yang lebih baru. Jangan menggunakan catatan commit lama untuk menyimpulkan semua patch sudah terpublikasi.
5. Periksa [arsitektur](ARCHITECTURE.md), [risiko](KNOWN_ISSUES.md) dan [pedoman visual](DESIGN_GUIDELINES.md) sesuai area. Ubah lapisan pemilik masalah. Saat menambah setting, periksa default dan normalisasi, payload, persistence, notifikasi Qt dan refresh QML. Daftarkan resource baru di CMake.

## Pengujian dan batas perubahan

Mulai dari tes yang relevan, lalu perluas sesuai shared code yang disentuh. Contoh yang tidak meluncurkan desktop shell produksi:

```powershell
cargo test -p celestia-core --lib lyrics::tests
node --test scripts/test-drawer-stability.cjs scripts/test-surface-layout.cjs
```

Ikuti bagian command aman di [BUILD_AND_TEST.md](BUILD_AND_TEST.md) untuk compile UI/core dan menjalankan native fixture. Native tests membuat window sementara dan sebagian menguji fokus; jangan jalankan backend bersamaan pada desktop yang sama. Pisahkan gagal fixture/fokus dari bug produk, tetapi tetap catat kegagalannya.

- Jangan mengganti DLL yang sedang dimuat, menghapus lease, mengubah registry, memanggil Rescue atau menjalankan installer sebagai smoke test biasa. Watchdog memantau kematian Core. Hang atau crash UI saja tidak memenuhi kondisi tersebut.
- Pertahankan alur fokus, klik di luar, editor, urutan layer dan pemulihan taskbar ketika mengubah visual. Storage & Disks adalah referensi bentuk drawer. Hindari perubahan global `StyledRect` untuk satu sudut popup.
- Jangan menyimpulkan integrasi Windows dari preview, kelancaran dari screenshot, atau kelayakan distribusi dari build. Laporkan command, hasil gagal maupun lulus, batas lingkungan dan pengujian tersisa.
