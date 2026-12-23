# Celestia-X1 | Build, pengujian dan distribusi

Diperbarui 23 Desember 2026. Jalankan command dari `E:\Project\Windows 11 themes shell`, bukan root workspace `E:\`. Bagian command aman berikut adalah alur terbaru. Bagian audit 13 Desember dipertahankan sebagai referensi historis, bukan izin untuk menjalankan staging/deployment atau menghentikan shell pengguna.

## Alur aman saat ini

Jangan menjalankan `scripts/build.ps1`, `scripts/package-release.ps1`, `run-dev.ps1`, installer/uninstaller atau Rescue untuk pekerjaan perbaikan biasa. Jangan stop proses, menimpa instalasi `E:\Apps\Celestia-X1`, mengubah config pengguna atau cleanup artefak tanpa instruksi eksplisit baru. Compile source secara langsung:

```powershell
# Per sesi terminal; toolchain Qt ini tidak selalu ada di PATH awal.
$QtRoot = 'E:\Dev\Qt\6.9.3\mingw_64'
$MingwBin = 'E:\Dev\Qt\Tools\mingw1310_64\bin'
$env:PATH = "$MingwBin;$QtRoot\bin;$env:PATH"

# UI/QML/shader: output ui/build/celestia_ui.dll.
cmake --build ui/build --parallel 4

# Hanya jika source Core berubah: output target/release/celestia_core.dll.
cargo build --release -p celestia-core --lib

# Fixture native terpisah; build UI dahulu agar resource QML/shader terbaru terpakai.
cmake --build ui/tests/build --parallel 3
```

Periksa exit code setiap command sebelum melanjutkan. Build Core Release dapat melebihi 120 detik; gunakan timeout lebih panjang atau tool background monitor. Jangan menganggap tool timeout berarti child process pasti berhenti, dan jangan hentikan proses yang bukan milik build tersebut.

Bila direktori build belum ada atau cache menunjuk checkout/kit lain, verifikasi parent dan cache dahulu. Jangan hapus cache/output secara membabi buta. Konfigurasi awal yang sesuai proyek:

```powershell
cmake -S ui -B ui/build -G Ninja "-DCMAKE_PREFIX_PATH=$QtRoot" -DCMAKE_BUILD_TYPE=Release
cmake -S ui/tests -B ui/tests/build -G Ninja "-DCMAKE_PREFIX_PATH=$QtRoot" -DCMAKE_BUILD_TYPE=Release
```

Executable CMake/Ninja saat handoff ditemukan di `E:\Dev\Fazril\WinLibs\mingw64\bin\`; compiler C++ tetap prioritaskan MinGW kit Qt di atas. Lihat tabel lengkap [AGENT_HANDOFF.md](AGENT_HANDOFF.md) untuk Rust, Node, Git dan skill.

### Tes source dan fixture

```powershell
cargo test -p celestia-core --lib lyrics::tests
cargo test -p celestia-core --lib
node --test scripts/test-lyrics.cjs scripts/test-drawer-stability.cjs scripts/test-improvements.cjs scripts/test-surface-layout.cjs scripts/test-bar-layout.cjs scripts/test-widget-styles.cjs
```

`ui/tests/CMakeLists.txt` adalah proyek tes nyata: `surface_test`, `celestia_ipc_test`, `settings_activation_test`. Klaim lama di bawah bahwa target Qt tidak ada sudah tidak berlaku. `surface_test` memuat DLL UI dengan fixture disconnected dan menampilkan window native sementara; jangan menggantinya dengan launch shell produksi. Jangan menjalankan tes yang berebut fokus secara paralel pada desktop yang sama.

Contoh menjalankan regresi warna dengan Node agar terminal menunggu executable GUI sampai selesai dan membaca exit code dengan benar. PATH Qt dari langkah sebelumnya diwariskan; report dipilih oleh QtTest, bukan diarahkan dari stdout GUI:

```powershell
$env:QSG_RHI_BACKEND = 'd3d11'
$env:QSG_RENDER_LOOP = 'threaded'
node -e "const cp=require('node:child_process'); const r=cp.spawnSync('ui/tests/build/surface_test.exe',['notificationMatchesDrawerAtReducedOpacity','-o','ui/tests/build/notification-opacity.txt,txt'],{stdio:'inherit',timeout:90000}); if(r.error) throw r.error; process.exit(r.status ?? 1);"
```

Untuk full suite, hapus argumen nama testcase dan naikkan timeout, misalnya `480000` ms. Untuk backend alternatif gunakan `QSG_RHI_BACKEND=opengl`, `QSG_RENDER_LOOP=basic`, lalu jalankan subset relevan secara bergantian. Pilihan nama testcase meliputi `notificationBackdropTracksNativePopup`, `allDrawerBackgroundsSurviveWithoutFrame`, `overlappingLocalBackgroundsKeepSingleOpacity`, `lyricsGapsKeepBackingAtEveryPosition`, dan `expandedLyricsSelectsBlankInterludes`. Baca isi laporan sebelum menyatakan lulus; total Qt menyertakan init/cleanup.

Jangan hanya membandingkan alpha: color uniform Qt premultiplied. Regresi warna harus memeriksa RGB + alpha pada opacity rendah, terang/gelap, tanpa kontrol opaque menutupi titik sampel. Bedakan pixel fixture dengan hasil DWM/shell nyata dan DPI fisik. Hasil terbaru dicatat di [CURRENT_STATE.md](CURRENT_STATE.md); tidak menjalankan tes ulang adalah batas yang harus disebut saat hanya mengedit dokumentasi.

## Referensi historis: audit 13 Desember 2026

Command staging/run/install di bawah memiliki efek samping pada proses dan profil pengguna. Hanya pelajari sebagai referensi kecuali pengguna secara eksplisit mengotorisasi operasi itu. Jumlah tes, dependency dan keadaan staging/instalasi pada bagian ini berasal dari revisi lama, bukan baseline terbaru.

## Siapkan lingkungan

- Windows 11 x64, Rust dan Cargo dengan host GNU `x86_64-pc-windows-gnu`. [Workspace](../../Cargo.toml) menggunakan edition 2021 dan [Cargo.lock](../../Cargo.lock). Tidak ada pin MSRV proyek yang ditemukan. Cache mesin audit mencatat rustc 1.100.1. Gunakan `rustc -vV` dan `cargo --version` untuk memeriksa lingkungan setempat.
- [CMakeLists.txt](../../ui/CMakeLists.txt) meminta CMake 3.21+, C++20, Qt 6.8+ dengan Core, Gui, Qml, Quick, QuickControls2 dan ShaderTools. Jalur referensi memakai Qt 6.9.3 MinGW x64, GCC 13.1, `windres`, Ninja dan `windeployqt`. Periksa `cmake --version`, `ninja --version` dan `node --version`. Tes JS memakai `node:test`.
- [build.ps1](../../scripts/build.ps1) menambah direktori Cargo, MinGW dan Qt ke PATH serta menetapkan `CARGO_HOME=E:\Dev\Cargo`. Parameter `-QtRoot` dan `-MingwBin` hanya mengganti jalur Qt dan compiler. Skrip mengharapkan hasil Cargo langsung di `target\debug` atau `target\release`. Periksa override lokasi output dan target Cargo bila hasil tidak ditemukan.

## Tes sebelum staging

```powershell
cargo fmt --all -- --check
cargo test --workspace
node --test scripts/test-surface-layout.cjs
```

`cargo fmt` membutuhkan rustfmt. [Protocol](../../crates/protocol/src/lib.rs) memuat lima tes tentang TOML invalid, lease, NDJSON, default lama dan normalisasi presentation. [Media](../../crates/core/src/media.rs) dan [lyrics](../../crates/core/src/lyrics.rs) masing-masing memiliki tiga tes. [Enam tes layout](../../scripts/test-surface-layout.cjs) memeriksa sisi, posisi, avoidance, inset dan radius. Tidak ditemukan target pengujian otomatis Qt dalam CMake proyek. Untuk cek parser tanpa menulis ulang QML, gunakan Qt SDK yang cocok. Output format diarahkan ke memori kosong.

```powershell
& 'E:\Dev\Qt\6.9.3\mingw_64\bin\qmlformat.exe' --ignore-settings .\ui\qml\Main.qml | Out-Null
```

Periksa `$LASTEXITCODE` sesudah tiap command. Parser tidak memeriksa seluruh binding runtime. Untuk kompilasi komponen secara terpisah tanpa tahap staging, gunakan `cargo build --workspace --release` atau `cmake --build ui/build` jika direktori CMake sudah dikonfigurasi dengan profil dan toolchain yang diinginkan. Keduanya mengubah output build.

## Build lengkap dan run

**Peringatan sebelum menjalankan skrip.** Tahap staging menghentikan proses Celestia berdasarkan nama menggunakan `-Force`. Ini juga dapat mengenai instalasi aktif beserta watchdog. Gunakan Exit Shell, periksa pemulihan taskbar dan pastikan tidak ada instance aktif sebelum menjalankan salah satu varian berikut. Pilih satu profil. Keduanya memakai `ui/build` dan `dist` yang sama.

```powershell
# Debug
powershell -NoProfile -File .\scripts\build.ps1
```

```powershell
# Release dengan jalur SDK mesin audit
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/build.ps1 -Release -QtRoot E:\Dev\Qt\6.9.3\mingw_64 -MingwBin E:\Dev\Qt\Tools\mingw1310_64\bin
```

Urutan [build](../../scripts/build.ps1) adalah Cargo workspace, CMake/Ninja, staging, `windeployqt --qmldir` dan runtime MinGW. Release memakai LTO, satu codegen unit, strip dan `opt-level="s"`. CMake menambahkan `-Wa,-mbig-obj` untuk unit QML besar. Periksa empat shader pada langkah QSB. Include `surface_sdf.glsl` memerlukan dukungan `GL_GOOGLE_include_directive` pada shader pemakai.

Pastikan `dist/` memuat `Celestia-X1.exe`, `celestia_core.dll`, `celestia_ui.dll`, `celestia-rescue.exe`, `celestia-setup.exe`, DLL Qt/MinGW dan plugin Windows. Release berusaha membuang `qmltooling`. Periksa staging manual untuk sisa profil sebelumnya. Warning deployment Vulkan, direktori QML dan DX compiler pernah muncul. Nilai dampak sesuai output aktual.

```powershell
powershell -NoProfile -File .\scripts\run-dev.ps1
```

[run-dev.ps1](../../scripts/run-dev.ps1) menjalankan `dist\Celestia-X1.exe` tanpa flag dan membangun Debug bila launcher hilang. Alternatif langsung adalah `& .\dist\Celestia-X1.exe`. Pilih satu cara. Profil tersimpan berlaku untuk keduanya. Startup dapat membuat data pengguna, mengakses provider dan menyembunyikan taskbar. `--no-ui` tetap menjalankan Core. Gunakan profil Windows terpisah untuk pengujian isolasi.

## Diagnosis runtime

1. Periksa role, lokasi executable dan DLL. [Launcher](../../crates/launcher/src/main.rs) mengembalikan 11/12 ketika gagal memuat DLL UI/menemukan export UI, dan 21/22 untuk DLL atau export Core/watchdog.

```powershell
Get-CimInstance Win32_Process -Filter "Name='Celestia-X1.exe'" | Select-Object ProcessId,ParentProcessId,ExecutablePath,CommandLine
Get-Process -Name 'Celestia-X1' -ErrorAction SilentlyContinue | ForEach-Object { $_.Modules } | Where-Object { $_.ModuleName -in 'celestia_core.dll','celestia_ui.dll' } | Select-Object ModuleName,FileName
```

2. Untuk satu sesi diagnosis dengan staging Debug dan tanpa instance lain, aktifkan log sebelum launch. `Start-Process` menjalankan shell nyata. Gunakan terminal kedua untuk membaca hasil. Log dapat memuat informasi pengguna.

```powershell
$env:RUST_LOG = 'info'
$env:QSG_INFO = '1'
$stamp = Get-Date -Format 'yyyyMMdd-HHmmss'
$stdout = Join-Path $env:TEMP "celestia-$stamp.out.log"
$stderr = Join-Path $env:TEMP "celestia-$stamp.err.log"
Start-Process -FilePath (Resolve-Path '.\dist\Celestia-X1.exe').Path -RedirectStandardOutput $stdout -RedirectStandardError $stderr -PassThru
Get-Content -LiteralPath $stdout,$stderr -Tail 80
```

[Core](../../crates/core/src/lib.rs) memilih filter environment atau `info` di Debug dan `warn` di Release. Release memakai subsystem GUI. Stream child Qt dapat tidak diteruskan. Jika kosong, periksa output debugger Qt dan lokasi modul. Tidak ditemukan logger berkas permanen di startup ini. Gunakan sesi PowerShell sementara agar variabel diagnostik tidak terbawa ke run berikutnya.

3. Untuk probe IPC terkontrol, gunakan klien named pipe lokal dengan timeout, baca pesan sampai `state_snapshot`, lalu tutup koneksi. `{"type":"request_snapshot"}` diakhiri newline. Periksa `state.core_pid`, `version`, `config_warning`, `taskbar_hidden`, `watchdog_active`, `hotkey_statuses`. Jangan menyimpan seluruh payload tanpa penyaringan. `{"type":"quit_shell"}` menghentikan shell aktif. `shutdown` berjalan dari Core ke UI. Lihat [kontrak](ARCHITECTURE.md).

## Regresi sebelum distribusi

| Perubahan | Pemeriksaan dan bukti yang dicatat |
| --- | --- |
| Config dan IPC | Uji config lama, input invalid dan perubahan satu field. Bandingkan properti Qt, snapshot, TOML sesudah save dan nilai sesudah restart. |
| UI | Uji hover, klik ulang, Escape, click-away, editor, fokus, fullscreen dan kembali. Coba empat sisi bar, tiga frame style, skala 100/125/150/200%, panel sempit dan teks panjang. |
| Shader | Bandingkan alpha, rim, siluet Storage dan kebocoran gambar saat reveal. Jalankan preview Test Notification di Popups & Drawers. Uji notifikasi Windows hanya dengan data uji. |
| Windows | Uji AppBar, taskbar, pergantian monitor dan DPI fisik di lingkungan terkendali. Setelah Exit Shell, cek proses, lease dan area kerja. Gunakan VM untuk pengujian crash dan recovery. |
| Performa | Rekam frame time, GPU, CPU, private bytes, handle dan interval sampel ketika idle, playback, animasi dan fullscreen. Ulangi setelah beberapa siklus buka/tutup. |

Harness offscreen dan GPU pada [laporan status](CURRENT_STATE.md) berada di Temp mesin audit. Mesin baru memerlukan fixture setara. Jangan menyimpulkan hasil GPU dari tes Node atau hasil DWM dari render offscreen.

## Packaging dan deployment

1. Tinjau `dist/` untuk data pribadi dan DLL sisa. [package-release.ps1](../../scripts/package-release.ps1) menyalin seluruh isinya dan menghapus staging paket serta ZIP lama dengan versi yang sama. Arsipkan dahulu bila diperlukan. Default memanggil build Release dengan risiko penghentian proses di atas.

```powershell
powershell -NoProfile -File .\scripts\package-release.ps1 -Version 0.1.0
```

2. Gunakan `-SkipBuild` hanya bila staging Release sudah diverifikasi, misalnya setelah build dengan jalur SDK khusus. Parameter versi memilih nama paket. Periksa `release\Celestia-X1-v0.1.0-Windows-x64.zip` dengan `tar -tf .\release\Celestia-X1-v0.1.0-Windows-x64.zip`. Bandingkan hash berkas hasil ekstraksi, `bundle/`, setup di root paket dan staging. Gunakan `Get-FileHash -Algorithm SHA256 .\dist\celestia_ui.dll` sebagai contoh. Daftar isi ZIP saja tidak menjamin kesamaan hash.
3. Bila instalasi memang diminta, [install.ps1](../../scripts/install.ps1) menerima `-InstallDir` dan `-AutoStart`, meneruskan `install --source ... --dir ...` ke Setup. Default wrapper `E:\Apps\Celestia-X1`. Bila Setup hilang, wrapper memanggil build Release. [uninstall.ps1](../../scripts/uninstall.ps1) menerima `-Mode interactive`, `app-only`, `full` atau `rescue-only`. Mode full dapat menghapus data pengguna. Periksa [risiko sandbox dan rollback](KNOWN_ISSUES.md) sebelum menjalankan Setup.
4. Pisahkan bukti packaging, install, startup dan penerimaan fitur. Catat hash, profil build, versi SDK, hasil smoke test, perubahan konfigurasi serta lokasi recovery. Deployment salin berkas pada [riwayat](../../REVERSIBLE_CHANGES.md) tidak menjalankan ulang installer.
