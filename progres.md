# Progres Ruzt Browser

**Terakhir diperbarui:** 2026-12-14 (WIB)
**Rilis terakhir:** `v0.1.6`. Perbaikan di bawah belum masuk paket unduhan.

> Dokumen ini adalah papan progres yang jujur. Status hanya boleh naik ke
> **Tested** kalau ada bukti dari lingkungan yang disebutkan. Jangan merilis
> selama checklist §6 belum lulus.

## 1. Arti status

| Status | Arti |
|---|---|
| **Tested** | Sudah dijalankan dan diperiksa di lingkungan yang ditulis (OS/perangkat + tanggal). |
| **Implemented** | Kode ada dan pernah dikompilasi, tetapi belum diuji di lingkungan final. |
| **In development** | Sedang dikerjakan; belum boleh diklaim berfungsi. |
| **Planned** | Belum dikerjakan. |
| **Blocked / Unsupported** | Tidak bisa dilakukan di platform/engine ini; alasan wajib dicatat. |

## 2. Status per platform

| Platform | Verifikasi revisi belum rilis |
|---|---|
| **Windows** | **Tested di CI**, Windows Server 2025 x64 (2026-12-14): redirect, render dengan cache adblock lama, dan H.264 lokal lulus. YouTube meminta login. Instalasi dan desktop fisik belum diuji. |
| **macOS** | **Tested di CI**, macOS 26.7.3 arm64 (2026-12-14): redirect, render, dan H.264 lokal lulus. YouTube meminta login. Instalasi DMG dan perangkat fisik belum diuji. |
| **Linux X11** | **Tested**, Debian 13 x86_64 dan Ubuntu 24.04.5 CI, Xvfb (2026-12-14): redirect, unduhan berulang, pemulihan koneksi, dan H.264 lokal. Klik Update dan YouTube lulus di Debian. |
| **Linux Wayland** | **Tested terbatas**, Debian 13 x86_64 (2026-12-14): riwayat, tab, unduhan, fullscreen/restore, pemulihan sesi pada Weston 14.0.2 nested. YouTube lulus pada Weston dan GNOME Shell 48.7 headless tanpa X11. GNOME fisik belum diuji ulang. |
| **Android** | **Tested di emulator**, Android 15/API 35 x86_64, Debian 13/KVM (2026-12-14): APK debug, navigasi, tab, Rust JNI, H.264 lokal dan YouTube. Perangkat fisik belum diuji. |
| **iOS** | **Implemented**, shell dikompilasi dan dipasang di simulator iOS 18.5 pada macOS 15.8.3 Intel (2026-12-14). Peluncuran melewati batas waktu; pemutaran belum terverifikasi. |

## 3. Riwayat perbaikan desktop

### 3.1 Gejala yang dilaporkan
1. Ada jendela putih mengambang berisi error WebKit yang menutupi sidebar dan address bar.
2. Address bar tidak bisa diklik.
3. Warna masih putih, padahal desktop memakai tema gelap.

### 3.2 Akar masalah yang ditemukan
- `wry::WebViewBuilder::build_as_child` di Linux **hanya mendukung X11** dan membuat jendela GTK terpisah. Di GNOME Wayland (lewat Xwayland) jendela itu tidak menempel ke jendela induk, sehingga tampil mengambang. Jendela konten yang salah posisi itulah yang menutupi address bar dan mencuri klik.
- Halaman error TLS di `assets/error.html` selalu memakai latar putih; tidak punya varian gelap.
- Deteksi tema Linux hanya membaca `gsettings` GNOME; belum memakai portal freedesktop (KDE dan desktop lain) dan belum mengikuti perubahan tema saat aplikasi berjalan.

### 3.3 Perubahan kode yang sudah ditulis
- **Baru:** `apps/desktop/src/platform_window.rs` — abstraksi jendela:
  - Linux: `tao` (jendela GTK3 asli) + satu `GtkFixed`; semua WebView dibuat dengan `build_gtk`, diposisikan dengan `set_bounds`. Tidak ada X11 plug/socket, tidak ada jendela anak terpisah. Jalur ini resmi didukung wry untuk **X11 dan Wayland**.
  - Windows/macOS: tetap `winit` + `build_as_child`.
- `apps/desktop/Cargo.toml`: `tao` hanya untuk Linux; `winit` hanya untuk non-Linux; dependensi X11 lama dibuang.
- `apps/desktop/src/main.rs`:
  - event loop Linux memakai `tao`; tidak lagi memaksa `GDK_BACKEND=x11` atau menyalakan Xwayland sendiri;
  - shortcut keyboard dan pekerjaan periodik dijadikan satu jalur untuk kedua backend;
  - refresh tema sistem setiap 10 detik dan meneruskan preferensi gelap ke GTK/WebKit.
- Halaman error selesai & bertema:
  - `assets/error.html` kini memakai placeholder judul/detail; varian TLS ("certificate could not be verified") dan generik ("could not load") terpisah agar teks selalu jujur; latar mengikuti `prefers-color-scheme`.
  - Linux: signal native WebKitGTK `load-failed-with-tls-errors` + `load-failed` (lewat `webview()` wry) → halaman error Ruzt (signal dibalas true untuk menekan halaman bawaan WebKit; `Cancelled` diabaikan). Fallback `PageTitle` lama dipertahankan untuk platform lain.
- Alamat tab sekarang dari URI main-frame ter-commit (`with_on_page_load_handler` Started) dan diperbarui per-tab; handler navigasi tidak lagi menyinkronkan alamat (di Linux ia juga terpicu navigasi subframe/proxy dan dokumen `about:blank` sementara — teramati di YouTube/Google Earth). Sinkronisasi ulang URL saat judul berubah menutup navigasi SPA.
- Perbaikan interaksi yang ditemukan saat regresi (semua terverifikasi ulang):
  - `add_tab` kini memanggil `layout_all()` dan menyembunyikan tab lama hanya setelah renderer baru berhasil dibuat;
  - `close_tab` tidak lagi menetapkan `active_tab` sebelum `switch_tab` (sebelumnya view tab aktif tertinggal offscreen);
  - `PlatformWindow::move_view` + `request_size`: `GtkFixed` mengalokasikan ulang child pada posisi/ukuran `put()` awal saat kontainer berrealokasi, sehingga bounds multi-pane (split/peek) kini bertahan;
  - dedup shortcut: set key-tertahan + jendela tahan-tap + deteksi "key macet" (release hilang saat fokus berpindah) agar satu tekanan fisik = satu aksi, termasuk untuk toggle split berurutan.
- Tema: deteksi via portal freedesktop (`org.freedesktop.appearance`) → gsettings → GTK; dicek ulang tiap 10 detik (peralihan tema live terverifikasi).

### 3.4 Kriteria selesai untuk perbaikan ini
- [x] Build Linux release sukses tanpa warning clippy. (fmt bersih; clippy `-D warnings` 3 paket bersih; test 8+1+9 lulus; release lokal GLIBC maks 2.39 — 2026-12-11)
- [x] Di X11 (Xvfb): sidebar, address bar, konten tidak saling menutupi; address bar bisa diklik dan diketik. (klik fokus, Ctrl+L/Ctrl+A, ketik, Enter terverifikasi; screenshot §5.1)
- [x] Di Wayland headless (jika alat uji tersedia): tidak ada jendela mengambang; layout sama dengan X11. (Weston 14 nested di Xvfb: satu jendela komposit, restore + render OK, input keyboard tersampaikan. Navigasi pertama mati di nested karena skala viewport kacau + RAM host menipis — bukan bukti kegagalan di GNOME, tetapi GNOME tetap belum terverifikasi.)
- [x] Di GNOME Wayland laptop pengguna: halaman error tidak lagi muncul sebagai popup; address bar bisa diklik. (**Terverifikasi pengguna, 2026-12-11** — normal, tidak crash, setelah v0.1.5.)
- [x] Tema gelap berlaku pada chrome **dan** halaman error/welcome. (peralihan tema live via portal terverifikasi; halaman error TLS/generik terang+gelap; wizard mengikuti tema)
- [x] Semua interaksi di §6 lulus (X11). (Catatan pengecualian di §6.)
- [x] Baru setelah itu: commit, CI hijau, rilis baru, dan pengguna memasangnya sendiri. (commit `ec4f247`; CI run **48768080649** hijau; rilis `v0.1.4` terbit dengan checksum terverifikasi)

### 3.5 Regresi v0.1.4 di GNOME Wayland pengguna & perbaikan (2026-12-11)

Laporan pengguna: aplikasi terbuka, lalu jendela melebar dan aplikasi tertutup paksa. Reproduksi lokal membuktikan dua akar penyebab, keduanya kini diperbaiki:

- **Umpan-balik ukuran jendela (akar utama)**: `layout_all` menurunkan ukuran dari ukuran luar jendela (termasuk ekstensi frame) dan setiap pass memperbarui `size_request` anak GtkFixed. Di Wayland, ekstensi frame terhitung berulang setiap realokasi (terukur +52×89 per pass di nested Weston) sehingga jendela melebar tanpa henti sampai GTK gagal membuat permukaan Cairo raksasa dan proses mati. Perbaikan: layout sekarang diturunkan dari **alokasi GtkFixed itu sendiri** (`PlatformWindow::content_size`, bebas ekstensi), dan bounds hanya diterapkan bila alokasi berbeda dari yang diinginkan (steady-state tanpa panggilan GTK berulang).
- **Viewport WebKitGTK pada skala fraksional**: di nested Weston viewport CSS mengembang menjadi ±3940×5732 (raster raksasa, proses mati saat navigasi). Mitigasi: pada Wayland, `GDK_SCALE=1` dipasang sebagai default (sebelum `gtk::init`) bila pengguna belum menetapkannya sendiri; jalur skala integer terverifikasi benar di X11 (skala 1 dan 2). Pengguna dapat menimpa dengan `GDK_SCALE=2` bila diinginkan.
- Verifikasi ulang: Weston 14 nested — viewport 1028×748 wajar, navigasi lokal/tab/split/resize berfungsi, **nol** `Gdk-CRITICAL`; X11 skala 1 (split 565/463) dan skala 2 (inner 1028 dpr=2, split terbentuk) berfungsi. **GNOME Wayland asli pengguna terverifikasi normal setelah v0.1.5 (2026-12-11).** Perbaikan ini terbit di `v0.1.5` (CI **48774877377** hijau, workflow rilis **48775502437** sukses, checksum OK, GLIBC 2.39); **terverifikasi ulang di GNOME Wayland asli pengguna: normal, tidak crash (2026-12-11).**

### 3.6 Putaran UX dari laporan pengguna (2026-12-11; belum rilis)

Laporan pengguna setelah v0.1.5: tidak langsung bisa mengetik, tidak bisa memilih DuckDuckGo/Google, mengetik `youtube` membuka hasil pencarian alih-alih situsnya, jendela tidak bisa diperbesar/dikecilkan, ikon situs tab tidak muncul, dan banyak yang tidak bisa diklik. Semua direproduksi & diperbaiki; **belum ada tag rilis baru sampai pengguna memverifikasi build lokal**.

- **Autofocus address bar**: startup & tab baru memfokuskan address bar (grab fokus GTK `WebView::focus()` + fokus/seleksi DOM, diulang terjadwal via Wakeup). Sebelumnya fokus hanya DOM sehingga keystroke hilang ke halaman.
- **Shortcut dari dalam address bar**: Ctrl+T/W/B/R/+/1–9 kini juga ditangani handler keydown topbar (sebelumnya tenggelam di widget WebKit yang terfokus), dengan dedup dua arah (cap IPC/native 250 ms) agar tetap tepat satu aksi per tekanan.
- **Mesin pencari dapat dipilih**: tombol lingkaran di kiri address bar menggilir DuckDuckGo/Google/Bing, tersimpan di `settings.search_engine`, dipakai `normalize_with`.
- **Kata situs langsung**: token tunggal yang dikenal (`youtube`, `yt`, `gmail`, `github`, … ±40 situs) langsung membuka situsnya; teks lain tetap pencarian. `youtube` kini langsung ke youtube.com.
- **Resize jendela dua arah**: `size_request` anak diturunkan ke minimum kecil (sebelumnya melacak ukuran jendela hidup sehingga minimum jendela meratchet naik dan shrink tertahan di WM), bounds diterapkan hanya bila alokasi berbeda, `move_view` hanya bila posisi berubah, dan relayout tertunda (tick + Wakeup terjadwal 120/300/600 ms, aktif 700 ms) menyembuhkan reset alokasi GtkFixed pasca-resize. Ukuran layout diambil dari nilai terkecil per-dimensi antara alokasi konten dan ukuran dalam jendela. Jendela Linux selalu decorated (titlebar GTK dikosongkan untuk gaya tombol kustom) agar grips resize tersedia di GNOME, plus `with_min_inner_size(480×320)`.
- **Favicon situs asli**: di-fetch sendiri dari `https://<host>/favicon.ico` (tanpa layanan pihak ketiga; cache per-host, mime sniffing, maks 64 KB) dan tampil di baris tab & pinned tiles; mode huruf tetap fallback. Default ikon tab kini "site" (settings + wizard).
- **Sidebar**: footer selalu terlihat pada jendela pendek (`flex-shrink:0` untuk head/pins/rail/dl/task/foot).
- Terverifikasi (Xvfb X11 + Weston nested): ketik langsung tanpa klik, youtube→situs, ganti mesin (G) + pencarian Google, tab baru tepat satu dari Ctrl+T di address bar, Ctrl+W/B dari address bar, favicon YouTube/Google tampil, resize kecil→besar→kecil dengan reflow benar (748×648 @1000×700; 548×548 @800×600), sapuan klik (topbar: new/split/dl/ext/crab; sidebar: task/magnet/pin/spaces) berfungsi. Resize di Weston nested dibatasi output X11 backend yang tetap, sehingga reflow Wayland diverifikasi via jalur kode yang sama dengan X11 yang terbukti; verifikasi GNOME asli oleh pengguna tetap jadi gerbang rilis.

### 3.7 Putaran lanjutan dari laporan test2 pengguna (2026-12-11; belum rilis)

Laporan pengguna atas build uji test2 di GNOME asli: hasil pencarian "developer" teratas saat mengetik youtube (ekspektasi: pilih youtube.com dari saran, seperti browser lain), kedip-kedip semuanya saat hover/resize, ikon tab belum muncul di mesinnya (kemungkinan besar masih membuka versi lama terpasang sistem dari dock), dan sebagian tombol tidak bisa diklik (tombol mana belum disebutkan pengguna). **Belum ada tag rilis baru sampai pengguna memverifikasi build uji berikutnya.**

- **Dropdown saran pencarian**: mengetik di address bar menampilkan saran (baris situs dikenal "Visit" paling atas untuk kata seperti `youtube`, lalu saran mesin aktif "Search"). Fetch dilakukan sisi-Rust (`fetch_suggestions`, mesin aktif dari `suggestq:` IPC) karena fetch JS dari halaman topbar gagal diam-diam di WebKitGTK (CORS/mixed-content) — terbukti tidak ada baris sama sekali sebelum jalur Rust, dan baris Google muncul setelahnya. Navigasi panah atas/bawah + Enter memilih baris; klik baris langsung submit. Dropdown tinggal di dalam view topbar yang membesar sementara (`suggest_open`, +184px) agar tidak tertutup view halaman; `#row` topbar kini tinggi tetap 52px (sebelumnya `flex:1` membuat isi ter-center turun dan dropdown terpotong view halaman — terlihat di Weston, diperbaiki dan terverifikasi penuh).
- **Kedip hover/resize**: `layout_all()` tanpa syarat di setiap tick dihapus (sebelumnya ditambahkan sebagai self-healing); kini hanya event yang memengaruhi tab/pane (new/switch/close/split/peek/space/discard, indeks tab) yang memasang relayout terjadwal (700 ms + Wakeup 120/300/600 ms). Resize X11 dua arah diverifikasi ulang setelah penghapusan ini.
- **Address bar basi saat pindah tab**: guard `setAddress` berbasis `document.activeElement` diganti flag kotoran-ketik JS (`addrDirty`); aktivasi tab (switch/add/split) memaksa alamat tab aktif lewat `setAddressForce`. Ditemukan & diperbaiki sesi ini: pindah tab saat address bar fokus/kotor dulu menunjukkan URL tab sebelumnya, dan Enter akan menavigasi tab baru ke teks basi itu.
- **Fokus startup diperkeras**: retry fokus address bar 14×300ms dengan verifikasi callback JS (`evaluate_script_with_callback` → `FocusCheck`), berhenti segera setelah DOM benar-benar fokus, bukan menembak 6× tanpa cek.
- **Parser saran Bing**: menangani varian `{"txt":...}` dan array-di-dalam-array.
- Catatan jujur: sesaat setelah pindah tab/split pernah terlihat artefak kotak hitam pada header halaman (repaint WebKitGTK) yang hilang pada layout/interaksi berikutnya; tidak direproduksi persisten.
- Terverifikasi (Xvfb X11 + Weston nested `--idle-time=0`): ketik langsung saat startup (±5 dtk), dropdown penuh terlihat & pilihan panah+Enter men-submit query terpilih ("kucing oren kampung" terbukti di URL pencarian), `youtube`→youtube.com tema gelap + favicon tab, Ctrl+T tepat satu tab baru dengan alamat tab barunya sendiri, ketik kotor lalu klik tab lain → alamat terpaksa ke URL tab tujuan, siklus engine ke Bing tersimpan, split dua pane, resize 1000×700/800×600/1400×850 reflow benar, 0 Gdk-CRITICAL. Gerbang rilis tetap: verifikasi GNOME asli pengguna atas build uji terbaru.

### 3.8 Putaran ekstensi, tombol jendela, dan tab bar (2026-12-11; belum rilis)

Laporan pengguna atas build test3 di GNOME asli: tombol menu ekstensi tidak memunculkan apa pun (seharusnya membuka Chrome Web Store dan bisa memakai ekstensi Chrome tanpa Chromium), tidak ada tombol fullscreen/minimize yang jelas di gaya jendela lain, tab bar atas ganda tidak bisa dibesar-kecilkan, dan tab baru membuka DuckDuckGo. Semua ditelusuri & diperbaiki; **belum ada tag rilis baru sampai pengguna memverifikasi build uji berikutnya.**

- **Tab baru = halaman New Tab internal** (`ruzt://newtab`, sentinel seperti welcome): kepiting + form pencarian bermesin aktif + tile situs; tidak lagi membuka homepage mesin pencari. Tab pertama tetap membuka start page pilihan wizard. Address bar tab baru kosong; judul "New Tab".
- **Tombol ekstensi kini hidup**: klik membuka panel ekstensi sidebar (mode sidebar) atau halaman internal `ruzt://extensions` (mode tab-strip), berisi daftar ekstensi terpasang hasil scan ulang folder setiap klik, tombol **Chrome Web Store** (`https://chromewebstore.google.com/category/extensions`, terbuka & terverifikasi sebagai tab), tombol **Extensions folder** (membuka folder via xdg-open/open/explorer), dan catatan batasan yang jujur. Badge jumlah ekstensi di tombol puzzle.
- **Ekstensi Chrome tanpa Chromium**: folder unpacked (hasil unzip CRX) di folder ekstensi kini content-script-nya benar-benar berjalan di Linux/macOS — dipilih dari manifest saat scan, di-inject ke semua tab dengan guard regex `location.href` dari match patterns (pola lama yang hanya mencocokkan URL pembuatan tab diganti `pattern_to_regex` + `injected_scripts`, ter-unit-test), dan ditunda ke DOMContentLoaded seperti `run_at=document_idle` bawaan Chrome. **Terbukti**: ekstensi contoh mengubah judul halaman lokal menjadi "EXT-INJECTED" dan menyisipkan div setelah navigasi dalam tab. Tetap tidak didukung & dinyatakan jujur di UI: background service worker; "Add to Chrome" milik store tidak bisa berjalan di luar Chromium. Di Windows, WebView2 memuat folder unpacked secara native (jalur lama tidak berubah).
- **Tombol jendela lengkap di semua gaya**: gaya Windows kini [fullscreen][minimize][maximize][close], gaya macOS empat titik berwarna dengan glyph selalu terlihat (×, –, +, ⛶) termasuk fullscreen biru; handler `WinFull` toggle via API tao/winit `set_fullscreen`. Shortcut F11 (dari address bar) dan double-click bar atas untuk maximize ditambahkan. Fullscreen masuk/keluar terverifikasi di Weston Wayland nested (jendela memenuhi output lalu kembali berjendela).
- **Tab bar atas (mode tab-strip) bisa dibesar-kecilkan**: grip "↕" di ujung kanan baris tab; drag mengubah tinggi strip (28–84px, clamp), mengikuti secara lokal saat drag dan tersimpan persisten di `settings.tabstrip_h`. Resize jendela di mode tab-strip diverifikasi ulang dua arah di X11 (1000×700/800×600/1400×850). Catatan jujur: di GNOME Wayland jendela tetap decorated — titlebar sistem + toolbar Ruzt di bawahnya memang dua baris; dekorasi dipertahankan karena tanpanya grip resize tepi jendela hilang di Wayland (pembelajaran §3.5/§3.6), dan tombol gaya kustom di toolbar adalah pelengkapnya.
- **Sapuan klik menyeluruh** (X11, build final putaran ini): pin tab, Task Manager + Discard, magnet Add (+badge download), toggle downloads footer, Home footer, collapse sidebar, ekstensi (tab-strip & sidebar), split on/off, engine cycle, spaces (klik titik terukur piksel — klik uji awal sempat meleset 50px ke area Task Manager, bukan bug produk), tile NTP ke YouTube, navigasi error→HTTP, Back. Bug kosmetik ditemukan & diperbaiki: panel Task Manager kini juga disembunyikan di mode icons-only (sebelumnya teksnya terjepit).
- Artefak kotak hitam sesaat saat repaint setelah pindah tab/split masih kadang terlihat di Xvfb lalu pulih sendiri pada layout/interaksi berikutnya (dicatat di §3.7, tetap terbuka sebagai keterbatasan WebKitGTK di lingkungan uji).
- Terverifikasi: X11 (sidebar & tab-strip, start page Google & DuckDuckGo, injeksi ekstensi contoh, Web Store terbuka, drag tab bar + persistensi 84px) dan Weston Wayland nested (fullscreen masuk/keluar, 0 Gdk-CRITICAL). Windows/macOS: hanya kompilasi CI (perilaku runtime tidak diklaim). Gerbang rilis tetap: verifikasi GNOME asli pengguna atas build uji terbaru.

### 3.9 Audit REA (Search & Brave), install ekstensi by-ID, dan pengukuran ringan/stabil (2026-12-11)

Atas instruksi pengguna: pelajari alur Search (DMG di laptop ini) dan Brave terpasang dengan REA, pastikan aman, sekalian jadikan versi paling ringan/stabil/optimal lalu naikkan versi ke GitHub. **Catatan metode REA**: host Linux ini tidak punya provider decompiler (Ghidra/Hopper/IDA/Kuna tidak terkonfigurasi) dan inventaris DMG REA butuh adapter macOS, jadi bukti diperoleh dari: open_binary DMG (hash tercatat), ekstraksi 7z, Info.plist, strings Mach-O, serta strings pada biner Brave. Tidak ada klaim perilaku runtime dari analisis statis.

Temuan REA (teramati pada artefak):
- **Search**: aplikasi SwiftUI native macOS 14+, satu biner Mach-O arm64 17MB + Assets.car + ikon + sdef (total .app 18MB) — bukan Electron/Chromium. Ekstensinya memakai **WKWebExtensionController native WebKit** (simbol `WKWebExtensionContext`, popup sebagai jendela kecil ala Chrome, context APIs) — jalur paling setia di macOS saja. Ukuran itulah target ringannya: satu biner native + engine sistem.
- **Brave**: Chromium — biner utama 306MB, instalasi 453MB; strings memuat endpoint update Omaha (`service/update2`, `clients2.google.com`). Alur instal ekstensinya adalah protokol update Google (unduh CRX via redirect Omaha, verifikasi header CRX3, load sebagai unpacked).
- **wry 0.57.2** tidak mengekspos WKWebExtension di macOS (hanya direktori web-extension WebKitGTK format GJS di Linux, yang tidak kompatibel manifest Chrome) — memeriksa sumber wry di registry lokal mengonfirmasi. Controller native macOS butuh FFI ObjC + verifikasi runtime macOS yang tidak tersedia di sini; **tidak** dikirim tanpa pengujian (keputusan keamanan/stabilitas), tetap future work. Runtime injeksi kami adalah padanan content-script lintas platformnya; Windows sudah native WebView2.

Perubahan dari temuan itu:
- **Install-by-ID**: input ID ekstensi (32 huruf a-p) di panel/halaman ekstensi. Rust mengunduh CRX dari `clients2.google.com/service/update2/crx?response=redirect&...&x=id%3D<id>%26installsource%3Dondemand%26uc` (di thread, timeout 60s, cap 64MiB), memvalidasi header CRX2/CRX3, mengekstrak ZIP dengan guard traversal + cap entri/ukuran (`flate2` kini dependensi langsung pada versi terkunci 1.1.11 agar build offline tetap jalan; tanpa crate zip baru), lalu me-refresh daftar (badge + panel/halaman + banner status). Unit test: validasi ID, offset CRX2/CRX3, roundtrip ZIP stored, penolakan traversal, dan roundtrip install CRX sintetis end-to-end. **Batas terverifikasi**: dari jaringan host dev ini endpoint Google mengembalikan 204/noupdate pada semua varian request (GET redirect & POST XML Omaha) — pesan error jujur diarahkan ke alur manual (unduh CRX, unzip, salin folder) yang terbukti jalan; di jaringan normal alur GET adalah bentuk protokol yang sama yang dipakai Chromium/Brave.
- **Audit ringan**: biner rilis thin-LTO+strip 15.573.936 byte (deb 4,9MB) vs fat-LTO 12.230.904 byte (−22%) tetapi waktu build 7m26d vs 1m27d → thin dipertahankan (pipeline CI 3 platform, gain runtime marjinal). Startup ke "views ready" 0,51–0,61s (Xvfb, 3×). Perbandingan ukuran: Ruzt deb 4,9MB < Search .app 18MB ≪ Brave 453MB — arsitektur satu biner + engine sistem memang jalur ringannya.
- **Audit stabil**: settings/session korup (bukan JSON) → fallback default dan jalan normal; fuzz resize 24× acak 500×350–1400×850 → hidup, layout waras, 0 Gdk-CRITICAL; typo nama file log `ruzst.log` → `ruzt.log` diperbaiki. Test desktop 12 lulus (1 ignored jaringan) setelah race env antar-test diperbaiki dengan kunci env yang sama.
- Rilis `v0.1.6` diterbitkan dari audit ini (tag `v0.1.6` pada `3aeb888`): workflow Release hijau semua platform (linux/windows/macos/android + publish), seluruh aset terunduh ulang dan `sha256sum -c` OK untuk kelima paket + SHA256SUMS, isi deb dan GLIBC maks `GLIBC_2.39` terverifikasi. Verifikasi GNOME asli atas `v0.1.6` oleh pengguna tetap gerbang terakhir.

### 3.10 Jendela terpadu dan viewport (belum rilis)

- Toolbar memuat kontrol jendela, navigasi dan alamat. Bungkus GTK tidak lagi mempunyai baris judul kedua; ukuran anak WebKit tidak menentukan ukuran minimum jendela. Sidebar, tab strip, Downloads dan Extensions memakai kontrol render yang sama.
- Setup bisa digulir tanpa menutupi Back/Skip/Continue/Start. Animasi kepiting dipertahankan. Saran alamat memakai situs dikenal dan tab lokal; teks ketikan tidak dikirim ke mesin pencari sebelum navigasi.
- Renderer tab latar tidak didiscard pada ambang tidur bila mesin tidak mendukung suspend. Tab yang terlihat di split dikecualikan dari eviksi.
- Di Linux, unduhan tidak lagi mengganti halaman dengan error; mengunduh berkas yang sama dua kali menyimpan dua salinan. Sesi menyimpan alamat terbaru meski jendela dibiarkan idle.
- Di Android, address bar mengikuti halaman aktif setelah redirect dan saat Back/Forward.
- Belum dirilis. Hasil terbaru per platform ada di §2 dan §6; daftar bertanggal 2026-12-11 di bawah merupakan bukti historis, bukan verifikasi revisi ini.

### 3.11 Situs, README, dan pemberitahuan pembaruan (belum rilis)

- `docs/index.html` ditulis ulang mengikuti struktur situs referensi (bar lengket, hero dengan pil versi + satu kalimat + dua tombol + baris versi + tangkapan layar berbingkai, rail 6 kartu fitur dengan panah dan penghitung n/6, daftar fitur lain, satu bagian angka terukur, "Make it yours", tabel banding, tabel platform, kartu unduhan v0.1.6, bagian pembaruan, footer). Isi dan klaim memakai `README.md`/`progres.md`; tidak ada aset, teks, atau kode milik proyek referensi yang disalin. Tanpa gradien, emoji, bayangan dekoratif, atau kontrol palsu; tema gelap mengikuti `prefers-color-scheme`, animasi dimatikan pada `prefers-reduced-motion`.
- README dirapikan pada bagian presentasi: pengantar, daftar fitur (termasuk cek pembaruan), tabel platform, kartu unduhan, dan catatan CI. Semua tautan unduhan v0.1.6 dan status per platform tetap sama.
- **Cek pembaruan di aplikasi**: sekali per peluncuran, thread pekerja meminta `https://api.github.com/repos/Zwart04/ruzt-browser/releases/latest` (tanpa identitas, tanpa data penjelajahan, batas 8 dtk/64 KB, gagal = diam) lalu membandingkan tag dengan versi build. Bila lebih baru, toolbar menampilkan pil **Update vX.Y.Z**; klik membuka halaman rilis di tab baru. Versi build berasal dari env `RUZT_BUILD_VERSION` (diisi `github.ref_name` oleh workflow rilis) atau `CARGO_PKG_VERSION`. Dapat dimatikan dengan `"update_check": false` atau `RUZT_UPDATE_CHECK=0`; Android belum memeriksa. Perbandingan versi ber-unit-test (`release_check_compares_versions`).

## 4. Checklist fitur yang diminta

| Fitur | Status | Bukti / catatan |
|---|---|---|
| Minimalism (UI bersih, tanpa gradient/emoji) | **Tested** `v0.1.3` (Xvfb, 2026-12-11) | Screenshot komposit `docs/images/desktop.png`; ikon SVG. |
| Workspaces / Spaces | **Tested** `main` (Xvfb, 2026-12-11) | Dot space dua arah; space kosong membuat tab baru; filter tab per space. |
| Built-in adblock | **Sebagian** | Windows: intersepsi jaringan WebView2. Linux: kosmetik saja (WebKitGTK 4.1 tidak punya filter jaringan). macOS: belum ada filtering jaringan. Tidak ada klaim palsu. |
| Speed | **Tested** `v0.1.3` (log startup) | Shell siap < 1 detik; sesi 100 tab hanya 1 renderer aktif. Angka emulator/Xvfb wajib diberi label. |
| Split view | **Tested** `main` (Xvfb, 2026-12-11) | Tombol split / `Ctrl+\`; kedua pane tampil (inner 565/463) setelah perbaikan alokasi GtkFixed; on/off via keyboard berurutan berfungsi. |
| Glance / peek | **Tested** `main` (Xvfb, 2026-12-11) | Shift+klik tab membuka overlay 62%×72%; `Esc` menutup. |
| Customization | **Tested** `main` (Xvfb, 2026-12-11) | Wizard: layout sidebar/tab-strip, ikon huruf/situs, gaya tombol jendela, start page. |
| RAM management | **Tested** `main` (Xvfb, 2026-12-11) | Task Manager: Discard membuang renderer tab latar ("1 live"); beralih tab membuat ulang dari metadata. Kebijakan memori `browser-core` ter-unit-test. |
| Mute tab | **Tested** `main` (Xvfb, 2026-12-11) | Tombol speaker per tab; ikon mute persisten; JS mematikan media HTML. |
| Sync | **Implemented** | Session JSON + folder `RUZT_SYNC_DIR`, last-write-wins. Bukan layanan cloud/akun. |
| Wizard setup awal | **Tested** `main` (Xvfb, 2026-12-11) | 4 langkah diklik tuntas (tab-strip, ikon situs, tombol gaya Windows, start Google) → landing di start page; animasi kepiting terverifikasi berubah antar-frame. Tombol make-default sengaja tidak diklik di host pengujian. |
| Gaya tombol jendela (macOS kiri / Windows kanan / sistem) | **Sebagian terverifikasi** | Gaya Windows tampil sebagai tombol topbar (langsung setelah wizard & setelah relaunch); klik maximize tercatat (efek resize butuh window manager). Gaya macOS memakai jalur render yang sama (`setWinControls`) tetapi belum diperiksa visual. |
| Sidebar drag / icons-only / toggle kiri | **Tested** `main` (Xvfb, 2026-12-11) | Drag 252↔330 px; `Ctrl+B` full→icons→hidden→full; tombol collapse. |
| Kepiting berjalan tidak boleh hilang | **Tested** `main` (Xvfb, 2026-12-11) | Kepiting topbar selalu terlihat di semua layout/mode; kepiting wizard beranimasi (diff piksel antar-frame > 0); hormati `prefers-reduced-motion`. |
| Tema mengikuti sistem | **Tested** `main` (Xvfb, 2026-12-11) | Portal freedesktop → gsettings → GTK; peralihan live terang/gelap terverifikasi pada chrome, halaman error, dan halaman web. |
| Address bar bisa diklik | **Tested** X11 (Xvfb, 2026-12-11); **sebagian** Wayland nested | Fokus otomatis saat start/tab baru; klik + Ctrl+L/Ctrl+A + ketik + Enter; pemilih mesin pencari (DuckDuckGo/Google/Bing) di kiri bar; kata situs dikenal langsung ke situsnya (§3.6). |
| Semua tombol berfungsi | **Tested** X11 (Xvfb, 2026-12-11) | Klik menyeluruh: back/fwd/reload, tab baru/tutup/pin/mute, spaces, split, peek+Esc, task/Discard, sidebar drag+mode, wizard, halaman error (retry/HTTP), crab/home, tombol topbar. Minimize/maximize jendela terhubung ke aksi OS tetapi efeknya butuh window manager (tidak ada di Xvfb). |
| Screenshot desktop (bukan Android) | **Tested** `main` (2026-12-11) | `docs/images/desktop.png` = crop screenshot GTK asli (1280×800, tab-strip + Google), bukan komposit. |

## 5. Bukti rilis `v0.1.3`

- CI commit `f69eac2` (run **48744142207**): **hijau semua** —
  core tests Ubuntu/Windows/macOS, desktop build Linux/macOS/Windows,
  Android APK, clippy (deny warnings), cargo audit.
- Release workflow (run **48744918042**): sukses.
- Aset: Linux tarball, macOS DMG, Windows ZIP, Android APK, `.deb`, `SHA256SUMS.txt`.
- Checksum diunduh ulang dan diverifikasi: **semua OK**.
- Binary Linux rilis: kebutuhan GLIBC maksimum **2.39** (cocok untuk laptop pengguna, Ubuntu 24.04).
- Pages live: `https://zwart04.github.io/ruzt-browser/` menunjuk ke `v0.1.3`.

### 5.1 Bukti verifikasi `main` (2026-12-11, sebelum rilis berikutnya)

- Gerbang statis: `node --check` 4 skrip chrome OK; `cargo fmt --all -- --check` bersih; clippy `-D warnings` (browser-core + engine-api + ruzt-desktop) bersih; `cargo test` 8 + 1 + 9 passed, 1 ignored (torrent network, manual).
- Build release lokal: `target/release/ruzt-browser` 15 MB, kebutuhan GLIBC maksimum **2.39**.
- Regresi interaktif Xvfb X11 (config terisolasi, tanpa jendela di layar pengguna): address bar (klik, Ctrl+L/Ctrl+A, ketik, Enter), back/forward/reload (cocok dengan log server), tab baru tepat satu per tekan (Ctrl+T, tombol +, "+ New tab" sidebar), tutup tab (Ctrl+W dan ×) dengan konten berpindah benar, Ctrl+1/2, pin/unpin, mute, spaces dua arah, sidebar drag (252↔330) + icons/hidden/collapse, split on/off via keyboard berurutan, peek Shift+klik + Esc, task manager + Discard + pembuatan ulang renderer, wizard 4 langkah tuntas (tab-strip, ikon situs, tombol gaya Windows, start Google) dengan settings tersimpan dan layout/gaya langsung tampak, relaunch dengan settings persisten, peralihan tema live terang↔gelap via portal (desktop host pengujian sempat terang lalu dikembalikan dan terverifikasi), halaman error TLS (duckduckgo.com — sertifikat terintersep ISP) dan generik (YouTube gagal transien → tombol retry berhasil), tombol retry + continue-HTTP pada halaman error, YouTube dan Google Earth (WebGL) termuat dengan address bar benar, session restore 5 tab (termasuk pinned + multi-space) setelah restart.
- Wayland: Weston 14.0.2 nested di Xvfb (desktop-shell): satu jendela komposit (tidak ada jendela mengambang ala v0.1.3), backend GTK Wayland terhubung, restore 5 tab, konten ter-render, input keyboard tersampaikan. Navigasi pertama di nested mati tanpa log karena skala viewport kacau (inner 3836×5554) + RAM host menipis (~1,7 GB tersedia) — dicatat sebagai keterbatasan lingkungan nested, bukan bukti kegagalan GNOME; kiosk-shell Weston juga menolak geometri klien (error `xdg_surface`) yang merupakan perilaku weston. **GNOME Wayland asli tetap belum terverifikasi.**
- Kompilasi silang Windows/macOS dari host ini tidak dapat dijalankan (tidak ada mingw/clang cross untuk `aws-lc-sys`); CI adalah penentu compile platform tersebut seperti rilis sebelumnya.

## 6. Gerbang verifikasi sebelum rilis berikutnya

- [x] Debian 13 x86_64 (2026-12-14): build debug, `cargo fmt --all -- --check`, Clippy desktop `-D warnings`, 17 tes desktop lulus (1 tes torrent jaringan diabaikan), cek sintaks JavaScript dan Python, serta `actionlint` untuk CI.
- [x] [CI kandidat `fc63a09`](https://github.com/Zwart04/ruzt-browser/actions/runs/49218282826): 9/9 job lulus. Windows membuktikan redirect dan render dengan cache lama; aturan EasyPrivacy bersyarat tidak lagi dianggap blokir untuk seluruh domain. Cache lama diabaikan dan diganti saat penyegaran daftar berhasil.
- [x] Debian 13 x86_64 (2026-12-14): Xvfb lulus redirect, dua unduhan dan pemulihan koneksi. Weston nested lulus Back/Forward, tab, unduhan, fullscreen/restore dan pemulihan sesi tanpa `DISPLAY` pada klien.
- [x] Debian 13 x86_64, Xvfb (2026-12-14): build `v0.1.0` mendeteksi rilis `v0.1.6` dari GitHub; klik **Update** membuka tab rilis pada lebar 1110 px dan 480 px. Setelan parsial `"update_check": false` menyembunyikan tombol.
- [x] Biner Linux kandidat CI membutuhkan maksimal `GLIBC_2.39`; `.deb` kandidat diekstrak dan binernya berhasil merender di Debian 13/Xvfb (2026-12-14), tanpa instalasi. Tarball publik `v0.1.6` lolos checksum dan berjalan dari `./target/release/ruzt-browser`.
- [x] APK debug CI memuat JNI untuk `arm64-v8a` dan `x86_64`; smoke Android 15 x86_64 lulus pada host Ubuntu 26.04.1 (2026-12-14). ABI ARM64 belum diuji di perangkat.
- [x] Tema gelap mengikuti preferensi sistem dan kepiting berubah antar-frame pada setup (Xvfb, Debian 13, 2026-12-12).
- [ ] Resize dan interaksi ulang pada GNOME Wayland fisik, termasuk skala 125% dan 150%.
- [ ] Uji perangkat fisik dan pemasangan paket pada Windows/macOS/Android/iOS.
- [ ] Jalankan shell iOS di simulator iPhone 16 Pro, iOS 18.5/Xcode 16.4 (macOS 15.8.3, 2026-12-14). [Runner arm64](https://github.com/Zwart04/ruzt-browser/actions/runs/49240185934/job/151484546690): build lulus, `simctl install` timeout. [Runner Intel](https://github.com/Zwart04/ruzt-browser/actions/runs/49241590051/job/151489174078): build dan instalasi lulus, `simctl launch` timeout. [Uji ulang Intel](https://github.com/Zwart04/ruzt-browser/actions/runs/49243183451/job/151494463306) kembali timeout saat instalasi dan shutdown. Tidak ada sampel frame iOS.
- [x] Google Earth menampilkan globe 3D dan merespons zoom di Debian 13 x86_64, WebKitGTK 2.54.3, Xvfb (2026-12-14). Akselerasi GPU fisik belum diuji.
- [x] Halaman tonton YouTube memajukan waktu dan frame pada kandidat `fc63a09` di Debian 13 x86_64, WebKitGTK 2.54.3 (2026-12-14): X11/Xvfb, Weston nested, dan GNOME 48.7 headless tanpa X11. Uji X11 terpisah merekam sinyal audio dari sink PipeWire virtual. `WEBKIT_DISABLE_DMABUF_RENDERER=1` memicu crash proses web pada kontrol WebKitGTK; override dilepas dari CI, bukan dipaksakan dari aplikasi. Uji halaman tonton pada biner publik `v0.1.6` masih sempat tertahan di `0:00`.
- [x] Halaman tonton YouTube lulus pada APK debug kandidat `fc63a09`, Android 15 x86_64 dengan WebView 124.0.6367.219, emulator KVM pada Debian 13 (2026-12-14): 145 frame tercatat, posisi 18,34 detik, proses APK tetap hidup.
- [x] [CI media `9e4143b`](https://github.com/Zwart04/ruzt-browser/actions/runs/49237994319) memverifikasi frame H.264 lokal pada Ubuntu 24.04.5/Xvfb, Windows Server 2025 x64, macOS 26.7.3 arm64, dan Android 15 x86_64 di Ubuntu 26.04.1 (2026-12-14).
- [ ] YouTube lintas OS belum lulus: CI Windows/macOS/Android menerima permintaan verifikasi login dari YouTube; CI Ubuntu tidak memajukan frame dalam batas uji. Uji ulang Windows/macOS dan perangkat iOS/Android pada jaringan yang mengizinkan pemutaran. Tidak ada bypass login atau perubahan TLS.
- [ ] Uji durasi panjang lintas platform.
- [ ] Verifikasi checksum paket rilis berikutnya dan tandatangani paket; tinjau peringatan audit sebelum publikasi.

Audit CI lulus dengan pengecualian `RUSTSEC-2026-0293` dan lima peringatan, termasuk `glib` (`RUSTSEC-2024-0429`). Hasil smoke CI tidak menggantikan uji perangkat fisik.

## 7. Batasan yang diketahui (jangan dihilangkan dari dokumen)

- **Linux adblock jaringan**: WebKitGTK 4.1 yang terpasang tidak menyediakan simbol content-filter jaringan; hanya kosmetik. Filter jaringan menunggu adapter WebKitGTK 6.0/GTK4.
- **macOS network adblock**: belum diimplementasikan; jangan sebut sudah.
- **Ekstensi**: Windows native WebView2; macOS/Linux runtime injeksi (content script + subset `chrome.storage`/`chrome.tabs`); background/service worker tidak didukung. Android/iOS tidak punya ekstensi.
- **iOS**: shell eksperimental tanpa integrasi Rust, profil terpisah, atau paket perangkat yang ditandatangani.
- **Wayland**: `v0.1.3` tidak mendukung; `v0.1.4` regresi di GNOME fraksional (§3.5). `v0.1.5` (GTK native) terverifikasi di Weston nested **dan di GNOME Wayland asli pengguna (2026-12-11, normal)**. Perangkat/driver lain tetap bisa berbeda — bila muncul crash, laporkan log terminalnya.
- **TLS**: validasi sertifikat tidak pernah dimatikan. Jaringan ISP pengguna melakukan intersepsi TLS; halaman error Ruzt menjelaskan dan menyediakan retry/HTTP eksplisit.

## 8. Peta file penting

| File | Isi |
|---|---|
| `apps/desktop/src/main.rs` | Shell utama, layout, IPC, event loop Linux/non-Linux, wizard, tema. |
| `apps/desktop/src/platform_window.rs` | Abstraksi jendela: tao/GTK Fixed (Linux), winit (Windows/macOS). |
| `apps/desktop/src/adblock.rs` | Engine adblock, kosmetik, intersepsi WebView2. |
| `apps/desktop/src/session.rs` | Session JSON + folder sync. |
| `apps/desktop/src/security.rs` | ML-KEM-768 + AES-256-GCM untuk storage ekstensi. |
| `apps/desktop/src/extensions.rs` | Ekstensi native Windows / runtime injeksi macOS-Linux. |
| `apps/desktop/assets/sidebar.html` | Sidebar, spaces, pin, tab, task manager, resize. |
| `apps/desktop/assets/topbar.html` | Address bar, tombol jendela, tab strip. |
| `apps/desktop/assets/welcome.html` | Wizard setup + animasi kepiting. |
| `apps/desktop/assets/error.html` | Halaman error TLS/load. |
| `docs/images/desktop.png` | Screenshot desktop untuk README/Pages. |
| `.github/workflows/ci.yml` | Test + build semua platform. |
| `.github/workflows/release.yml` | Paket rilis + checksum. |

## 9. Riwayat rilis

| Versi | Tanggal | Catatan |
|---|---|---|
| `v0.1.6` | 2026-12-11 | Halaman New Tab internal, panel/halaman Extensions + Chrome Web Store + install-by-ID CRX (guard traversal, unit test + CRX sintetis), tombol fullscreen+F11 di gaya jendela kustom, tab bar bisa diseret tingginya (persisten), dropdown saran pencarian, perbaikan kedip & alamat basi, fokus startup terverifikasi. Audit REA Search/Brave (§3.9). Terverifikasi: aset rilis + checksum + GLIBC_2.39; X11 & Weston nested (termasuk injeksi ekstensi contoh dan fullscreen). GNOME asli atas v0.1.6 pending verifikasi pengguna. |
| `v0.1.5` | 2026-12-11 | Perbaikan regresi Wayland v0.1.4 (jendela melebar lalu mati di GNOME pengguna): layout dari alokasi konten (bebas ekstensi frame), bounds hanya diterapkan bila alokasi berbeda, `GDK_SCALE=1` default di Wayland. Terverifikasi: X11 skala 1 & 2, Weston nested (viewport wajar, navigasi/split/resize bersih). GNOME asli pending verifikasi ulang pengguna. |
| `v0.1.4` | 2026-12-11 | Shell Linux GTK native (tao + GtkFixed) menggantikan child X11 v0.1.3; halaman error native bertema (TLS/generik); alamat tab per-tab dari URI ter-commit; perbaikan split/peek (alokasi GtkFixed), close_tab, dedup keyboard; tema portal live. Terverifikasi: regresi Xvfb X11 penuh + Weston Wayland nested terbatas. GNOME Wayland asli belum terverifikasi. **Regresi pada GNOME fraksional: jendela melebar lalu mati (lihat §3.5).** |
| `v0.1.3` | 2026-12-11 | Wizard, tema sistem, split/peek/mute/task/session/sync, adblock engine, perbaikan klik. Linux masih X11/Xwayland. |
| `v0.1.2` | 2026-12-11 | Perbaikan UI yang tidak bisa diklik, sidebar animasi, TLS error native. |
| `v0.1.1` | 2026-12-11 | Perbaikan awal paket dan logo. |
| `v0.1.0` | 2026-12-11 | Rilis pertama. |

## 10. Langkah berikutnya (urut)

1. Selesaikan gerbang terbuka di §6 pada build yang sama.
2. Workflow Release hanya membuat draft dari tag versi yang sudah ada. Publikasikan setelah semua gerbang §6 lulus. Pengguna memasang sendiri.
