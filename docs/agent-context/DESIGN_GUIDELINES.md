# Celestia-X1 | Pedoman UI dan rendering

Diperbarui 23 Desember 2026 untuk lyrics, background lokal dan opacity. Ukuran layout menggunakan piksel logis Qt atau DIP, kecuali bila disebut sebagai ukuran tekstur fisik. Bukti tes dan batas runtime ada di [CURRENT_STATE.md](CURRENT_STATE.md).

## Referensi visual

| Kebutuhan | Referensi utama |
| --- | --- |
| Kontur drawer yang melekat ke bar | Storage & Disks di [LeftPopoutWindow](../../ui/qml/modules/LeftPopoutWindow.qml) dan [shader frame](../../ui/shaders/caelestia_frame.frag). [DiskView](../../ui/qml/components/DiskView.qml) memiliki isi baris. |
| Warna, teks dan radius reusable | [Theme.qml](../../ui/qml/theme/Theme.qml), [StyledRect](../../ui/qml/components/StyledRect.qml) dan [Anim](../../ui/qml/components/Anim.qml). |
| Panel berdiri sendiri | [SettingsWindow](../../ui/qml/modules/SettingsWindow.qml) untuk window aplikasi dan [LaunchpadWindow](../../ui/qml/modules/LaunchpadWindow.qml) mode standalone untuk grid shortcut. |
| Kontrol dan overflow | [ControlCenterView](../../ui/qml/components/ControlCenterView.qml), [FluentSlider](../../ui/qml/components/FluentSlider.qml), [FluentScrollRail](../../ui/qml/components/FluentScrollRail.qml), [ScrollingTitle](../../ui/qml/components/ScrollingTitle.qml). |

## Warna dan tema

[Wallpaper theme](../../crates/core/src/wallpaper_theme.rs) mengambil sampel gambar 96x60, mengelompokkan hue dan membentuk palette HSL. Analisis zona wallpaper juga membantu penempatan jam. [ThemeConfig](../../crates/protocol/src/config.rs) memberi default `follow_wallpaper=true`, `dark_mode=true`, `accent_hex="#A8C7FA"`, `surface_opacity=0.92`. Wallpaper, mode dan fallback memengaruhi warna hasil akhir.

Gunakan properti singleton Theme yang mengacu ke warna bertipe pada [IpcClient](../../ui/src/ipc_client.hpp). Nilai awal [PaletteTokens](../../crates/protocol/src/ipc.rs) antara lain `#111318` untuk background, `#151821` untuk surface, `#202430` dan `#2C3242` untuk container, serta `#4C72B8` untuk primary. [applySnapshot](../../ui/src/ipc_client.cpp) memperbarui warna dari Core. Map awal di constructor dan getter warna bertipe memiliki beberapa nilai awal berbeda. Periksa state sesudah snapshot saat menilai tema.

- Pakai `Theme.surface`, `surfaceContainer`, `surfaceContainerHigh` untuk membedakan latar dari kartu. Padankan `accent` dengan `textOnAccent`. Gunakan `textPrimary` dan `textSecondary` untuk informasi utama dan penjelas. Hindari properti bernama `onSurface` atau `onPrimary` karena berbenturan dengan sintaks handler QML.
- `Theme.outline` dan `error` mengikuti palette. `success` memakai `#8CD9A5` saat gelap dan `#1B7A3E` saat terang. `warning` memakai `#FFD080` atau `#9A5B00`. Uji teks, disabled, hover dan fokus pada wallpaper terang serta gelap.
- `SetSurfaceOpacity` pada [Core](../../crates/core/src/lib.rs) membatasi input UI ke 0.35-1.0. [ScreenFrameWindow](../../ui/qml/modules/ScreenFrameWindow.qml) membentuk fill dari `Theme.surface` dan opacity, rim dari accent dengan alpha 0.28. Widget `glass` dan `solid_m3` memiliki aturan sendiri.

## Tipografi dan ukuran

- [FluentIcon](../../ui/qml/components/FluentIcon.qml) memakai `Segoe Fluent Icons` dan `font.pixelSize`. [WeatherIcon](../../ui/qml/components/WeatherIcon.qml) dan [MediaGlyph](../../ui/qml/components/MediaGlyph.qml) menggambar Canvas. Ikon aplikasi mengikuti `image://appicon/`. Untuk teks biasa ikuti font dan bobot komponen setempat. Tidak ada satu ukuran font global di Theme.
- Contoh host popout menggunakan margin 14, spacing kolom 10, spacing header 8 dan judul 13 bold. Pertahankan ruang untuk aksesori baterai dan elide judul saat menyempit. Shell Menu berukuran nominal 280x294. Storage memakai lebar 344 dan tinggi `clamp(66*n + 86, 220, 460)`.
- [LeftBarWindow](../../ui/qml/modules/LeftBarWindow.qml) berorientasi mengikuti `bar.position`. Default lebar 52, rentang perubahan UI 40-72 dan skala font/ikon 0.8-1.4. Uji perubahan digit jam, traffic dan harga pada bar horizontal agar anchor tetangga tetap stabil. Jam memakai `widgets.time_format_12h`. Uji tengah malam, tengah hari dan AM/PM.
- [LyricsConfig](../../crates/protocol/src/config.rs) menggunakan Segoe UI untuk teks default, font per aksara, ukuran pill 14, teks 13, aktif 16, weight 600 dan line spacing 12. Pastikan fallback font dan wrap pada CJK serta Latin. [TopLyricsWindow](../../ui/qml/modules/TopLyricsWindow.qml) mengukur teks saat transisi. Periksa baris panjang yang keluar dan masuk.
- [DesktopWidgetWindow](../../ui/qml/modules/DesktopWidgetWindow.qml) membatasi scale 0.70-1.75. Default `widgets.snap_grid=16`, durasi auto-place 480 ms, easing `out_cubic`, sensitivitas 24. Settings berukuran awal 960x670. Uji drag, resize, maximize dan restore. Pertahankan ukuran target panel saat mengubah radius.

## Permukaan dan bayangan

1. [Main](../../ui/qml/Main.qml) menghubungkan geometri dari window konten ke `ScreenFrameWindow`. `Theme.radiusSmall/Medium/Large` bernilai 10/16/22. Binding Main menetapkan 22 untuk Search dan Launchpad, 20 untuk OSD, popout dan notifikasi, 22 atau 8 untuk dashboard sesuai ekspansi. `border.inner_radius` default 18 dan `border.thickness` default 8. Pembulatan ujung bar dikontrol terpisah oleh `presentation.edge_rounding` dan `edge_radius` di luar mode `full`.
2. [SurfaceLayout.js](../../ui/qml/components/SurfaceLayout.js) menentukan `drawerEdge`, `insets`, `edgeRect`, `anchor`, `avoid` dan `cornerRadii`. Radius tiap sudut dibatasi setengah dimensi terkecil saat itu. Urutan vektor adalah kiri atas, kanan atas, kanan bawah, kiri bawah. Kontak dengan tetangga memakai toleransi 1 DIP; attached panel memakai `contactTolerance` 8 DIP untuk sisi frame. Konten dan backdrop harus memakai rect/radii aktual yang sama.
3. [Shader frame](../../ui/shaders/caelestia_frame.frag) menerima `barMeta` dalam urutan bar, dashboard, Launchpad, Launcher. `mergeSurface` memilih satu sisi untuk panel yang melekat atau bentuk floating bila terpisah. Pertahankan sumbu lebar dan tinggi pada sisi vertikal. `mergeFromEdge` memakai toleransi kontak 1 untuk jalur tersebut dan 8 untuk popout Storage, dashboard dan OSD. Ujung bar menggunakan `edgeCurve` dan `min`. Smooth union berulang pada kontur yang sama dapat menimbulkan tonjolan.
4. [RoundedSurface](../../ui/qml/components/RoundedSurface.qml) mewarisi `StyledRect` dan memproses isi layer melalui [surface_mask.frag](../../ui/shaders/surface_mask.frag). `clip: true` saja memotong persegi panjang. Fill opt-in memakai `fillColor`, `fillOrigin` dan `fillOccluders` melalui [surface_fill.frag](../../ui/shaders/surface_fill.frag), di belakang konten (`z: -1`). [surface_sdf.glsl](../../ui/shaders/surface_sdf.glsl) menyediakan jarak sudut dan coverage AA yang dipakai bersama.
5. [RoundedImage](../../ui/qml/components/RoundedImage.qml) memakai [rounded_image.frag](../../ui/shaders/rounded_image.frag) untuk artwork. Settings memakai shader ini juga pada layer jendelanya. [Wallpaper](../../ui/shaders/wallpaper_transition.frag) mempunyai pipeline sendiri. Perubahan shader harus mempertahankan nama uniform, tipe, urutan dan URL QSB pada [CMake](../../ui/CMakeLists.txt).

Window shell transparan menggunakan konfigurasi [WinSurfaceHelper](../../ui/src/win_surface.cpp) untuk mengatur dekorasi DWM. Kontur frame memiliki rim berbasis jarak hingga 1.35 DIP. Bila muncul halo, bandingkan alpha backdrop, mask konten dan capture desktop sebelum menambahkan shadow atau mengubah style native. Hasil compositing DWM lintas mesin belum terverifikasi penuh.

### Kepemilikan fill dan opacity

- Dashboard, shared popout, Search, Launchpad mode drawer, OSD dan notification popup menggambar body fill di HWND kontennya sendiri. `ScreenFrameWindow` menyumbang residual liquid shoulders, bukan body kedua di bawah kartu. Menyembunyikan frame tidak boleh menghilangkan fill kartu.
- `Main.backgroundOccluders(role)` mengikuti urutan native dari depan ke belakang: notification, launchpad, launcher, drawer, popout, osd. Fill bawah dikompensasi terhadap kartu di atasnya; dua/tiga kartu alpha 0.5 tidak boleh menumpuk menjadi 0.75 atau lebih. Jangan kompensasikan opacity teks/controls.
- Pisahkan fill dari animasi fade konten. Launchpad drawer memakai radius dasar 0 agar mask per-corner menjadi satu-satunya pemilik bentuk luar; styling standalone tetap terpisah.
- Qt mengirim color uniform premultiplied. Shader fill mengoreksi RGB dengan `alpha / max(fillColor.a, 0.0001)`; frame melakukan unpremultiply sebelum pencampuran fill/rim dan premultiply sekali pada output. Mengalikan RGB uniform dengan alpha sekali lagi membuat drawer terlalu gelap.
- Pertahankan WinEvent reorder hook lintas proses dan coalesced layer repair pada `WinSurface`. Fill lokal tidak menggantikan perbaikan native layering untuk liquid connection.

### Lyrics dan jeda

Blank cue adalah state timeline yang valid, bukan tanda lyrics tidak tersedia. Compact pill tetap terlihat kosong; status note hanya saat `!Core.lyricsHasLyrics`. Panel panjang memilih dan menggulir blank row, termasuk backward seek, tanpa highlight teks kosong. Parser menyisipkan blank row hanya dari `end_ms` nyata ke cue berikutnya, bukan durasi fallback, overlap, atau jeda antar kata.

Pertahankan backing selama playback dengan lyrics dan penempatan monitor eksplisit; jangan resize/remask setiap frame. Dodge memakai obstacle drawer/popout/Search/Launchpad/notifikasi/preview, full OSD footprint selama reveal/close dan rect tooltip yang sudah resolved. Hindari feedback loop geometry dan polling baru.

## Interaksi dan gerakan

| Komponen | Pola source |
| --- | --- |
| Anim dan StyledRect | `NumberAnimation` 280 ms OutExpo sebagai default gerak. `ColorAnimation` 220 ms OutCubic untuk perubahan warna. |
| Hover dan aktif | Search dan Launchpad pada bar mengubah glyph dari `textSecondary` ke `textOnAccent` saat hover. Pertahankan indikator aplikasi aktif dan ring navigasi keyboard secara terpisah dari hover. |
| Slider | Track dan thumb mengikuti satu `displayRatio`, transisi 70 ms OutQuad dan timer 600 ms untuk jeda sinkronisasi. Periksa drag dan roda mouse. |
| Drawer | Reveal Search dan Launchpad 260 ms. Pada drawer kiri/kanan ubah kedalaman horizontal, pada atas/bawah kedalaman vertikal. Pertahankan editor, dialog dan fokus saat pointer berpindah. |
| [Popup](../../ui/qml/modules/TopRightNotifWindow.qml) | Masuk 280 ms atau 420 ms untuk bounce, keluar 180 ms, jeda antrean 260 ms. Uji perubahan tinggi saat exit. |
| Judul media | Animasi saat teks melampaui ruang. Default `scroll-hold`, speed 35 dan hold 2500 ms. Periksa reset saat judul, ukuran font, lebar atau visibility berubah. |

## DPI dan responsivitas

Gunakan `monitorMetrics` untuk batas native. Gabungkan inset frame dan work area dengan nilai maksimum per sisi pada jalur yang sudah memakainya agar AppBar tidak dihitung dua kali. `drawerEdge` menghindari sisi bar yang sama. `top_left` mengikuti sisi dashboard yang tegak lurus, `left_only` hanya menyisakan bar. `avoid` memprioritaskan overlap kecil dan jarak dari anchor. Ruang yang penuh dapat menyisakan overlap.

Jaga `textureBounds` sesuai target panel penuh saat reveal. `layer.textureSize` eksplisit membutuhkan `ceil(textureBounds * Screen.devicePixelRatio)` dengan minimum satu piksel tiap sumbu. Periksa scale pecahan, layar berdimensi ganjil dan perubahan monitor saat panel terbuka. Uji pada beberapa skala DPI dan pisahkan ukuran tekstur, kualitas alpha serta waktu frame dalam laporan.

Untuk perubahan fill, periksa RGB **dan** alpha notification/drawer/frame pada palet terang/gelap serta opacity 0, 0.25, 0.52, 0.75 dan 1 di fixture. Uji overlap, frame tersembunyi, empat sisi, pembalikan animasi dan recreated HWNDs. Fixture sintetis tidak membuktikan mixed-DPI fisik, frame pertama DWM atau kelancaran shell aktif.
