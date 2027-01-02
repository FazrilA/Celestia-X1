# Celestia-X1

[English](README.md) · **Bahasa Indonesia**

Celestia-X1 adalah shell pendamping Windows 11 yang ditulis dengan Rust dan Qt Quick/QML. Aplikasi ini bisa berjalan berdampingan dengan taskbar Windows atau menggantikannya dengan bar shell sendiri yang bisa dikonfigurasi. Installer Windows memakai default `C:\Program Files\Celestia-X1`; pengaturan pengguna dan widget kustom tetap berada di direktori konfigurasi pengguna saat ini.

## Fitur

- Dua mode shell: Safe Companion membiarkan taskbar Windows aktif; Soft Replacement menyembunyikannya dan memakai keeper pemulihan untuk mengembalikan keadaan awal saat shutdown atau gagal.
- Bar shell empat sisi yang bisa diatur, drawer, popout, widget desktop, permukaan beranimasi, palet Material dari wallpaper, opacity, serta gaya sudut/frame.
- Launcher dan Launchpad dengan pencarian aplikasi, shortcut tersemat, pencarian/aksi file, grup, dan navigasi keyboard.
- Pengelompokan aplikasi berjalan, preview dan aksi jendela, bagian bar yang bisa diurutkan, ikon system tray, serta hotkey pindah dan pemindahan aplikasi antar virtual desktop.
- Widget Desktop Clock, System Monitor, dan Now Playing dengan gaya, posisi, skala, format jam, dan penempatan otomatis yang bisa diatur.
- Widget QML kustom berbasis folder, penyedia data periodik opsional, dan Widgets Manager untuk mengaktifkan, memosisikan, mengubah ukuran, serta memuat ulang widget.
- Kontrol media, seek, artwork, audio visualizer, dan lirik sinkron dari provider yang didukung atau file lokal.
- Pusat notifikasi dan popup, aksi notifikasi Windows, preview, dismissal, serta kontrol status di layar.
- Settings untuk perilaku shell, tema dan presentasi, tata letak bar, hotkey, widget, wallpaper, cuaca, crypto, disk, audio, jaringan, dan perilaku UI terkait aksesibilitas.
- Cuaca dan grafik pasar crypto yang bisa diatur, termasuk riwayat rentang panjang; tampilan disk dan live network traffic.
- Riwayat Internet Usage untuk unduhan/unggahan dan pemakaian per aplikasi bila Windows menyediakannya. Penghitung dan riwayat aplikasi bersifat lokal untuk pengguna ini; Windows dapat menunda atau tidak mengatribusikan sebagian proses.
- Installer Windows yang bisa dibalik, dengan rollback update, lokasi instalasi yang bisa diatur, data pengguna yang dipertahankan, dan dukungan Emergency Rescue.

Sebagian data bergantung pada layanan Windows, dukungan perangkat, akses jaringan, atau izin. Aplikasi tidak menjamin Windows dapat mengatribusikan setiap byte jaringan ke suatu proses. Penghitung per aplikasi ETW dimulai saat diminta; Windows dapat meminta persetujuan administrator. Cuaca dan data pasar memakai provider eksternal.

## Instalasi

Unduh installer Windows x64 dari [GitHub Releases](https://github.com/FazrilA/Celestia-X1/releases). Jalankan installer, tinjau tujuan dan opsi startup, lalu pilih mode shell di Settings. Safe Companion membiarkan taskbar Windows terlihat. Soft Replacement menyembunyikannya dan sebaiknya diuji dengan opsi Emergency Rescue tersedia sebelum diandalkan.

Memperbarui source atau mengunggah rilis tidak memperbarui salinan yang sudah terpasang. Pasang rilis baru secara terpisah. Perilaku backup dan pemulihan dijelaskan di installer dan `docs/agent-context/KNOWN_ISSUES.md`.

## Menambah Widget Kustom

Widget kustom adalah folder QML. Widget kustom biasa tidak memerlukan perubahan pada Rust, protokol IPC, atau rebuild Celestia-X1.

1. Buka **Widgets Manager** dari bar shell lalu pilih **Open Widgets Folder**. Lokasi default di Windows adalah `%USERPROFILE%\.config\Celestia-X1\widgets` (aplikasi beralih ke `%APPDATA%\Celestia-X1\widgets` bila path profil pengguna tidak tersedia).
2. Buat folder dengan nama yang stabil sebagai ID, misalnya `my-status`.
3. Tambahkan `manifest.toml` dan `Widget.qml` ke folder tersebut.
4. Muat ulang widget di Widgets Manager, aktifkan widget, dan buka kunci posisi widget untuk memindahkan atau mengubah ukurannya.

Aplikasi membuat folder pemula `hello-custom` pada startup pertama. Folder itu referensi terbaik untuk konteks QML saat ini dan format provider opsional. Manifest minimal:

```toml
name = "My Status"
author = "Your Name"
width = 252
height = 96
default_x = 368
default_y = 48
```

`width` dibatasi 120–720 dan `height` 60–520. Nilai posisi adalah koordinat awal; posisi tersimpan pengguna berlaku setelah widget dipindahkan. Skala widget dibatasi 70% sampai 175%.

Buat `Widget.qml` sebagai `Item` QML. `Core` menyediakan data shell langsung, `Theme` menyediakan palet saat ini, dan `widgetData` menyediakan keluaran provider opsional:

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

Untuk menambah data langsung, secara opsional tambahkan field berikut ke `manifest.toml`:

```toml
command = "@{ host = $env:COMPUTERNAME } | ConvertTo-Json -Compress"
interval_sec = 30
```

Perintah berjalan sebagai pengguna saat ini di proses PowerShell tersembunyi selama widget aktif. Interval polling minimal 3 detik. Standar output diteruskan ke QML sebagai JSON terurai; keluaran non-JSON tersedia sebagai `widgetData.text`. Hanya gunakan perintah yang Anda percayai. Jaga keluaran tetap kecil dan cepat karena provider bukan host layanan umum.

Jika QML gagal dimuat, widget menampilkan kartu error. Perbaiki `Widget.qml` lalu gunakan **Hot Reload** di Widgets Manager. Reload memindai ulang folder widget; ini bukan pengawas filesystem otomatis.

## Berkontribusi Fitur Bawaan

Gunakan fitur yang sudah ada dengan alur data serupa sebagai template dan jaga setiap perubahan tetap di lapisannya:

1. Definisikan pengaturan persisten di `crates/protocol/src/config.rs`; tambahkan tipe snapshot atau perintah IPC yang tervalidasi dan serializable di `crates/protocol/src/ipc.rs` hanya bila perlu.
2. Implementasikan pengumpulan data dan aksi Windows di `crates/core/src/`. Jauhkan pekerjaan lambat atau blocking dari thread UI dan batasi retry, antrean, serta riwayat persisten.
3. Alirkan update dan perintah melalui loop IPC Core di `crates/core/src/lib.rs`. Tambahkan tes protocol/Core untuk default, input tidak valid, serialisasi, restart, dan perilaku gagal sesuai kebutuhan.
4. Tambahkan properti, signal, dan metode perintah Qt yang sesuai di `ui/src/ipc_client.hpp` dan `ui/src/ipc_client.cpp`. UI mendaftarkan client ini sebagai objek konteks QML `Core` di `ui/src/main.cpp`.
5. Bangun tampilan di `ui/qml/components/`, tambahkan resource QML atau shader baru ke `ui/CMakeLists.txt`, lalu pasang tampilan dari modul terkait seperti `ui/qml/modules/LeftPopoutWindow.qml` atau `ui/qml/Main.qml`.
6. Tambahkan kontrol pengguna mengikuti pola Settings/Widgets Manager yang ada, termasuk status loading, kosong, terputus, error, fokus keyboard, dan jendela kecil.
7. Tambahkan tes regresi terfokus di suite Rust, JavaScript, atau Qt yang ada. Jalankan pemeriksaan di bawah dan tinjau `git diff --check` sebelum mengirim.

Utamakan IPC JSON berbaris dan properti `Core` yang sudah ada daripada layanan kedua atau dependensi baru. Jangan menjalankan skrip packaging, installer, atau development-run di mesin dengan instalasi Celestia-X1 aktif tanpa memeriksa efek sampingnya lebih dulu; sebagian alur dapat menghentikan atau mengganti shell yang berjalan.

## Build dan Tes

Proyek menargetkan Windows x64. Build dari source memerlukan Rust, CMake, Ninja, Qt 6.9.3 untuk MinGW, dan toolchain MinGW 13.1 yang cocok. Sesuaikan path Qt dan compiler dengan mesin Anda; path di bawah adalah contoh dari workstation maintainer.

```powershell
cargo fmt --all -- --check
cargo test --workspace --locked -- --test-threads=1
node --test scripts/test-lyrics.cjs scripts/test-drawer-stability.cjs scripts/test-improvements.cjs scripts/test-surface-layout.cjs scripts/test-bar-layout.cjs scripts/test-widget-styles.cjs
cmake --build ui/build --parallel 4
cmake --build ui/tests/build --parallel 3
```

Suite Rust menyertakan tes yang menjalankan proses helper sementara, tetapi fixture-nya memakai path sementara. Suite fixture Qt dapat membuat jendela uji. Jangan menjalankan shell proyek atau installer terhadap instalasi pengguna aktif hanya untuk memvalidasi perubahan source.

## Peta Repositori

- `crates/protocol/`: tipe konfigurasi dan pesan IPC bersama.
- `crates/core/`: provider Windows, state shell, server IPC, dan logika fitur.
- `crates/installer/`, `crates/rescue/`, `crates/watchdog/`, `crates/launcher/`: entry point installer/pemulihan dan proses.
- `ui/src/`: client IPC Qt, integrasi permukaan Windows, dan startup aplikasi.
- `ui/qml/`: jendela shell, Settings, widget, dan komponen visual.
- `ui/shaders/` dan `ui/tests/`: rendering kustom dan fixture regresi native.
- `scripts/`: pemeriksaan source, tes, alur build dan packaging.
- `docs/agent-context/`: arsitektur, peta komponen, perintah build/tes, dan batasan yang diketahui.

## Lisensi dan Kredit

Celestia-X1 dilisensikan di bawah GPL-3.0-or-later. Lihat `LICENSE`. Komponen pihak ketiga mempertahankan lisensinya masing-masing.

- [Caelestia Shell](https://github.com/caelestia-dots/shell) menginspirasi desain dashboard dan frame. [YASB](https://github.com/amnweb/yasb) memberi acuan perilaku widget dan impor metadata Launchpad. Modul crypto mencantumkan widget YASB kustom sebagai titik awalnya.
- [Qt](https://www.qt.io/licensing/) menyediakan framework UI. Segoe Fluent Icons disediakan oleh Windows. Source tree ini tidak memuat font Windows maupun binary Qt.
- Dependensi Rust mencakup [windows-rs](https://github.com/microsoft/windows-rs) dan [win-nightlight-lib](https://crates.io/crates/win-nightlight-lib). Sebelum mendistribusikan binary, tinjau lisensi dependensi yang tepat, sertakan pemberitahuan yang berlaku, dan sediakan source terkait bila diwajibkan.
