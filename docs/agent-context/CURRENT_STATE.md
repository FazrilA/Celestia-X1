# Celestia-X1 | Status dan bukti

## 2 Januari 2027 — Urutan preview Running Apps dan Refresh Launcher manual

- Pengguna meminta baris jendela dalam popup preview Running Apps bisa diurutkan dengan drag, lalu menambahkan permintaan tombol Refresh Launcher untuk aplikasi terpasang baru yang juga belum terlihat pada Quick Pick Installed Apps Launchpad. Source baseline awal saat tugas ini adalah commit a738938. Tidak mengubah installer.
- TaskbarPeekWindow.qml kini memakai ambang drag, penanda drop, scroll otomatis hanya selama gesture, pembatalan/drop luar tanpa aktivasi dan penyimpanan urutan selama sesi UI. Urutan memakai HWND/PID/process_created/path dan dibersihkan dari snapshot runningWindows. Pilihan preview dan offset scroll dipertahankan saat reorder. Penggantian array ditunda dengan Qt.callLater sampai event release delegate selesai. Klik biasa serta close tetap memakai target benar. Alt+Up/Down mendukung reorder keyboard dengan fokus berpindah bersama baris. Urutan tidak dipersistenkan lintas restart.
- BottomLauncherWindow.qml menambahkan Refresh apps dengan busy/error inline, fokus keyboard dan tooltip. RefreshApps/AppIndexStatus ditambahkan pada protocol dan IPC. AppIndexer menjalankan satu worker COM hanya ketika diklik, membaca ulang shortcut Start Menu dan AppsFolder packaged, lalu mengganti inventory pada loop Core sambil mempertahankan ranking serta worker Everything. Query aplikasi terbaru dijalankan ulang, sehingga Core.launcherResults juga memperbarui Quick Pick. Tidak ada timer/polling scan baru. Duplikat request, failure, retry, disconnect dan queued status sesudah stop ditangani. Aplikasi tanpa shortcut/registrasi tetap memerlukan Add manual.
- Core Release dan UI Release dibangun incremental. Core lulus 118 tes dengan enam ignored dan satu filter supervisor::tests::launcher_child_survives_ui_job_close karena penolakan Explorer yang sudah dikenal. Protocol lulus 18, suite IPC lulus 13 hasil termasuk init/cleanup dan enam suite JavaScript lulus 83. Tujuh skenario UI termasuk drag/sort Launchpad dan Loader Settings lulus pada QT_SCALE_FACTOR 1/1.25/1.5, sembilan hasil per skala termasuk init/cleanup. Review qt-qml-review pada diff dan qmllint memakai qmldir build melaporkan nol finding. Warning linker Rust corrupt .drectve tetap muncul.
- Portable E:/Dev/Celestia-X1-running-apps-refresh-test berisi 151 file baseline release/2027-01-01-program-files dengan Core/UI diganti dan hash diverifikasi. Patch E:/Dev/Celestia-X1-running-apps-refresh-patch hanya berisi dua DLL yang perlu dipakai bersama untuk pesan IPC baru. Laporan, README dan checksum berada di E:/Dev/Celestia-X1-running-apps-refresh-review. Tidak memasang/menjalankan/menghentikan shell pengguna atau mengubah instalasi aktif, konfigurasi, taskbar, registry, layanan dan task terjadwal. Instalasi software nyata lalu Refresh, thumbnail DWM nyata dan mouse fisik belum diuji.

## 1 Januari 2027 — Repackage installer dengan default Program Files

- Pengguna meminta folder default instalasi baru menjadi C:/Program Files/Celestia-X1 dan perbaikan tampilan prefix internal Windows, lalu meminta installer dibangun ulang. default_install_dir sekarang mengikuti ProgramW6432, ProgramFiles dan fallback C:/Program Files. preferred_install_dir mempertahankan target manifest lama yang valid untuk GUI, CLI install tanpa --dir dan prompt interaktif. Instalasi pengguna saat ini tetap memakai E:/Apps/Celestia-X1 untuk update. shell_path_text dipakai pada field folder dan log tanpa mengubah PathBuf canonical internal.
- Operasi Program Files didelegasikan sebelum mutex operasi dan persiapan target kepada worker elevated terautentikasi. Worker memverifikasi SID, sesi, identitas executable parent dan PID server pipe log. Handle parent ditahan untuk mencegah PID reuse. Kredensial administrator akun Windows berbeda ditolak sebelum mutasi agar HKCU/config/startup/data tidak berganti pemilik. Worker transaksi menunggu selesai tanpa forced timeout pendek dan dapat menyelesaikan rollback saat log controller terputus. Helper pendek mempertahankan perilaku sebelumnya. Uninstall memeriksa ulang manifest setelah acquire mutex. Cleanup tertunda menunggu worker dan GUI asli keluar dengan verifikasi identitas serta creation time.
- Source terkait berada di crates/installer/src/main.rs, gui.rs, protected_operation.rs, operation_log.rs, elevated_log.rs dan cleanup.rs. Suite installer lulus 54/54, termasuk path GUI Unicode/UNC, retensi direktori update, owner/pipe authentication, full transaction wait dan cleanup dua pemegang executable. Build Release incremental dengan --locked berhasil. Warning linker test corrupt .drectve lama tetap ada.
- Paket terbaru terpisah berada di release/2027-01-01-program-files/Celestia-X1-Setup-v0.5.0-Windows-x64.exe, 38765056 byte, SHA256 DD7646AA32A7BD84BA184D8ABD9EA7D79FE334AA18763A9F0C0735512C46F637. ZIP 38614168 byte memakai SHA256 0E42E484FFA706D5F4FC44CDC5EB2B64AA6D68757D25D577367E669169FB509F. Native setup 914944 byte memakai SHA256 ACCE2543DBCF312BD882FA35ADC9FC0760780BAC50D8F3CC3F4EE802F8680DCA. Semua 152 file bundle lain identik dengan baseline release/2027-01-01, termasuk Core/UI/launcher/rescue terbaru. Nomor versi tetap 0.5.0.
- Verifikasi paket final lulus tujuh operasi CLI sandbox, pemeriksaan payload/rollback manifest/config sentinel, 10 pemeriksaan bootstrap dan tujuh integrasi fixture. Seluruh 156 entry ZIP sesuai staging, kedua setup sesuai output Release, embedded ZIP identik dengan ZIP distribusi dan native/SFX memakai GUI subsystem. Laporan ada di validation. Dua kegagalan harness awal disebabkan persiapan sentinel serta assertion label log dan telah diperbaiki sebelum pengulangan penuh yang lulus.
- Tidak memasang paket atau mengubah instalasi/config aktif, menghentikan shell/installer lama pengguna, taskbar, registry, layanan atau task terjadwal. Artefak release lama dipertahankan. Scratch baru dibersihkan setelah verifikasi. UAC nyata, penulisan Program Files dan GUI interaktif paket ini belum diuji. Akun administrator berbeda belum didukung dan setup unsigned dapat memicu SmartScreen.

## 1 Januari 2027 — Release final dan pembersihan artefak uji

- Pengguna mengonfirmasi patch native-snap memperbaiki Snap Assist/maximize, lalu meminta build release dan menghapus portable/test/patch lama. Tidak ada perubahan source fitur pada tahap packaging ini. Core, UI, launcher, installer dan rescue dibangun ulang langsung dalam Release tanpa scripts/build.ps1 atau scripts/package-release.ps1. Metadata versi tetap 0.5.0. Paket bertanggal berada di release/2027-01-01.
- Installer final release/2027-01-01/Celestia-X1-Setup-v0.5.0-Windows-x64.exe berukuran 38749696 byte dan SHA256 96B2DF45A12C766E678C5765B374FFF3B1717972EA752E429F2640488B4AD155. ZIP Celestia-X1-v0.5.0-Windows-x64.zip berukuran 38598381 byte dan SHA256 21C26E7AB1A62CD3C17440BB5B4790A00AED6AFA00A819D9DF1D81F23B1BCE13. Bundle terurai tetap tersedia sebagai baseline pengembangan berikutnya di release/2027-01-01/Celestia-X1-v0.5.0-Windows-x64/bundle. Ada 153 file bundle dan 156 file arsip, termasuk LICENSE serta petunjuk install.
- Hash Core Release baru adalah 8A5E4B8E4913780FDDA566572B89DB017FF6C74DB9C079D8DA5323675771FF80, UI 63451B02A1FACC72B700E665466DDC8FD404E5216CEC28BBB1E05D08B7C73D96, launcher 270E109B814A23E7A0CEE82F52D3EEE72C2825D701E62266FD5572845529C79C. Build Cargo gabungan menyatukan fitur dependency Windows antarkomponen sehingga hash biner berbeda dari patch Core-only sebelumnya. Source fix yang dikonfirmasi tetap dipertahankan. Kelima biner paket cocok dengan output build baru dan 148 file runtime lain cocok dengan baseline. ZIP embedded installer identik dengan ZIP distribusi.
- Verifikasi ulang lulus 117 tes Core, 46 tes installer, 10 unit bootstrap, tujuh integrasi bootstrap, tujuh operasi CLI sandbox paket final dan dua smoke GUI produksi pada desktop privat. Lima regresi Qt memakai DLL UI baru lulus, total tujuh termasuk init/cleanup, dan enam suite JavaScript lulus 83 tes. Enam probe Core diabaikan dan satu integrasi Explorer yang sebelumnya mendapat 0x80070005 tetap difilter. Warning linker lama corrupt .drectve masih muncul. Bukti ringkas ada di release/2027-01-01/validation dan RELEASE-NOTES.md.
- Sebanyak 41 direktori artefak generated Celestia-X1 di E:/Dev dihapus setelah verifikasi release. Total 2314 file, 1927280852 byte atau sekitar 1,79 GiB. Tidak ada reparse point, .git, konfigurasi pengguna, runtime lease atau database usage di target cleanup. Pemeriksaan proses sebelum penghapusan tidak menemukan Celestia atau probe GUI yang masih berjalan. Daftar target dan hasil tersimpan di validation/cleanup-inventory.json dan cleanup-results.json. Semua tautan E:/Dev/Celestia-X1-* pada catatan historis kini mengarah ke artefak yang telah dibersihkan. Gunakan bundle release bertanggal sebagai baseline baru.
- Source repository, target/, build UI/fixture, toolchain, instalasi aktif serta config/data pengguna tidak dihapus. Tidak memasang release ke instalasi aktif, meluncurkan/menghentikan shell pengguna, atau mengubah taskbar/registry/layanan/task terjadwal sebagai pengujian. UAC nyata dan logoff tidak diperiksa ulang. Installer unsigned dapat memicu SmartScreen. Durasi pemulihan native taskbar saat Explorer lambat tetap menjadi batas yang diketahui.

## 1 Januari 2027 — Cadangan taskbar native pada Snap Assist Mode 2

- Pengguna menguji portable snap-workarea-test dan melaporkan Snap masih menyisakan ruang bawah. Dua diagnosis aktif telah diizinkan secara eksplisit dan selesai pada sesi sebelumnya. Reapply SPI_SETWORKAREA dengan ukuran yang sama berhasil tetapi window Snap tetap sampai y=1152. ABM_QUERYPOS menyetujui bar kiri [0,0,52,1152] meski rcWork sudah [52,0,1920,1200]. Auto-hide sementara mengubah hasil QUERYPOS menjadi [0,0,52,1200]. Status AppBar awal dan akhir sama-sama 0. Panggilan apply/restore diagnostik memerlukan 223/584 ms. Jangan mengulang tes mutasi tersebut tanpa izin baru. Laporannya ada di E:/Dev/Celestia-X1-snap-workarea-review/taskbar-reservation-result.json.
- Watchdog terpadu sekarang menerapkan original_state | ABS_AUTOHIDE sebelum READY, lalu mengembalikan status asli pada release atau kematian parent. Ini melepaskan cadangan AppBar Explorer yang tidak berubah lewat hide/SPI saja. Verifikasi GETSTATE membandingkan bit AUTOHIDE dan memvalidasi Explorer serta GETTASKBARPOS agar state 0 tidak tertukar dengan shell yang tidak tersedia. Fallback SPI yang sudah dibatasi tiga retry tetap dipertahankan. Tidak menambah timer, dependency, perubahan UI atau launcher.
- Parent menunggu keeper selesai sebelum melepas lease dan restart. Tidak membunuh keeper yang masih dapat memulihkan status. Kedua event wajib dibuka sebelum mutasi. Readiness/wait gagal tidak dianggap sebagai release normal. Parent mempertahankan handle bila sinyal release gagal dan menjaga named event tetap hidup hingga child selesai, termasuk child terlambat setelah arm timeout. Kegagalan pre-spawn membersihkan lease milik percobaan itu, sementara lease pemulihan lama tetap dilindungi. ACK WM_ENDSESSION kini sesudah upaya restore dan cleanup, termasuk drain notification worker serta close handle ketika restore gagal.
- Suite Core lulus 117, enam ignored dan satu filtered. Tes supervisor::tests::launcher_child_survives_ui_job_close tetap dikecualikan karena ShellWindows Explorer ditolak 0x80070005 pada tes sandbox sebelumnya. Sembilan regresi taskbar lulus dan diulang tiga kali. Enam tes watchdog mencakup flag awal, parent mati, release, apply/restore gagal, readiness/wait gagal dan Explorer tidak tersedia. Child-process regression hanya menjalankan test binary dan event privat. Enam suite JavaScript lulus 83/83. Rustfmt file terkait dan git diff --check lulus. Review source independen tidak menemukan blocker tambahan.
- Build release Core langsung dengan --locked berhasil, warning linker corrupt .drectve tetap ada. Portable E:/Dev/Celestia-X1-native-snap-test berisi 151 file yang diverifikasi terhadap transparent-bar-test dan hanya Core diganti. Patch kecil E:/Dev/Celestia-X1-native-snap-patch hanya berisi celestia_core.dll berukuran 5735936 byte, SHA256 26E9C2106773CA9B18D341A7D26D0A1F0217615473199D77173EAAADA2F6001C. UI/launcher tetap 274A84272A045699BF1F2B057EF2E33612B0E70EEBE48ADAF8203E98CBF75C11 dan 8CD10B8BBEEF01A1B9CD1B3F0730B9714A2345464D911AD03A61780C53E3B13A. Tidak membuat installer. README, checksum dan log tes ada di E:/Dev/Celestia-X1-native-snap-review.
- Tidak menjalankan atau menghentikan shell pengguna, menimpa instalasi/config, mengubah registry/layanan atau mengulang mutasi taskbar aktif pada kelanjutan ini. Snap nyata, logoff, DPI/monitor dan latensi input build baru belum terverifikasi. Perubahan auto-hide native dapat menambah durasi transisi. Dua detik pada disable adalah ambang warning, setelah itu tetap menunggu keeper agar tidak terjadi race restart. Lease dipertahankan jika restore gagal dan restart otomatis dibatalkan. Forced termination yang sekaligus mematikan Core serta keeper dapat memerlukan Emergency Rescue. Legacy celestia-watchdog.exe terpisah tidak dibangun ulang, paket menggunakan jalur unified --watchdog.

## 1 Januari 2027 — Snap Assist dan maximize menyisakan strip bawah

- Pengguna telah berhasil memasang cosmic-polished-installer ke E:/Apps/Celestia-X1 dan mengonfirmasi tidak ada error. Log pengguna menunjukkan satu sisa proses target dihentikan terarah dan helper keyboard/usage terdaftar. Konfirmasi ini tidak mencakup uninstall dan seluruh kemungkinan UAC.
- Pemeriksaan read-only pada gejala Snap menemukan rcWork primary sudah [52,0,1920,1200] dan monitor tambahan [1920,0,3840,1080]. Ada dua cacat terpisah di taskbar.rs. Fan-out lama melewatkan observer hidden dan window nonmaximized. Selain itu, SendNotifyMessageW untuk WM_SETTINGCHANGE ditolak Windows dengan HRESULT 0x80070487 meski LPARAM nol, sehingga notifikasi lama gagal diam-diam. Tray yang diparkir juga kehilangan referensi posisi asli untuk perbaikan work area berikutnya.
- Perbaikan Core mengambil snapshot seluruh top-level HWND dari desktop thread asal, lalu mengirim WM_SETTINGCHANGE dengan SendMessageTimeoutW pada worker. Tiap HWND tetap dicoba, anggaran nominal 500 ms dibagi ke receiver tersisa dengan timeout 1–100 ms. Tidak ada pengiriman sinkron pada loop input Core, timer baru, perubahan AppBar UI atau penghapusan cache AppBar. Worker selesai sebelum normal exit/restart dan sebelum watchdog recovery keluar. Anggaran nominal dapat terlewati karena jumlah HWND dan overhead.
- tray_geometry membaca saved original RECT ketika tray diparkir dan memakai MonitorFromRect. Caller park/restore produksi memakai physical_pixels agar koordinat tersimpan konsisten pada DPI berbeda. Batas tiga retry work area, perlindungan strip Explorer yang diketahui dan pemulihan area lain tetap dipertahankan.
- Enam tes taskbar lulus dan diulang delapan kali. Fixture private desktop mencakup observer hidden/nonmaximized, enam receiver tidak pumping diikuti satu observer sehat, posisi tray asli, ketiadaan location event berulang, caller nonblocking dan drain sebelum shutdown. Tes tidak memanggil SPI_SETWORKAREA pada desktop aktif. Suite Core final lulus 108, enam ignored dan satu filtered. Tes launcher_child_survives_ui_job_close gagal saat suite awal karena ShellWindows Explorer menolak akses 0x80070005 di lingkungan pengujian, lalu dikecualikan secara eksplisit.
- Enam suite JavaScript lulus 83/83. Dua regresi Qt geometry yang tidak berubah lulus, total empat termasuk init/cleanup, dalam qt-bar-geometry.txt. rustfmt taskbar.rs dan git diff --check lulus. cargo fmt --all -- --check masih menemukan formatting lama di beberapa file di luar scope dan tidak diubah massal. Tidak ada C++/QML yang diedit pada task ini.
- Laporan tes tersimpan di E:/Dev/Celestia-X1-snap-workarea-review. Instalasi aktif, konfigurasi, taskbar desktop pengguna dan proses shell tidak diubah. Konfirmasi Snap/maximize nyata, pergantian mode dan monitor/DPI aktif masih diperlukan.
- Build release Core incremental berhasil dengan warning linker lama corrupt .drectve. Patch kecil E:/Dev/Celestia-X1-snap-workarea-patch hanya berisi celestia_core.dll, SHA256 53F35F847D8CA9B7DDBFC9BBF218972AB42E123A0C345D4A29275C057043D091. Portable E:/Dev/Celestia-X1-snap-workarea-test berisi 151 file baseline transparent-bar-test yang diverifikasi hash dan hanya Core diganti. UI tetap 274A84272A045699BF1F2B057EF2E33612B0E70EEBE48ADAF8203E98CBF75C11. README-TEST.md dan SHA256SUMS.txt ada di direktori laporan. Tidak membuat installer baru.

## 1 Januari 2027 — Polish alignment dan fokus installer

- Permintaan pengguna dibatasi pada alignment baris status, badge X1 dan penghilangan outline titik putih pada semua kontrol klik. Menggunakan playbook polish dan craft-floor Impeccable dalam mode Operate, mempertahankan identitas Cosmic Indigo dan perilaku installer sebelumnya. Launcher context yang sudah gagal pada sesi sebelumnya tidak dicoba ulang.
- Label Status dan nilai readonly EDIT kini mempunyai area vertikal yang sama. Formatting rectangle EDIT dipusatkan menurut tinggi teks aktual untuk status satu baris, sementara pesan panjang tetap memakai seluruh tinggi. Ikon Fluent diberi koreksi optik yang diverifikasi melalui pixel bounds capture pada 96/120/144 DPI.
- Badge X1 dipusatkan menurut visible ink glyph Windows yang aktual, dengan fallback centering standar jika metrik font tidak tersedia. Tes memeriksa deviasi pusat maksimal satu device pixel pada 96/120/144/192 DPI.
- DrawFocusRect dihapus dari renderer tombol bersama. Mouse focus tidak menambah outline, sedangkan fokus keyboard menggunakan ring solid lavender membulat. Tombol utama memakai pemisah gelap agar ring tetap kontras terhadap gradasi. Native tab stop, checkbox Space, pressed state, capture dan accessibility dipertahankan.
- Suite Rust installer lulus 46/46, termasuk tes solid focus untuk semua delapan kontrol pada 96/120/144/192 DPI dan validasi format status pendek/panjang. Capture fixture tersedia di E:/Dev/Celestia-X1-cosmic-polish-review. Backend shutdown, rollback, CLI dan data pengguna tidak diubah oleh patch polish ini.
- Build uji terbaru tersedia di E:/Dev/Celestia-X1-cosmic-polished-installer/Celestia-X1-Cosmic-Setup-test.exe, SHA256 1C995608AE1739D9696E2351CE854D456EC04DC4F16F05F05AABA3BFA014ACC1. Native setup SHA256 CC2F142019F1839DEFF61FEB54086F8F1CC1AA4479BD225F3E1900136A662C18. Folder cosmic-polish-test adalah artefak intermediate sebelum peningkatan kontras fokus primary, jangan gunakan sebagai hasil akhir. Payload Core/UI tetap baseline pengujian terakhir. Tidak menjalankan atau menghentikan shell pengguna, memasang update, atau mengubah konfigurasi aktif.
- Paket akhir juga lulus dua pemeriksaan GUI produksi pada desktop terisolasi, tujuh operasi CLI sandbox dan verifikasi 157 checksum. Bukti ada pada production-gui-checks-final.txt dan subdirektori final-package di folder laporan polish. UAC nyata serta input keyboard fisik tetap belum diperiksa ulang.

## 1 Januari 2027 — Installer Cosmic Indigo dan persiapan update terarah

- Installer native GDI memakai Cosmic Indigo, Lavender dan Stellar Blue dengan logo yang tersedia, kartu direktori, status tekstual, tombol bergradasi dan indikator fokus. Log diawali tertutup, otomatis terbuka saat operasi dimulai, tetap menghormati penutupan manual sampai terjadi error, memiliki timestamp, buffer 256 KB, Copy Log dan scroll yang mempertahankan posisi baca. Progres indeterminate mengikuti aktivitas backend dan menjadi selesai setelah operasi berhasil.
- Pekerjaan berjalan pada worker. Kontrol yang dapat berbenturan dikunci saat sibuk dan upaya menutup jendela mendapat penjelasan. Update GUI membaca direktori instalasi dari manifest valid dan pilihan startup dari Run entry aktual. Path canonical tetap dipakai untuk identitas filesystem, sedangkan shortcut, Run, Installed Apps dan Task Scheduler menerima path konvensional Windows.
- Executable native dan bootstrap C# memakai subsystem GUI. Proses anak menggunakan CREATE_NO_WINDOW dan CLI eksplisit mempertahankan stdout, stderr UTF-8 serta exit code. Diagnostik helper elevated diteruskan melalui pipe lokal yang memverifikasi PID child. Tidak ada perubahan kebijakan UAC.
- Jalur install/update/uninstall bersama mencari proses sesuai executable di direktori target, SID dan sesi pengguna, meminta QuitShell hanya kepada server pipe yang cocok, menunggu dengan timeout, lalu menghentikan sisa proses target melalui handle terverifikasi. Guard instance menahan restart selama penggantian file. Copy Celestia lain dan aplikasi yang diluncurkan shell tidak diikutkan. Pemulihan desktop mengikuti runtime lease dan kepemilikan target.
- Rollback memulihkan file lama, shortcut, manifest dan nilai registry yang ditulis. Uninstall memvalidasi batas manifest, menerima entry lama yang filenya sudah hilang, mempertahankan file tambahan pengguna dan tidak menghapus direktori nonkosong secara rekursif. Cleanup executable uninstall ditunda sampai jendela setup ditutup, memakai fingerprint file dan identitas proses. Helper cleanup beserta log diagnosis dapat tertinggal di direktori Temp.
- Verifikasi akhir lulus 45/45 tes Rust installer, 10 pemeriksaan unit bootstrap, 7 integrasi bootstrap, 7 operasi CLI dengan paket final, dan dua pemeriksaan GUI produksi tanpa argumen pada desktop terisolasi. CLI mencakup install, update, rollback, uninstall keep-config dan payload invalid dengan exit code yang sesuai. GUI native dan standalone diuji startup, log collapsed, Show/Hide, close normal dan pemantauan console. Capture GDI tersedia untuk ready, working, completed dan failed pada 96/120/144 DPI. cargo fmt dan git diff --check lulus. Warning linker corrupt .drectve tetap muncul pada build test.
- Build release langsung installer dan rescue berhasil. Paket terpisah berada di E:/Dev/Celestia-X1-cosmic-installer-test/Celestia-X1-Cosmic-Setup-test.exe, sekitar 36,94 MiB, SHA256 AFAECFB524A92A77A535638712204EB7E281D3BDAC2F2FCCED78E0671E12685B. ZIP dan SHA256SUMS.txt ada di direktori yang sama. Native setup SHA256 D7C9537372D6175DE85CB8DF9C8A0E0192DB75B372BA3E616DBD36A5F446B4B3.
- Payload menggunakan 151 file baseline E:/Dev/Celestia-X1-transparent-bar-test yang diverifikasi hash, ditambah native setup dan rescue baru. Core dan UI tetap memakai hash 22E2DE3E69E5490054213E9B7A4FF85FFA76976D98195B5FBFCD1A04B5C2CB2E dan 274A84272A045699BF1F2B057EF2E33612B0E70EEBE48ADAF8203E98CBF75C11. Tidak ada shell pengguna yang dijalankan, dihentikan atau dipasang ulang.
- Laporan dan fixture ada di E:/Dev/Celestia-X1-cosmic-installer-review. UAC nyata, penghentian helper elevated dan pemulihan desktop pada instalasi aktif, clipboard pengguna, keyboard fisik, serta perpindahan DPI antarmonitor belum diuji langsung. Sampel pemeriksaan console tidak membuktikan setiap jalur di semua sistem, meski kedua PE subsystem dan peluncuran proses anak sudah diperiksa. Setup unsigned masih dapat memicu SmartScreen. Penggantian setup yang sedang dijalankan dari target dengan source berbeda ditolak sebelum perubahan, sehingga update memakai paket unduhan di luar target.

## 1 Januari 2027 — Workspace di balik bar transparan dan scroll Running Apps

- Slide custom menggunakan gambar desktop sementara. Area primary sekarang mencakup seluruh frame, termasuk latar di balik bar pada opacity rendah. Shader frame dan kontrol bar tetap berada di atas slide. Saat capture primary, HWND shell yang terdaftar pada frame tersebut dikecualikan sementara dan dipulihkan melalui scope guard, termasuk saat capture gagal.
- Monitor tambahan tetap hanya mengambil gambar outgoing lalu menggesernya di atas desktop live. Jangan menambah capture incoming atau exclusion pada overlay secondary yang terlihat. Jalur tersebut sebelumnya menyebabkan flicker Sunshine/Moonlight dan perbaikannya sudah dikonfirmasi pengguna.
- Running Apps memiliki reproduksi Qt dengan originY=102 tetapi contentY=0 setelah perubahan model dan scroll, sehingga indexAt menghasilkan -1. Wheel handler sekarang clamp terhadap originX/originY untuk kedua orientasi. Pembaruan model berikutnya sebelumnya dapat mengisi kembali area kosong tersebut. Gejala intermittent lain belum dipastikan memiliki penyebab sama.
- Build UI incremental berhasil. Enam suite JavaScript lulus 83/83. Fixture Qt D3D11/threaded lulus untuk slide dua layar, empat sisi bar, opacity 35%, skala 100%/125%, queued/reverse, kegagalan capture, restoration affinity dan fullscreen. Regresi posisi bar, warna notifikasi dan popup floating juga lulus. Reproducer scroll Qt offscreen lulus.
- Portable baru berada di E:/Dev/Celestia-X1-transparent-bar-test (151 file terverifikasi). Patch E:/Dev/Celestia-X1-transparent-bar-patch hanya berisi celestia_ui.dll, SHA256 274A84272A045699BF1F2B057EF2E33612B0E70EEBE48ADAF8203E98CBF75C11. Core/launcher sama dengan baseline E:/Dev/Celestia-X1-vdd-slide-test.
- Tidak menjalankan shell, mengubah konfigurasi pengguna atau instalasi aktif. Transisi nyata dengan opacity 35%, capture/stream primary yang kini mengecualikan bar sesaat, dan Running Apps intermittent masih perlu konfirmasi pengguna. Tes gambar desktop memakai data sintetis.

## 27 Desember 2026 — Crypto chart 1Y range

- Widget Crypto menambahkan pilihan `1Y` sesudah `30D`. Tombol mengirim `days=365` melalui alur chart dan cache yang sudah ada.
- Label sumbu tanggal untuk rentang 1Y juga menampilkan tahun.
- `node --test scripts/test-improvements.cjs` lulus **29/29**. Review QML diff memakai `qt-qml-review` dan `qmllint` melaporkan **0 finding** pada baris QML yang berubah.
- Build UI lewat Ninja berhasil, termasuk kompilasi `CryptoView.qml` dengan Qt Quick compiler. Core tidak memerlukan perubahan runtime.

## 27 Desember 2026 — Readiness helper hotkey dan Cheat sheet

### Perubahan

- Jalur helper elevated sebelumnya menandai helper siap saat action pipe tersambung, sebelum konfigurasi hotkey pertama selesai diterima. Core dapat menghentikan fallback hook lokal terlalu dini. Sekarang helper mengirim handshake setelah konfigurasi pertama diproses; Core baru mengalihkan shortcut ke helper setelah handshake tersebut.
- Tab Cheat sheet kini mencantumkan prefix `/ ` untuk Everything file search, navigasi launcher/Launchpad/Control Center, tindakan Enter/Escape, shortcut global yang dapat diedit, dan shortcut virtual desktop Windows.
- `Win+Ctrl+D` adalah shortcut Windows untuk membuat desktop. `Win+D` menampilkan atau menyembunyikan desktop. Cheat sheet mencantumkan keduanya dengan fungsi masing-masing, juga `Win+Ctrl+Left/Right`, `Win+Ctrl+F4`, dan `Win+Tab`.
- Tes Settings memeriksa teks create desktop dan show desktop agar keduanya tidak tertukar lagi.

### Verifikasi

- Tes Core lulus **75 passed, 2 ignored**, termasuk **6/6** tes hotkey. `cargo fmt --all -- --check` lulus.
- Build Release Core berhasil dengan warning linker yang telah ada, `corrupt .drectve at end of def file`.
- Build UI Release berhasil menggunakan Ninja serial dan PATH Qt MinGW. Percobaan pertama tanpa PATH MinGW yang lengkap menghasilkan dialog gagal startup `cc1plus.exe`; build ulang dengan PATH toolchain lengkap selesai tanpa error.
- Tes Qt `settingsTabsLoadOnVisitAndRetainDraftPages` lulus **3/3** termasuk init dan cleanup. Peringatan font Qt tetap muncul karena SDK lokal tidak menyediakan direktori font.
- Review QML menjalankan skill `qt-qml-review` pada diff. Python linter dan `qmllint` melaporkan **0 finding**. Pemeriksaan manual tidak menemukan masalah binding atau wiring baru pada Cheat sheet.
- Pengguna kemudian menguji shortcut pindah aplikasi dan mengonfirmasi bahwa pemindahan window melalui key berhasil pada desktopnya.

### Batas verifikasi

- Shortcut pindah aplikasi telah dikonfirmasi bekerja oleh pengguna. Handshake dan pemetaan teks Cheat sheet juga lulus unit/fixture; aplikasi tertentu atau kondisi Windows lain belum diuji.
- Tidak ada shell yang diluncurkan dan tidak ada DLL yang dipasang ke instalasi pengguna.

## 27 Desember 2026 — Perbaikan perpindahan virtual desktop

### Implementasi

- Shortcut `desktop_previous` dan `desktop_next` dihapus dari schema config, registrasi Core, Settings, dan Cheat sheet. Navigasi desktop native `Win+Ctrl+Left/Right` dan kontrol widget workspace tetap ada.
- Default pindah window kini `Win+Ctrl+1–9`. Saat config lama masih berisi default `Ctrl+Alt+Shift+1–9` atau default sebelumnya `Win+Ctrl+Shift+1–9`, Core menggantinya di memori saat load. Shortcut kustom pengguna tetap dipertahankan.
- Shortcut pindah window dengan modifier Win memakai low-level keyboard hook agar Windows tidak lebih dulu mengambil kombinasi yang dicadangkan. Hook mencatat event tekan/lepas Ctrl, Shift dan Alt sendiri, mencocokkan modifier konfigurasi, menahan repeat, menghormati kebijakan game fullscreen, lalu mengirim aksi foreground ke Core. Cheat sheet serta Settings memakai default yang sama.
- `move_group_to_index()` mencoba `IVirtualDesktopManager::MoveWindowToDesktop`, memverifikasi GUID desktop hasil, lalu mencoba jalur internal jika perlu. Log kegagalan membawa HWND, executable, target, desktop yang teramati, dan HRESULT kedua jalur.
- Editor shortcut Settings menyegarkan nilai tersimpan saat field mendapat fokus, lalu mempertahankan draft lokal selama pengetikan agar snapshot Core tidak memulihkan teks lama.

### Verifikasi

- `cargo fmt --all -- --check` lulus. Tes protocol lulus 17/17. Tes Core terbaru lulus 74, 2 diabaikan, termasuk lima tes hotkey dengan satu tes baru untuk tracking modifier lewat event.
- Enam suite Node lulus 76/76. Build Release Core terbaru memakai `--locked` dan lulus, dengan warning linker lama `corrupt .drectve at end of def file`.
- Pemeriksaan Clippy ketat belum bersih karena tiga lint yang sudah ada di `crates/protocol/src/config.rs` dan `crates/protocol/src/ipc.rs` (`derivable_impls` dan `large_enum_variant`). Pemeriksaan Core-only juga tidak selesai setelah menunggu tanpa output. Tidak ada perubahan untuk lint di luar task.
- QML Settings berhasil dikompilasi ke `ui/build/celestia_ui.dll`. Tes Qt `settingsTabsLoadOnVisitAndRetainDraftPages` dan `settingsWindowResourceLifecycle` lulus di `ui/tests/build-workspace-shortcuts`, masing-masing 3/3 termasuk init/cleanup.
- Build UI memakai Ninja langsung karena database dependency build lama merujuk CMake 4.4 di `E:\Dev\Fazril\WinLibs\mingw64\bin`, yang aksesnya ditolak. Direktori tes baru menghindari cache lama itu. Tidak ada DLL yang disalin ke instalasi dan tidak ada shell produksi yang diluncurkan.

### Batas verifikasi

- Perpindahan window melalui COM dan konsumsi shortcut Win belum diuji interaktif terhadap desktop virtual Windows nyata. Tes unit memverifikasi parser, pemilihan hook, dan pencocokan modifier, bukan hasil runtime COM.
- Windows dapat membatasi perpindahan window yang dipin ke semua desktop, ditolak aplikasi, atau berada di integrity level berbeda. Jika tetap gagal, log Core sekarang memberi HRESULT untuk diagnosis.

## 27 Desember 2026 — Follow-up shortcut pindah window

Pengguna melaporkan `Win+Ctrl+Shift+angka` masih belum memindahkan aplikasi setelah build sebelumnya.

### Perubahan

- Hook menormalisasi `VK_CONTROL`, `VK_SHIFT`, dan `VK_MENU` generik ke tombol kiri/kanan dari scan code dan flag extended. Matcher angka desktop juga menerima tombol numpad 1–9.
- Saat hook mencocokkan shortcut, Core mencatat action. Core kini memberi warning dan toast jika action sampai tetapi jendela foreground tidak ditemukan, serta mencatat HWND dan nama aplikasi ketika aksi diterima atau gagal.

### Verifikasi

- `cargo fmt --all -- --check` dan `git diff --check` lulus.
- Tes hotkey terarah lulus 5/5. Seluruh tes Core lulus **74**, **2 diabaikan**.
- `cargo build --release --locked -p celestia-core --lib` lulus. SHA-256 `target/release/celestia_core.dll` adalah `F11189814CE2B9107EAD63F79A4664359C72D13C0AD3529FC712C683FC6DD8B4`.
- Build `ui/build` dan ketiga target fixture native di `ui/tests/build` berhasil. Fixture tidak dijalankan.

### Batas verifikasi

- Shortcut fisik dan perpindahan pada desktop Windows nyata belum diuji ulang. Tidak ada shell yang diluncurkan dan DLL tidak dipasang ke instalasi pengguna.
- Log `info` untuk event yang tertangkap hanya terlihat bila filter tracing mengizinkan level info. Kegagalan mencari atau memindahkan jendela tetap memberi warning dan toast.

### Pemeriksaan ulang routing helper

- Pengguna mengonfirmasi tidak ada reaksi/toast saat menekan shortcut, sementara Settings menampilkan `Active (keyboard hook)`. Ini menunjukkan status tersebut hanya membuktikan hook lokal utama terpasang, belum bahwa hook elevated yang mengambil alih routing sudah siap.
- Sebelumnya pipe aksi menandai helper terhubung sebelum hasil `SetWindowsHookExW` di thread helper diketahui. Kini helper memasang hook dan menyiapkan message queue dahulu, lalu baru membuka sesi pipe. Jika pemasangan gagal, Core tetap memakai hook lokal; retry helper diberi jeda lima detik agar log tidak banjir.
- `cargo fmt --all -- --check`, `git diff --check`, dan tes Core lulus (**74 passed, 2 ignored**). `cargo build --release --locked -p celestia-core --lib` lulus dengan warning linker (`corrupt .drectve at end of def file`). SHA-256 `target/release/celestia_core.dll`: `3C0366FC6C7CA6F13C7F95A3F33E07DDC108DE38E91123AF8DAD900354618D65`.
- Ini diagnosis dari alur source dan perbaikan pencegahan, belum konfirmasi runtime. Shortcut fisik dan perpindahan desktop nyata tetap perlu diuji; tidak ada shell yang diluncurkan atau DLL yang dipasang ke instalasi pengguna.

### Perubahan combo dan draft editor

- Setelah helper readiness patch masih tidak memberi reaksi pada desktop pengguna, default shortcut diganti menjadi `Win+Ctrl+1–9`. Config yang masih memakai salah satu dua default sebelumnya otomatis menggunakan default baru; shortcut kustom lain tidak disentuh.
- Pengguna juga melaporkan nilai di tab Hotkeys kembali saat diedit. Field sebelumnya terikat langsung ke `Core.hotkeysConfig`, yang diperbarui setiap snapshot. Saat mulai diedit, field kini mengambil satu salinan nilai tersimpan dan tidak mengikat ulang selama pengetikan; perubahan dikirim saat Enter.
- Uji migrasi Rust mencakup kedua default lama dan shortcut kustom. Suite protocol lulus **17/17**, suite Core **74 lulus, 2 diabaikan**, tes hotkey terarah **5/5**, dan suite Node terkait **28/28**. `cargo fmt --all -- --check` dan `git diff --check` lulus.
- Build Release Core dan build UI lulus. SHA-256 Core `1F14AF191E69557B13BA897CDD0F6572B58B53C2AD77F91919FB77E2AD70DC84`; UI `DEC9F0A246A207050C3CF76E3C628B68C50CCFB6325DCDFF70CC254664081423`. Build UI memakai Ninja dari `E:\Dev\Tools\Celestia-Build\ninja` karena CMake pada path handoff tidak dapat diakses. Warning linker Core `corrupt .drectve at end of def file` tetap muncul.
- Shortcut fisik belum diverifikasi.

## 27 Desember 2026 — Detail Everything dan pemindahan app antar desktop

### Implementasi

- Mode Launcher `/` melebar ke kanan dengan panel detail. Hasil file menampilkan path, waktu dibuat, waktu terakhir diubah dan ukuran file. Hasil folder menampilkan nama, path dan kedua waktu. Daftar kiri juga menampilkan path ringkas dan ukuran file.
- Drag ikon app pada taskbar ke widget workspace membuka drawer pilihan virtual desktop. Memilih desktop mengirim perintah IPC baru, lalu Core memindahkan jendela app yang tampil di desktop asal dan masih cocok dengan HWND, PID serta waktu pembuatan proses.
- Shortcut pindah desktop mengikuti default YASB `Ctrl+Alt+Left/Right` dan `Ctrl+Alt+Shift+1–9`; semuanya bisa diedit lewat Settings. Tab **Cheat sheet** mencantumkan shortcut global dan navigasi lokal shell.
- Pemindahan jendela memerlukan backend `Win11 Native COM`. Build Core memakai `IVirtualDesktopManager::MoveWindowToDesktop`. Backend keyboard fallback hanya bisa mengganti desktop.
- Metadata yang tidak tersedia ditampilkan sebagai `Unavailable`. Aplikasi yang dipin ke semua desktop atau ditolak Windows mungkin tidak berpindah. Jika Windows menolak sebagian jendela grup, perpindahan bisa parsial.

### Perbaikan input lanjutan

- Kartu detail Everything sekarang punya jarak 8 px dari daftar hasil dan sudut 12 px. Backspace saat input `/` sudah kosong keluar dari mode Everything dan menjadwalkan ulang pencarian aplikasi.
- Deteksi drop tetap membandingkan pointer dan rect workspace dalam koordinat `barRoot`. Anchor drawer sekarang memakai pusat rect itu, tanpa mengambil ID dari komponen workspace yang berbeda.
- Shortcut global `Ctrl+Alt+Shift+1–9` memindahkan window foreground langsung ke desktop tujuan, mengikuti konfigurasi YASB dan bisa diedit di Settings. Bar memakai `WS_EX_NOACTIVATE`, jadi shortcut lokal `Shift+F10` di ikon taskbar tidak dapat diandalkan; jalur itu dihapus. Pemilih yang dibuka lewat drag mendukung panah atas/bawah dan Enter.

### Verifikasi

- Build Release Core dan build UI CMake berhasil. Core menampilkan warning linker `corrupt .drectve at end of def file`, tetapi keluar dengan kode 0.
- Enam suite Node lulus, total 76 tes. Tes Rust terarah lulus 2 pemeriksaan parser/action hotkey dan 1 pemeriksaan default konfigurasi. Dua tes Qt Settings lulus, total 4 termasuk init/cleanup.
- Tes Qt awal memakai `ui/build-codex/celestia_ui.dll` dari 25 Desember dan gagal menemukan loader Cheat sheet. Fixture diarahkan ke `ui/build/celestia_ui.dll` terbaru, dibangun ulang, lalu `settingsTabsLoadOnVisitAndRetainDraftPages` serta `settingsWindowResourceLifecycle` lulus. Ini kegagalan konfigurasi fixture, bukan kegagalan sumber QML.
- `qt-qml-review`, pemeriksaan C++ Qt, dan `qmllint` sebelumnya tidak melaporkan temuan pada perubahan terkait. `git diff --check` lulus.
- Full suite `surface_test.exe` tidak dijalankan ulang. Shell dev tidak diluncurkan dan DLL tidak dipasang ke instalasi pengguna. Drag/drop dan shortcut workspace belum diverifikasi secara interaktif di shell; Windows tetap dapat menolak perpindahan window tertentu.

## 25 Desember 2026 — Perbaikan lag Mode 2 dan rilis v0.5.0

Catatan ini menyatukan hasil sesi *Optimalkan kode, fitur, dan tampilan* dan *Fix Mode 2 desktop lag*. Detail penting disimpan di sini agar tetap tersedia setelah sesi asal dihapus. Checkout yang diperiksa berada di branch lokal `Perf-test` dengan commit `a4ffc4b` (*Improve shell responsiveness in Soft Replacement mode*). Saat dicek, `main` berada di `fdc2044`, working tree hanya memuat perubahan dokumen ini, dan status remote belum diverifikasi.

### Gejala dan perbaikan yang dikonfirmasi

- Build awal `E:\Dev\Celestia-X1-perf-release` mengurangi sebagian kerja rutin Core dan UI. Pengguna masih merasakan lag desktop pada **Mode 2 (Hide Taskbar / Soft Replacement)**, meski drawer dan popout ditutup serta visualizer mati. Beralih ke **Mode 1 (Safe Companion)** membuat desktop lancar seperti setelah Exit Shell. Kembali ke Mode 2 memunculkan lag lagi. Keluhan awal juga mencakup stutter game windowed, jeda audio, serta delay di Explorer, Settings dan Task Manager.
- `crates/core/src/taskbar.rs` memutus siklus WinEvent. Operasi menyembunyikan taskbar mengirim `EVENT_OBJECT_LOCATIONCHANGE`, yang ditangkap kembali oleh hook Mode 2 dan memicu operasi yang sama. Fungsi kini langsung berhenti bila HWND sudah tersembunyi. Hook hanya mendengarkan `EVENT_OBJECT_SHOW` dari PID Explorer yang valid. Watchdog dan pemulihan taskbar tetap ada.
- Regresi di desktop Windows terisolasi memakai jendela uji. Sebelum patch, 100 panggilan sembunyikan ulang menghasilkan 100 event lokasi tambahan. Sesudah patch hasilnya 0. Tes juga memeriksa jendela yang muncul kembali bisa disembunyikan dan dipulihkan. Tes WinEvent final lulus 10 kali berturut-turut. `running_apps.rs` hanya berubah untuk berbagi fixture tes Windows.
- Pengguna mencoba build khusus Mode 2 dan mengonfirmasi desktop kembali lancar. Dari 151 berkas yang dibandingkan antara build awal dan build khusus Mode 2, hanya `celestia_core.dll` yang berubah. Installer kemudian dikemas dari build yang sudah diuji pengguna.

### Optimasi awal dan bukti profiling

- Optimasi yang ikut dalam commit mencakup pembatasan resolusi lirik, pemisahan scan daftar window berbasis event dari fallback virtual desktop dan tray, pengurangan kerja layanan sistem dan notifikasi, serta pembatasan perhitungan posisi OSD saat tertutup. Perbaikan shutdown menjaga pembaca IPC tetap aktif sampai pesan akhir dikirim ke UI. Smoke test Release dengan profil Safe Companion selesai lewat IPC dan keluar dengan kode 0.
- Trace QML awal berhasil direkam dan dianalisis setelah percobaan sebelumnya gagal. File lokalnya `E:\Dev\Celestia-X1-perf-run\profiler\traces\qmlprofiler-trace-Celestia-X1-2026-12-25-191243.qtd`. Rekaman interaksi popout menonjolkan binding `TaskbarPeekWindow.qml`, setup AppBar pada `LeftBarWindow.qml`, dan pembukaan section `LeftPopoutWindow.qml`. Pengukuran Core tanpa UI atau media mencatat 0,78% dari satu prosesor logis selama 12 detik. Angka ini tidak memiliki pembanding yang setara dan trace QML tersebut mendahului patch Mode 2.
- Riwayat pengujian build awal mencatat 67 tes Rust lulus, 2 dilewati, 73 tes JavaScript lulus, 3 tes CTest lulus, dan linter Qt QML/C++ tanpa temuan. Setelah patch Mode 2, 68 tes Core lulus, 2 dilewati, dan 73 tes JavaScript lulus. Pada tahap rilis, 9 tes installer lulus dan instalasi sandbox berhasil.

### Artefak dan status pemasangan

| Artefak | Status |
| --- | --- |
| [Installer v0.5.0 Windows x64](../../release/Celestia-X1-Setup-v0.5.0-Windows-x64.exe) dan [ZIP v0.5.0](../../release/Celestia-X1-v0.5.0-Windows-x64.zip) | Keduanya tersedia di checkout. Installer tidak bertanda tangan digital dan bisa memicu peringatan SmartScreen. |
| `E:\Dev\Celestia-X1-mode2-release` dan `E:\Dev\Celestia-X1-mode2-test.cmd` | Build uji dengan profil terpisah. Hash Core, UI, dan launcher dalam folder bundle rilis cocok dengan ketiga biner pada build uji ini. SHA-256 Core `3D4A502DC8FBCAEBC9EA81631889B27CAB8BF41EE4A2856E6D68B345EB6A851A`. |
| `E:\Apps\Celestia-X1` | Setelah pemasangan oleh pengguna, sesi Mode 2 berhasil mencocokkan 142/142 berkas, Core dengan build uji, serta status Auto-start. Pada pengecekan konsolidasi, launcher dapat dicocokkan ulang, sedangkan akses baca ke kedua DLL terpasang ditolak. |

Lag Mode 2 dianggap selesai berdasarkan tes regresi dan laporan pengguna. Belum ada pengukuran sebelum/sesudah untuk frame pacing game, jeda audio, atau trace CPU stack Core/DWM. Jika gejala kembali, mulai dari perbandingan Mode 1 dan Mode 2 pada build serta beban kerja yang sama. Pertahankan instalasi aktif dan profil pengguna saat mengambil bukti.

## Riwayat 23 Desember 2026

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
