# Celestia-X1 | Status dan bukti

## Status terbaru: 23 Desember 2026

Bagian ini menggantikan klaim status terkini dalam audit 13 Desember di bawah. Root Git aktif adalah `E:\Project\Windows 11 themes shell`, branch `main`, object format `sha1`; remote memakai `sha256`. Handoff awal disusun dari source/laporan yang ada. Saat persiapan publikasi 23 Desember, enam suite JS dan target Rust lyrics dijalankan ulang: 70 dan 18 tes lulus. Tes GPU di bawah berasal dari run patch sebelumnya, bukan run ulang publikasi.

### Patch lyrics dan background

- Lyrics: explicit blank cue dipertahankan; gap dari `end_ms` nyata ke cue berikutnya menjadi blank row yang dapat dipilih. Compact widget tetap terlihat kosong, panel panjang bergeser ke blank row dan mengikuti backward seek. Plain LRC tanpa cue kosong/end time tidak menghasilkan deteksi jeda nafas yang dapat diandalkan.
- Lyrics placement/backing: posisi eksplisit terhadap monitor, backing dipertahankan selama playback dengan lyrics, mask/presentation tidak dipersempit setiap frame. Avoidance mencakup OSD full footprint dan posisi tooltip resolved, selain transient surface yang sudah ada.
- Native layering: WinEvent reorder hook lintas proses dan coalesced layer repair menjaga popup/backdrop; ini tetap dibutuhkan untuk liquid connection meskipun fill kartu lokal.
- Background lokal: dashboard, shared popout widget, Search, Launchpad mode drawer, OSD dan notification popup membawa fill dalam HWND kontennya. Frame hanya menyumbang residual liquid connection. Fill kartu bawah dikompensasi untuk overlap sesuai urutan native layer; teks/controls tidak dipudarkan oleh kompensasi tersebut.
- Patch terakhir opacity: popup notifikasi memakai `RoundedSurface.fillColor` seperti drawer. `surface_fill.frag` dan `caelestia_frame.frag` memperhitungkan color uniform Qt yang premultiplied, sehingga RGB tidak dikalikan alpha dua kali. Regresi kini memeriksa warna RGB dan alpha, bukan alpha saja.
- File shader baru `ui/shaders/surface_fill.frag` adalah bagian wajib patch dan dipilih untuk publikasi bersama CMake/QML. Daftar perubahan aktual selalu periksa dengan `git status --short`, jangan stage semua file tanpa review.
- Validasi checkout publikasi menemukan regex tes `popupObstacles` hanya menerima LF; pemisahnya diperbaiki agar menerima CRLF juga. Ini koreksi portabilitas tes, bukan perubahan perilaku UI.

### Artefak dan deployment

| Artefak | Status terakhir |
| --- | --- |
| `ui/build/celestia_ui.dll` | Build final patch RGB/opacity berhasil. Ini artefak UI terbaru dari pekerjaan 23 Desember. |
| `target/release/celestia_core.dll` | Build Release parser blank interlude sebelumnya berhasil. Patch warna terakhir tidak mengubah Core. |
| Instalasi aktif | Pengguna melaporkan sudah mencoba kedua DLL sebelum patch warna terakhir, dan background notification sebelumnya tidak hilang lagi. Tidak ada pemeriksaan digest/modul aktif setelah itu; jangan klaim DLL UI final sudah dipasang. |
| Paket r4 di `release/` | Installer/ZIP/folder r4 pekerjaan sebelumnya dipertahankan; tidak di-regenerate untuk patch lyrics/background/RGB terakhir. Bukan bukti isi DLL terbaru. |
| Git/publikasi | Source patch dan dokumentasi disiapkan untuk publikasi terpisah dari paket r4. Status berhasil hanya ditentukan oleh commit/remote ref, bukan catatan ini. Checkout publikasi SHA-256 perlu dibandingkan isinya dengan checkout lokal SHA-1. |

### Hasil tes terakhir

Hasil GPU berikut berasal dari pelaksanaan patch sebelum edit handoff. Enam suite JS dan 18 tes lyrics dikonfirmasi ulang saat persiapan publikasi. Total Qt mencakup `initTestCase` dan `cleanupTestCase`.

| Verifikasi | Hasil dan cakupan |
| --- | --- |
| Full `surface_test`, D3D11/threaded | **39 passed, 0 failed** pada DLL UI final. Beberapa fixture lama masih mengeluarkan warning Theme/Core; jangan samakan suite hijau dengan tanpa warning. |
| Target OpenGL/basic | **7 passed, 0 failed**: kesamaan RGB/alpha notification-drawer-frame, local notification fill, stress notification, overlap opacity, serta background host. Bukan full suite OpenGL. |
| Background hosts | **72 kasus** per backend: empat sisi, empat alpha levels, lima host dan 14 section popout. Frame disembunyikan, sudut diperiksa, animasi dibalik, HWND host dibuat ulang. |
| Notification stress | **40 siklus**, delapan posisi x lima animasi; drawer + lyrics + OSD aktif. Regresi tetap lulus setelah patch warna. |
| RGB/alpha | Palet terang/gelap, opacity 0, 0.25, 0.52, 0.75 dan 1; padding popup/drawer serta interior bar frame dibandingkan. Baseline gagal karena drawer RGB terlalu gelap, patch final lulus. |
| Enam suite JS | **70 passed, 0 failed**; daftar command di BUILD_AND_TEST.md. |
| Core library sebelum patch warna | **66 passed, 2 ignored**; dua tes hardware/inventori tidak dijalankan. Target lyrics **18 passed**. Tidak ada perubahan Rust pada patch warna terakhir. |

Laporan lokal di `C:\Users\Fazril\AppData\Local\Temp\kilo\`: `notif-opacity-baseline.txt`, `notif-opacity-d3d.txt`, `notif-color-final-d3d11.txt`, `notif-color-final-opengl.txt`. Path diverifikasi ada saat handoff; file Temp dapat hilang.

### Batas yang belum ditutup

- Tidak ada deployment, packaging atau restart shell aktif dalam alur publikasi source. Tes fixture dan commit/push tidak membuktikan instalasi pengguna memuat DLL yang sama.
- Physical mixed-DPI, origin monitor negatif pada perangkat nyata, frame pertama DWM, pacing dan semua kondisi shell Windows belum diverifikasi end-to-end.
- Tes native membuat window dan sebagian menguji fokus. Run lama pernah gagal tes hover Wi-Fi saat full suite lalu lulus terisolasi; run full final di atas lulus. Jangan menghapus riwayat gagal atau menganggap seluruh backend/full-suite selalu hijau.
- `.kilo/kilo.json` menyatakan `snapshot: false`; penerapan efektif pada backend sesi belum dibuktikan. Jangan cleanup snapshot/worktree tanpa izin.

## Arsip audit: 13 Desember 2026

Bagian selanjutnya dipertahankan sebagai histori audit lama. Angka tes, versi, hash, referensi file yang mungkin sudah hilang, klaim tanpa Git dan kondisi instalasi di bawah bukan keadaan sekarang. Bila bertentangan, periksa source terbaru dan bagian 23 Desember di atas.

Audit 2026-12-13 saat itu tidak memiliki commit Git yang dapat diidentifikasi. Pemeriksaan membaca source, laporan yang sudah ada dan hash berkas; tidak menjalankan runtime baru selama audit tersebut.

## Fase dan rilis

Bagian 5 [PROGRESS_SUMMARY.md](../../PROGRESS_SUMMARY.md) mencatat Phase 5 selesai, termasuk uji installer terdahulu. Pembukanya masih berhenti di 4.7b. [REVERSIBLE_CHANGES.md](../../REVERSIBLE_CHANGES.md) mencatat deployment dan rollback berikutnya sampai unified rounded surface. Bagian akhirnya mendahului laporan GPU final. Tidak ada bukti penyelesaian Phase 6. Status kandidat lokal di bawah mengacu pada revisi yang dapat dicocokkan dengan hash.

| Artefak | SHA-256 staging dan instalasi pada audit | Awal SHA-256 di bundle distribusi |
| --- | --- | --- |
| `Celestia-X1.exe` | `16BFE9AC93E5BFB68A2FF8364A01D0371152DCADA3107BB201A5E0ADEFFE7475` | `16BFE9AC` sama |
| `celestia_core.dll` | `1FC9EC1B8EB726E9F862CD225CFF253BA93890A8785FEFA63655A05889C57097` | `DEA699EF` berbeda |
| `celestia_ui.dll` | `5A5808E8B9E4CDF988D788C329ACD1E42BF6C93358CDC3D96BF4DDB010CD20BF` | `638137CB` berbeda |
| `celestia-rescue.exe` | `1D38733A888AACC795E652768B4C9B6E7E9E577EA497121BF0BC8DC977B97186` | `590CF08B` berbeda |
| `celestia-setup.exe` | `011215F70A17491D04B1B4FB0502DB334D32A7FDB3B07059C5AEC61B894CF733` | `17FF2AC1` berbeda |

Audit mencocokkan ulang semua 52 entri laporan instalasi di `dist/` dan `E:\Apps\Celestia-X1`. Perbandingan kolom terakhir hanya mencakup lima berkas di `release/Celestia-X1-v0.1.0-Windows-x64/bundle/`. Hash berbeda tidak menjelaskan penyebab atau urutan build. ZIP bernama sama tersedia tetapi isinya belum dibandingkan. Status publikasi eksternal **unknown**. Workspace dan [skrip paket](../../scripts/package-release.ps1) memakai `0.1.0`, sedangkan `APP_VERSION` [installer](../../crates/installer/src/main.rs) adalah `0.5.0`.

## Terimplementasi dan terverifikasi dalam cakupan uji

| Objek | Bukti | Batas |
| --- | --- | --- |
| Layout dan radius | [Enam tes Node](../../scripts/test-surface-layout.cjs) tercatat 6/6, mencakup batas layar, avoidance, kontak dan rect kecil | Geometri JS |
| Build dan penempatan berkas | Build Release tercatat sukses, 52/52 berkas cocok saat audit | Tidak menguji installer baru atau setiap fitur DLL |
| Bar dan frame | 576 kasus GPU pada empat skala, empat sisi, tiga frame style, rounding aktif/nonaktif dan lebar 40/52/72 | Dua ukuran sintetis 1365x917 dan 1281x801 |
| Drawer Launchpad dan Search | Geometri empat sisi, reveal 0.12/0.5/1, mask, kontak dan ukuran texture fisik lulus | Ukuran nominal 780x540 dan 520x376 di harness |
| Storage & Disks | 144 perbandingan, 432 assertion lulus untuk siluet alpha ambang 128, interior opaque di luar pita AA dan lokalisasi perubahan | 0/144 identik seluruh RGBA. Perbedaan berada di pita antialiasing dua piksel fisik |
| Popup | 44 kasus jarak kontak, konten bervariasi dan antrean tiga item diuji. Seluruh 20 endpoint ketat lulus pada suite terisolasi | Satu kegagalan matriks tetap tercatat di bawah |

**Hasil GPU** memakai Qt 6.9.3, D3D11 RHI dan AMD Radeon(TM) Graphics. Matriks utama mencapai 910/910 pada skala 1, 1.25 dan 1.5 serta 909/910 pada 2, total **3639/3640**. Endpoint fade terlewat ketika `autoHideTimer` fixture 6500 ms habis selama readback. Suite terpisah memperpanjang timer fixture dan mencapai **264/264**. Dua kegagalan diagnostik awal terkait sampel sebelum tick pertama dan penutupan window antrean dicatat terpisah. Tidak ada kegagalan tanpa klasifikasi atau error shader/QML yang dilaporkan dalam delapan run final. Laporan memverifikasi 710 digest PNG. Audit dokumen mencocokkan ulang 55 berkas sumber UI dengan manifest kompilasi harness.

## Terimplementasi, pengujian belum lengkap

Kolom integrasi menunjukkan sambungan yang ditemukan di source. Bukti runtime lama berlaku untuk revisi saat dicatat. Verifikasi rilis per fitur memerlukan pengujian pada artefak tujuan. Tanda `belum` berarti bukti yang memadai belum ditemukan.

| Fitur | UI | Backend | Integrasi | Runtime | Rilis kandidat |
| --- | --- | --- | --- | --- | --- |
| Startup dan IPC | Qt host | Core, supervisor, watchdog | Pipe dan shutdown terhubung | Startup dan snapshot native tercatat, shutdown bersih pada revisi sebelumnya | Startup lokal dilaporkan, crash recovery belum |
| Launcher dan Launchpad | Search dan grid terpisah | Indeks dan CRUD shortcut | Hasil pencarian, perintah dan snapshot | GPU dan capture native Launchpad. Click-away Search tercatat sebelum refinement | Uji fokus kedua mode dan tombol fisik belum lengkap |
| Notification Center dan popup | Daftar, reply, action dan preview | Listener dan aktivasi Windows | Preview lokal, aksi nyata lewat pipe | Fixture GPU dan bukti Windows historis | Antrean native, reply dan DWM kandidat belum |
| Controls dan OSD | Slider, perangkat, baterai, indikator | Audio, WMI dan konektivitas | Perintah, telemetry dan `show_osd` | Bukti UI terisolasi dan historis | Perangkat berbeda belum |
| Dashboard, lirik, visualizer | Media, Performance, Tool, Canvas dan karaoke | GSMTC, provider dan loopback | `media_lyrics_update`, `perf_update`, `audio_spectrum` | Tes worker dan harness lama | Sinkronisasi live serta beban panjang belum |
| Widget, jam, Settings, wallpaper | Jendela desktop, editor, sepuluh tab dan overlay | Layout, provider, tema dan rotasi | Config dan snapshot | Harness QML lama serta catatan Phase 5 | Semua gaya dan DPI fisik belum |
| Aplikasi aktif, peek, tray, desktop virtual | Grup, thumbnail dan menu | WinEvent, DWM, tray dan COM | HWND, aksi dan pinning | Catatan live historis | Explorer restart dan lintas build Windows belum |
| Cuaca, crypto, disk, traffic, kalender | View per section | Provider HTTP, Win32 dan penyimpanan lokal | Snapshot, refresh dan aksi | Bukti lama, siluet disk diuji GPU | Integrasi data terbaru belum |

Rujuk [peta UI](UI_COMPONENT_MAP.md) untuk pasangan file tiap baris. Catatan historis terakhir untuk `cargo test --workspace` menyebut 6 Core dan 5 protocol lulus. Laporan Qt offscreen 94/94 memakai pengganti WinSurface. Keduanya mendahului validasi GPU final.

## Implementasi parsial

- [Control Center](../../crates/core/src/control_center.rs) menyimpan DND lokal. Keberhasilan mengubah DND sistem tidak terbukti. Brightness memakai cache optimistis. [Konektivitas](../../crates/core/src/connectivity.rs) bergantung pada profil WLAN dan perangkat yang dikenal.
- [Reload config](../../crates/core/src/lib.rs) memperbarui sebagian manager saja. [Widget custom](../../crates/core/src/widgets_manager.rs) memiliki jalur reload eksplisit. Jangan menjanjikan semua perubahan file aktif langsung.
- [Installer](../../crates/installer/src/main.rs) memiliki rollback, dengan batas pemulihan file lama dan waktu pencatatan manifest. Lihat [risiko operasional](KNOWN_ISSUES.md).

## Batas yang diketahui

[Main.qml](../../ui/qml/Main.qml) memilih layar pertama. Perubahan resolusi fisik, mixed DPI, z-order DWM lintas kondisi, flicker dan frame pacing belum tervalidasi penuh. Angka performa historis tidak memberi jaminan untuk kandidat ini.

## Belum diimplementasikan dalam jalur yang diaudit

Tidak ditemukan pembuatan satu set shell per monitor di `Main.qml`, pemantauan hang via heartbeat di [watchdog](../../crates/core/src/watchdog_mode.rs), atau respawn otomatis UI di [supervisor](../../crates/core/src/supervisor.rs). Ketiganya adalah batas fungsi yang teramati. Status roadmap untuk masing-masing unknown.

## Komponen lama dan deprecations

[README.md](../../README.md) masih menggambarkan executable Core/UI terpisah dan lokasi Roaming. [Build saat ini](../../scripts/build.ps1) membersihkan executable lama dari staging. Watchdog standalone masih anggota workspace. Roaming tetap berguna untuk migrasi dan fallback. `LeftBarWindow`, `TopDrawerWindow` dan `BottomLauncherWindow` masih aktif. Tidak ditemukan deklarasi deprecation formal untuk modul QML tersebut.

## Lokasi bukti lokal

Di mesin audit, gunakan `%TEMP%\kilo` sebagai basis. Berkas sementara ini bisa hilang dan tidak disertakan dalam paket dokumentasi.

- `celestia-release-installed.json` mencatat verifikasi instalasi pada 02:03 UTC.
- `rounded-gpu-harness/compile-identity.json` mencatat hash sumber. Di bawah `rounded-gpu-harness/evidence-corrected/` tersedia `index.html`, `results.json`, `summary.json` dan `completion-audit.json` pada 02:07 UTC.
- `qml-runtime-harness/build/runtime-report.json` adalah laporan offscreen sebelumnya. `celestia-native-rounded-actual-launchpad.png` adalah capture Launchpad. Catatan [checkpoint](../../REVERSIBLE_CHANGES.md) memuat referensi Storage dan hash arsip sebelum refinement.
