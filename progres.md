# Progres Ruzt Browser

**Terakhir diperbarui:** 2026-12-18 (WIB)
**Unduhan pengujian: [Beta 11 · v0.1.10](https://github.com/Zwart04/ruzt-browser/releases/tag/v0.1.10)**, bukan rilis stabil. Tanda tangan penerbit, notarisasi Apple, pengujian perangkat fisik dan ketahanan 24 jam belum lengkap. APK menggunakan kunci debug.

> Dokumen ini adalah papan progres yang jujur. Status hanya boleh naik ke
> **Tested** kalau ada bukti dari lingkungan yang disebutkan. Jangan merilis
> selama checklist §6 belum lulus.

### Kandidat lokal setelah optimasi navigasi · 18 Desember 2026 · belum dirilis

Debian 13.8 x86_64, WebKitGTK 2.54.3, Xvfb 1280×800. Tiga pasangan `tests/compare_linux.py --tabs 3`, Ruzt lebih dulu, Brave Origin 1.101.63. Release opt-level 2 tanpa LTO, satu job. Profil sementara diinisialisasi sebelum restart. Setiap tab memuat kanvas 1920×1080 dan 1.000 paragraf. Laporan dua frame terlihat mengonfirmasi 18 pemuatan dan 12 tampilan kembali tanpa reload. Median [minimum–maksimum], enam sampel per browser untuk Enter dan tutup, tiga untuk metrik lain.

| Metrik | Ruzt | Brave Origin |
|---|---:|---:|
| Restart (ms) | 423,1 [404,5–450,7] | 314,0 [302,7–323,1] |
| Enter (ms) | 90,55 [84,4–93,9] | 99,35 [92,2–133,5] |
| Tutup sampai tab sebelumnya terlihat (ms) | 48,7 [41,0–55,6] | 33,25 [29,9–37,2] |
| CPU kumulatif hingga tab ketiga (detik) | 2,36 [2,33–2,38] | 3,35 [3,33–3,40] |
| CPU idle, 5 detik (% satu inti) | 0,4 [0,2–0,6] | 0,0 [0,0–0,0] |
| PSS satu tab (MiB) | 231,5 [231,3–232,2] | 244,0 [243,7–245,2] |
| PSS tiga tab (MiB) | 358,5 [358,4–358,6] | 349,0 [347,7–350,1] |
| PSS kembali satu tab (MiB) | 237,8 [237,7–238,2] | 255,0 [254,7–255,6] |

Semua proses terbaca, 7 vs 11 pada tiga tab, masing-masing empat renderer. SwapPSS nol. Resolusi CPU 10 ms; nol terukur bukan bukti tanpa kerja. Probe Ruzt terpisah selama 30 detik: 30 ms CPU proses utama dan 70 ms gabungan renderer. Bukan A/B terhadap kode sebelumnya; perubahan waktu antarsesi juga terjadi pada Brave.

Format, Clippy release `-D warnings`, 14 tes core dan 46 desktop lulus, satu DHT publik dilewati. `--daily-startup`, `--daily-features`, `--x11-navigation`, `--restore`, `--private`, `--media`, `--idle-tabs verify` lulus. Tab tengah ditutup tanpa reload, Enter hanya mengubah tab yang muncul. Uji terpisah dengan 1.500 aturan cache: penutupan split dan tiga perpindahan sambil mengubah ukuran jendela lulus. Empat halaman grafis dengan Memory Saver: 665,0 MiB aktif, 297,1 MiB setelah idle 70 detik; formulir, posisi baca dan media tetap utuh.

Belum ada CI untuk perubahan lokal. [CI basis 988ce65](https://github.com/Zwart04/ruzt-browser/actions/runs/50079128753/attempts/2) gagal: [runner macOS arm64 tidak didapat](https://github.com/Zwart04/ruzt-browser/actions/runs/50079128753/job/154406348054). Windows lulus pada percobaan kedua. Pemasang beta dan ketahanan tidak dijalankan pada SHA itu. Versi masih sama dengan Beta 10. Bukti situs publik di bawah berlaku untuk build sebelumnya.

### Desktop biru dan abu netral · 18 Desember 2026 · belum dirilis

- Debian 13.8 x86_64, WebKitGTK 2.54.3, Xvfb 1280×800. Warna terang `#365e9c`, gelap `#9ebffa`, termasuk logo Tab Baru. Pergantian tema dua arah tanpa restart, tab atas, sidebar dan setelan diperiksa dengan piksel. Pembacaan portal berulang diganti sinyal perubahan; bookmark terenkripsi dibaca saat digunakan. Filter disiapkan saat startup dan tetap terpasang sebelum navigasi web.
- Ruzt lokal vs Brave Origin 1.101.63, `tests/compare_linux.py --tabs 3`, release opt-level 2 tanpa LTO, satu job, profil sementara, urutan Ruzt dahulu. Tiga pasangan final, kanvas 1920×1080 dan 1.000 paragraf per tab. Semua 18 pemuatan dan 12 tampilan kembali dikonfirmasi oleh laporan dua frame terlihat, tanpa reload. Median PSS pohon proses (MiB): satu tab 263,1 vs 285,3; tiga tab 386,9 vs 388,2 (rentang 386,6–387,1 vs 386,4–388,7); kembali satu 269,7 vs 303,4. Cakupan 7/7 vs 11/11 proses saat tiga tab, masing-masing empat renderer, SwapPSS 0.
- Median restart 815,5 vs 556,4 ms (3), Enter 195,95 vs 179,5 ms (6), tutup hingga tab sebelumnya terlihat 59,75 vs 44,4 ms (6). CPU kumulatif hingga tab ketiga 4,18 vs 5,47 detik CPU, idle lima detik 0,2% vs 0,0% satu inti (resolusi terbatas). Putaran tiga pasangan sebelum koreksi tema: restart 796,7 vs 583,4 ms, Enter 192,2 vs 184,7 ms, tutup 62,95 vs 44,3 ms, tiga tab 386,5 vs 385,7 MiB, CPU 4,03 vs 5,56 detik, idle 0,6% vs 0,0%. Selisih RAM tiga tab berubah arah dan bukan bukti keunggulan konsisten. Ini bukan ukuran performa situs publik atau daya baterai.
- Situs nyata di executable Ruzt, profil terpisah, tanpa akun: [YouTube](https://www.youtube.com/watch?v=aqz-KE-bpKQ) 78 callback frame konten 1920×1080 dalam 1,433 detik pada build akhir, bukan sekadar pilihan kualitas. [vscode.dev](https://vscode.dev/) menampilkan teks ketikan di dokumen Untitled, tanpa simpan/publikasi. [GitHub](https://github.com/Zwart04/ruzt-browser) menampilkan daftar berkas; [WhatsApp Web](https://web.whatsapp.com/) hanya layar masuk dan opsi nomor telepon; [ChatGPT](https://chatgpt.com/) menampilkan kolom masukan, tanpa prompt. [Shaka Player](https://shaka-project.github.io/shaka-player-release/demo/) tampil, tetapi `navigator.requestMediaKeySystemAccess` tidak tersedia. Pemutaran DRM tidak terverifikasi.
- 14 tes core dan 46 desktop lulus; satu DHT publik dilewati. `--daily-startup`, `--daily-features`, `--x11-navigation`: 100 tab saat restart, privat, unduhan, pintasan, filter, dua ekstensi lokal dan isolasi storage lulus. Enam siklus tiga tab kembali ke dua renderer setiap kali; PSS akhir siklus pertama 276,8 MiB dan keenam 278,9 MiB. Split view, bookmark setelah restart dan perlindungan pustaka tak terbaca lulus. Bukan uji ketahanan panjang.

### Desktop Linux dan pintasan harian · 18 Desember 2026 · belum dirilis

- Debian 13.8 x86_64/Xvfb 1280×800, WebKitGTK 2.54.3 dan Brave Origin 1.101.63. Tiga pasangan baru memakai `tests/compare_linux.py --tabs 3`, pengaturan build dan beban yang sama dengan perbandingan di bawah. Ruzt dijalankan dahulu. Semua 18 pemuatan dan 12 tampilan kembali dikonfirmasi, tanpa reload ketika kembali. Waktu sampai laporan dua frame terlihat, bukan pengukuran piksel pertama. Profil sementara untuk masing-masing browser, inisialisasi profil dikecualikan.
- Median Ruzt vs Brave: restart 471,2 vs 312,3 ms (3), Enter 94,1 vs 105,8 ms (6), tutup tab hingga halaman sebelumnya terlihat 46,15 vs 31,15 ms (6). CPU pohon proses sampai halaman ketiga 2,40 vs 3,35 detik; idle lima detik 0,8% vs 0,0% satu inti. Durasi kedua browser berbeda dari putaran sebelumnya; angka lintas putaran tidak mengisolasi dampak perubahan kode.
- PSS seluruh pohon proses (MiB): satu tab 260,7 vs 276,4; tiga tab 385,7 vs 379,3; setelah kembali satu 267,3 vs 294,1. Semua proses terbaca (7 vs 11 pada tiga tab, masing-masing 4 renderer), SwapPSS 0. Uji Ruzt terpisah dengan Memory Saver aktif: empat tab grafis 688,1 MiB, idle 70 detik 325,1 MiB; tiga tab dimuat ulang dalam 310,5–329,3 ms. Draf, media, posisi baca dan riwayat bertahan.
- 14 tes core dan 44 desktop lulus, satu DHT publik dilewati. `--daily-features`, `--daily-startup`, `--x11-navigation` dan `--idle-tabs verify` lulus: navigasi dan pembatalan, zoom, pencarian teks, bookmark terenkripsi, riwayat, setelan, unduhan, pemulihan 100 tab, mode privat dan kontrol adblock. Pemeriksaan Xvfb tambahan: tombol Stop, Go, klik tengah, tab atas/samping dan tema terang/gelap. Alamat pencarian dan pintasan GitHub diuji dengan jaringan luar diblokir, bukan uji layanan langsung. Belum ada hasil monitor fisik atau platform lain untuk revisi ini.

### Perbandingan lokal di atas `988ce65` · 18 Desember 2026 · belum dirilis

- Debian 13.8 x86_64, Xvfb 1280×800, WebKitGTK 2.54.3 vs Brave Origin 1.101.63. Tiga pasangan berurutan, Ruzt dahulu, profil sementara per pasangan, inisialisasi awal dikecualikan. Ruzt release lokal opt-level 2 tanpa LTO, mode otomatis. Brave tanpa sinkronisasi dan pembaruan komponen. Gunakan `xvfb-run -a dbus-run-session -- python3 -B tests/compare_linux.py target/release/ruzt-browser /opt/brave.com/brave-origin/brave --tabs 3` dengan Xvfb khusus dan profil uji. Pilihan Linux gratis pada dialog awal khusus versi Brave ini.
- Server lokal sama, tiap halaman berisi 1.000 paragraf dan kanvas 1920×1080. Semua tab melaporkan dua frame saat terlihat; saat tab di atasnya ditutup halaman kembali tanpa muat ulang. Median PSS seluruh pohon proses Ruzt vs Brave: satu tab 261,9 vs 279,9 MiB; tiga tab 385,4 vs 380,5 MiB; kembali satu 269,0 vs 290,6 MiB. SwapPSS 0. Tiga tab: 7 vs 11 proses, masing-masing 4 renderer termasuk UI atau cadangan. Bukan tab metadata saja.
- Median restart sampai laporan pertama 790,7 vs 574,0 ms (3); Enter sampai laporan 185,8 vs 185,25 ms (6); tutup sampai halaman sebelumnya terlihat 60,2 vs 43,9 ms (6). CPU kumulatif hingga halaman ketiga 4,20 vs 5,46 detik CPU; idle 5 detik setelah jeda 10 detik 0,2% vs 0,0% satu inti, dibatasi resolusi penghitung. Bukan pengukuran konsumsi daya, situs publik atau performa perangkat fisik.
- Uji Ruzt terpisah, Memory Saver aktif: empat tab grafis 684,1 MiB, setelah 70 detik 328,2 MiB. Tiga halaman perlu dimuat ulang (550,8–566,6 ms); posisi baca, media, draf dan riwayat lulus. Uji startup dan restart 100 tab lulus, termasuk perlindungan sesi dengan ID duplikat atau ruang tidak valid dan pembatalan saran alamat lewat Ctrl+L. 14 tes core dan 42 desktop lulus, satu DHT dilewati.

### Kandidat harian `9050c8f` · 17 Desember 2026 · belum dirilis

- 10 job lulus, installer dan ketahanan dilewati. macOS 26.7.3 arm64 lulus startup privat, pemulihan 100 tab dan H.264 lokal. [Simulator iPhone 17 Pro iOS 26.5](https://github.com/Zwart04/ruzt-browser/actions/runs/50067155349/job/154364498770) lulus setelah pengulangan pada SHA yang sama: 12 navigasi, 9 frame H.264 pada 1 detik dan dua peluncuran privat tanpa data sebelumnya. [Percobaan pertama](https://github.com/Zwart04/ruzt-browser/actions/runs/50067155349/job/154352796592) melewati batas render 20 detik (laporan pertama setelah 33,7 detik). Bukan bukti stabilitas pemakaian panjang.

- [CI](https://github.com/Zwart04/ruzt-browser/actions/runs/50067155349) · [Linux](https://github.com/Zwart04/ruzt-browser/actions/runs/50067155349/job/154352796562) · [artefak x86_64](https://github.com/Zwart04/ruzt-browser/actions/runs/50067155349/artifacts/17124626960). SHA-256 biner `834a79c6eaef0d714f0cdf0aa140ca61217f00574940265c5886e488527af7a8`. Ubuntu 24.04.5, WebKitGTK 2.52.6/Xvfb: 40 tes desktop lulus, satu DHT publik dilewati. Core 11 dan API 1 lulus. Clippy lulus. Audit masih memperingatkan `chrono`, `proc-macro-error` dan `glib` (RUSTSEC-2024-0429).
- Debian 13.8 x86_64/WebKitGTK 2.54.3 dan Ubuntu CI/Xvfb: ketik sejak jendela terlihat, Ctrl+T lalu ketik/Enter atau tempel, Ctrl+L/W/Shift+T, Back/Forward termasuk SPA, tiga unduhan bernama sama, dua draf alamat, draf New Tab, dua ekstensi uji, cookie dan localStorage privat termasuk popup lulus. Tidak ada permintaan tujuan selama jeda sebelum Enter. Satu peluncuran dingin sampai laporan render setelah mengetik langsung: 673,2 ms di Debian dan 3.787,8 ms di CI. Bukan median startup.
- Restart dua kali dengan 100 tab, workspace dan pin terjaga. Weston headless CI lulus pemulihan 100 tab. `--private` dan Ctrl+T di jendela tersebut tidak mengubah berkas sesi biasa. JSON terpotong atau versi lebih baru tidak ditimpa. Setelah proses konten dihentikan, URL bertahan dan Ctrl+R memulihkan halaman tanpa kirim ulang otomatis. Draf formulir bertahan 70 detik di latar pada CI. Isi formulir dan draf alamat **tidak** dipulihkan setelah crash atau restart.
- Pembanding `e549583` vs kandidat, Ubuntu CI/Xvfb, Memory Saver aktif, server lokal, satu pasangan pengujian. Median pintasan ke piksel: buka tab 32,2 vs 32,5 ms (7), tutup 8,6 vs 8,5 ms (7), pindah 8,3 vs 7,9 ms (12), Enter ke warna halaman 144,4 vs 57,5 ms (5, input 35 ms/karakter). Debian/Xvfb dengan fixture sama: Enter 80,7 vs 67,3 ms. Uji terpisah Debian, Enter sampai laporan dua frame (5): ketik cepat 192,8 vs 194,5 ms; tempel langsung 207,3 vs 221,8 ms. Tidak selalu lebih cepat. Renderer tambahan untuk input hilang setelah dibiarkan tanpa submit (2, 3, lalu 2 proses web termasuk UI).
- PSS pohon proses, MiB, `e549583` vs kandidat di Ubuntu CI/Xvfb: satu editor grafis 511,5 vs 509,5; empat aktif 1.246,7 vs 1.259,8; setelah 70 detik idle 741,6 vs 742,5; setelah tiga ditutup 485,7 vs 485,2. Jumlah proses 5/8/6/5, termasuk 2/5/3/2 renderer; SwapPSS 0 pada keduanya. Dua tab yang dilepas tampil kembali dalam 374,2 dan 381,8 ms. Bukan bukti penghematan RAM.
- Debian/Xvfb: repositori GitHub publik dan Rust Book tampil, kode multibaris di `contenteditable` bertahan saat pindah tab, Fetch lokal menerima tiga potongan data. Tempel GTK dan `text/plain` lulus; hanya `UTF8_STRING` dari xclip gagal di editor, juga di pembanding. H.264 lokal 13 frame dalam satu detik. CI memblokir skrip dan iframe iklan pihak ketiga tanpa memblokir kontrol biasa dan pihak pertama. Windows Server 2025 x64 dan emulator Android 15 x86_64 lulus navigasi serta H.264 lokal. Belum ada bukti login, layanan AI nyata, DRM, YouTube langsung, perangkat fisik atau ketahanan 24 jam. Ekstensi injeksi bukan isolasi penuh; sinkronisasi hanya folder, penulis terakhir menang.

### Kandidat Linux `e549583` · 17 Desember 2026 · belum dirilis

- [CI](https://github.com/Zwart04/ruzt-browser/actions/runs/50027947122): 10 job lulus setelah pengulangan simulator iOS. 39 tes desktop lulus, satu dilewati, 11 tes core lulus. X11, Wayland headless, Windows, macOS, Android emulator dan iOS simulator; bukan uji perangkat fisik, installer, atau ketahanan 24 jam.
- [Pembanding `fc01813` dan kandidat](https://github.com/Zwart04/ruzt-browser/actions/runs/50027947122/attempts/1), Ubuntu 24.04/Xvfb: median Ctrl+T sampai warna New Tab tampil 218,4 vs 23,7 ms (7); pindah tab 7,3 vs 7,0 ms (12); Enter sampai halaman lokal tampil 22,5 vs 124,8 ms (5). Satu tab situs ditambah New Tab kosong: 466,6 vs 352,6 MiB PSS, 6 vs 5 proses. Input awal bisa menyiapkan satu renderer situs terpisah; navigasi tidak dimulai sebelum dikirim.
- Debian 13/Xvfb WebKitGTK 2.54.3, median tiga profil baru per versi dengan satu halaman aktif: artikel sintetis dengan iframe iklan 297,8 vs 260,1 MiB PSS, widget normal tetap dimuat. Editor grafis tanpa iklan 329,2 vs 329,1 MiB, tidak ada penghematan berarti. Ctrl+T, ketik alamat lokal setelah 120 ms, Enter sampai laporan render: 713,5 vs 721,8 ms (7). Draf, Back/Forward dan isolasi privat lulus. Tidak ada klaim seluruh situs lebih cepat.

### Kandidat Linux `fc01813` · 17 Desember 2026 · belum dirilis

- [Perbandingan Beta 10 dan kandidat](https://github.com/Zwart04/ruzt-browser/actions/runs/50012723803/attempts/1), Ubuntu 24.04/Xvfb, Memory Saver aktif di keduanya, satu pasangan pengukuran PSS seluruh proses. Empat tab grafis setelah dimuat 1.273,1 vs 1.274,5 MiB; setelah 70 detik tanpa interaksi 1.248,4 vs 752,9 MiB (8 vs 6 proses). Dua halaman dimuat ulang dalam 392,7 dan 392,1 ms dari server lokal. Back/Forward dan draf yang diuji sebelum serta sesudah idle lulus. Bukan pengurangan RAM saat semua halaman dipakai bersamaan.
- Debian 13/Xvfb, WebKitGTK 2.54.3: median dari pintasan ke perubahan piksel Beta 10 vs kandidat: buka tab 328,5 vs 331,5 ms (7), tutup 19,8 vs 19,4 ms (7), pindah 18,2 vs 19,0 ms (12). [Speedometer 3.1](https://browserbench.org/Speedometer3.1/) pada revisi `892f8f8`, Ryzen 5 5500U, profil baru, 10 iterasi standar: 7,30 ± 0,53. Satu sesi virtual dengan beban latar, bukan skor rilis final.
- Daftar aktual menghasilkan 5.202 domain pihak ketiga dan 312 pengecualian CSS di cache lokal. Uji server memeriksa blokir sebelum jaringan, skrip biasa dan pihak pertama, serta iklan dinamis. Hanya sebagian sintaks filter yang didukung. Tidak setara seluruh Brave Shields.
- 39 tes desktop lulus, satu dilewati, 11 tes core lulus. Sembilan job CI lulus; simulator iOS dibatalkan dua kali tanpa menjalankan langkah uji. Ketahanan 24 jam dan perangkat fisik belum diuji pada kandidat ini.

### Kandidat desktop `f178f62` · 17 Desember 2026 · belum dirilis

- [CI](https://github.com/Zwart04/ruzt-browser/actions/runs/49993594613): 10 job lulus setelah pengulangan H.264 simulator iOS. Linux, macOS, Windows, emulator Android dan simulator iOS; 38 tes desktop lulus, satu dilewati. Bukan uji ketahanan atau installer.
- Debian 13/Xvfb: setup dengan tab lama dan tanpa penanda selesai, pencarian `bahasa` setelah Escape, pemilih kategori pada 480 × 360, terjemahan Example Domain menjadi Contoh Domain di tab baru tanpa mengubah default Inggris. Task Manager tidak menawarkan pembuangan setup atau draf New Tab.
- Median tiga pengukuran PSS pohon proses, Beta 10 vs kandidat: Debian 13/Xvfb, 100 tab tersimpan dari satu origin dengan ikon 2.705 byte, satu dimuat: 275,8 vs 273,5 MiB. Ubuntu 24.04/Xvfb, workspace 100 tab: 366,5 vs 365,8 MiB; satu tab grafis: 502,9 vs 503,1 MiB; empat: 1.281,6 vs 1.285,3 MiB; setelah tiga ditutup: 506,1 vs 506,4 MiB. Tidak ada bukti penghematan halaman grafis.

### Beta 10 · 17 Desember 2026 · `c86f460`

- [CI](https://github.com/Zwart04/ruzt-browser/actions/runs/49974564185): 13 job lulus setelah pengulangan Android 15 emulator (UIAutomator berhenti 137) dan iOS 26.5 simulator (laporan frame H.264 dan startup simulator). iOS akhirnya menampilkan 10 frame dalam satu detik. Instalasi, render dan uninstall DEB Ubuntu 24.04 dan Setup Windows x64 lulus; DMG Apple Silicon lulus verifikasi, penyalinan dan peluncuran. Debian 13/Xvfb menjalankan isi DEB tanpa instalasi. SHA-256 keempat installer publik cocok.
- [RAM](https://github.com/Zwart04/ruzt-browser/actions/runs/49974564185/attempts/1) Ubuntu 24.04/Xvfb, median PSS tiga pengulangan per versi, Beta 9 dibanding Beta 10: 100 tab tersimpan dengan satu halaman dimuat 383,1 vs 364,8 MiB; empat tab grafis 1.292,4 vs 1.280,2 MiB; satu tab grafis 502,9 vs 503,0 MiB. Bukan hasil ketahanan 24 jam.
- 37 tes desktop lulus, satu dilewati. Audit dependensi lulus dengan peringatan `chrono`, `proc-macro-error` dan `glib` (RUSTSEC-2024-0429). Tidak ada installer iOS.

### Kandidat `b0a4901` · 17 Desember 2026 · sebelum Beta 10

- [CI](https://github.com/Zwart04/ruzt-browser/actions/runs/49968793984): 10 job lulus setelah pengulangan. Linux X11/Weston, Windows WebView2, macOS WKWebView, Android 15 emulator dan iOS 26.5 simulator. 37 tes desktop lulus, satu dilewati. iOS sempat melampaui tenggat render awal (25,5 detik), lalu lulus 12 navigasi, H.264 dan isolasi penyimpanan. Belum membuktikan kestabilan perangkat fisik. Installer dan ketahanan 24 jam tidak dijalankan.
- [Uji berpasangan](https://github.com/Zwart04/ruzt-browser/actions/runs/49968793984/attempts/1) di Ubuntu 24.04/Xvfb: median tiga sampel PSS pohon proses, Beta 9 vs kandidat. Workspace 100 tab dengan URL panjang, hanya satu dimuat: 384,1 vs 365,2 MiB. Satu halaman grafis: 503,4 vs 503,0 MiB; empat: 1.292,9 vs 1.280,4 MiB; setelah tiga ditutup: 506,7 vs 506,2 MiB. SwapPSS nol. Selisih untuk halaman berat bervariasi antar-run.
- Tampilan desktop `9445193` (tidak berubah di `b0a4901`): Debian 13/Xvfb, WebKitGTK 2.54.3, tema terang dan gelap, jendela 480×360, setup, New Tab, pengiriman alamat lokal, siklus sidebar dan buka ulang Task Manager. Animasi kepiting berhenti setelah sambutan.

### Beta 9 · 17 Desember 2026 · berdasarkan `fbb4fba`

- [CI aplikasi](https://github.com/Zwart04/ruzt-browser/actions/runs/49806668060): startup privat dan redirect pada WebKitGTK, WebView2 dan WKWebView macOS. Ubuntu 24.04/Xvfb: 35 tes desktop lulus, satu dilewati; cookie, localStorage, popup privat, pengecualian CSS ekstensi dan pemulihan sesi lulus. Android 15 emulator: navigasi, H.264, pemulihan tab dan Activity. Simulator iPhone 17 Pro iOS 26.5: dua peluncuran privat tanpa data origin sebelumnya. Bukan bukti perangkat fisik.
- Debian 13, WebKitGTK 2.54.3, Xvfb: aturan popup diblokir lalu direset, perubahan kontrol kamera/mikrofon tersimpan; perangkat tangkap tidak diuji. Satu sampel PSS seluruh proses untuk halaman lokal: 277,4 MiB (5 proses), 354,9 MiB dengan satu tab privat tambahan (6), 298,7 MiB setelah ditutup (5). SwapPSS nol. Bukan bukti penghematan atau kebocoran jangka panjang.
- Uji Xvfb `fbb4fba` berhenti saat layanan dihentikan pukul 21.50 WIB setelah sekitar 74 menit, bukan 24 jam. PSS awal 270,5 MiB; setelah penutupan tab terakhir yang terukur, 305,0 MiB (5 proses). Mode privat Android, isolasi penuh ekstensi dan service worker ekstensi WebKit belum tersedia.

### Kandidat `7240533` · 16 Desember 2026 · belum dirilis

- [CI](https://github.com/Zwart04/ruzt-browser/actions/runs/49798725363): 10 job lulus. Windows WebView2, macOS WKWebView, Linux WebKitGTK, Android 15 emulator dan simulator iOS menjalankan uji aplikasi. Installer dan ketahanan Linux tidak dijalankan.
- Debian 13/Xvfb, WebKitGTK 2.54.3: menu keyboard, pintasan Workspaces, pencarian halaman, bookmark setelah restart, buka kembali tab tertutup, hapus riwayat sesi dan panel 480 px. Setelah menghapus riwayat, ketiga percobaan mengetik `performance` lengkap. Enter lalu Spasi mengubah dan menyimpan Memory Saver.
- Android 15 emulator: pemulihan halaman aktif dan ukuran teks 125% setelah Activity dibuat ulang. Pemulihan menyimpan alamat dan judul dalam batas ukuran, bukan isi formulir atau seluruh riwayat Back. Interaksi tiap menu di perangkat fisik, Windows, macOS dan iOS belum terverifikasi. Pencarian dalam halaman desktop melalui menu baru hanya tersedia di Linux.

### Kandidat `0bf3b30` · 15 Desember 2026 · belum dirilis

- [Ubuntu 24.04/Xvfb](https://github.com/Zwart04/ruzt-browser/actions/runs/49556322709/job/152583750118): median tiga pengukuran per versi, urutan ABBAAB, PSS seluruh pohon proses, SwapPSS nol. Beta 8 / kandidat: satu tab grafis 503,1 / 502,8 MiB; empat tab 1.323,3 / 1.291,6 MiB (11 / 8 proses); dua detik setelah kembali ke satu tab 506,6 / 506,1 MiB (5 proses). Setiap halaman memuat raster 48 MiB, empat kanvas dan 3.000 elemen. Tidak membuktikan penghematan satu tab atau ketahanan 24 jam.
- [CI kandidat](https://github.com/Zwart04/ruzt-browser/actions/runs/49556322709): tiga unduhan dari dua tab, pemulihan 100 tab di X11 dan Weston headless, navigasi dan H.264 desktop lulus. Android 15 emulator melepas dan memulihkan tab paling lama tidak dipakai dengan viewport awal 412×548. Windows dan macOS lulus pada runner GitHub. Uji iOS simulator [lulus sebelum perubahan khusus Android](https://github.com/Zwart04/ruzt-browser/actions/runs/49553149289/job/152572542576). Perangkat fisik belum diuji.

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
| **iOS** | **Tested terbatas**, simulator iPhone 17 Pro, iOS 26.5, macOS 26.7.3 arm64 CI (2026-12-14): aplikasi diluncurkan, halaman dirender dan H.264 lokal diputar. Perangkat fisik dan YouTube belum diuji. |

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
| Built-in adblock | **Sebagian** | Windows: WebView2. Linux: filter jaringan pihak ketiga terbatas dan kosmetik. macOS: kosmetik. Tidak ada jaminan lolos deteksi. |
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

### Prarilis uji `d5d110d` · 15 Desember 2026

- [CI](https://github.com/Zwart04/ruzt-browser/actions/runs/49511522123): 10 job lulus. Ubuntu 24.04/Xvfb: 32 tes desktop lulus, satu diabaikan. H.264 lokal dan navigasi lulus. Uji ketahanan tidak dijalankan pada revisi ini. [Uji 1 jam `ad597f8`](https://github.com/Zwart04/ruzt-browser/actions/runs/49497464638/job/152381962759) bukan bukti untuk beta.
- [Uji editor grafis](https://github.com/Zwart04/ruzt-browser/actions/runs/49511522123/job/152427216635): empat halaman berurutan dalam satu tab, masing-masing empat kanvas 2048×1536, raster 48 MiB dan 3.000 paragraf. PSS otomatis / Memory Saver di halaman keempat: 556,6 / 556,4 MiB; setelah Back dan Forward: 565,0 / 563,7 MiB. SwapPSS nol. Kedua mode memuat ulang halaman, sehingga tidak ada bukti penghematan signifikan pada beban ini.
- Debian 13/Xvfb: pengaturan terang/gelap dan persistensi Memory Saver lulus. Video YouTube mencapai 55 frame pada 3,66 detik. SHA-256 biner Linux sama dengan artefak beta. [Android 15 x86_64](https://github.com/Zwart04/ruzt-browser/actions/runs/49511522123/job/152427216583): toolbar gelap RGB 23/23/26 dan terang 247/247/248, riwayat dan tab bertahan.
- Khusus pengujian. Tidak ada tanda tangan produksi, uji fisik atau hasil 24 jam. Tiga peringatan audit tetap terbuka. Rilis stabil ditahan.

### Kandidat `1e6f4fc` · 15 Desember 2026

- [CI](https://github.com/Zwart04/ruzt-browser/actions/runs/49500925802): 10 job lulus, termasuk 32 tes desktop (satu dilewati). Ubuntu 24.04/Xvfb: renderer New Tab kosong dilepas saat tersembunyi, tab bisa dibuka kembali, draf dan riwayat Forward bertahan. Pemulihan 100 tab, unduhan, pemblokiran jaringan dan H.264 lokal lulus. Job ketahanan tidak dijalankan untuk revisi ini.
- [Uji A/B](https://github.com/Zwart04/ruzt-browser/actions/runs/49502515617), Ubuntu 24.04/Xvfb, biner CI `ad597f8` dan `1e6f4fc`, urutan ABBAAB. Median PSS pohon proses (MiB) tiga pengulangan per versi, SwapPSS nol: situs lokal 355,6 / 356,1; tiga New Tab tambahan, satu aktif 750,2 / 483,7; kembali ke situs tanpa menutup tab 748,7 / 358,4; split 864,2 / 603,3; setelah ditutup 359,4 / 360,5. Penghematan berlaku untuk tab kosong, bukan situs aktif. Uji kontinu dan perangkat fisik tetap terbuka. Tidak ada rilis.
### Kandidat `ad597f8` · 15 Desember 2026

- [CI cabang verifikasi](https://github.com/Zwart04/ruzt-browser/actions/runs/49497464638): 10 job nonketahanan lulus, termasuk desktop Linux/Windows/macOS, emulator Android, simulator iOS, Clippy dan audit. [Linux](https://github.com/Zwart04/ruzt-browser/actions/runs/49497464638/job/152379044186) lulus 32 tes desktop, satu tes diabaikan. Pemulihan 100 tab, video H.264, isolasi penyimpanan ekstensi dan pemblokiran jaringan lulus. Ini bukan bukti instalasi fisik.
- Debian 13 x86_64, Xvfb 1280×800, biner CI, profil sementara dengan 22.000 domain kosmetik sintetis. Tiga pengulangan per biner, urutan ABBAAB. Median PSS pohon proses lima detik setelah render awal / empat tab / kembali ke satu tab: `e416a1c` 268,6 / 467,1 / 275,8 MiB; `ad597f8` 279,2 / 464,6 / 275,3 MiB. Jumlah proses 5 / 11 / 5 dan SwapPSS nol. Variasi antarpercobaan besar; belum ada penghematan menyeluruh yang terbukti. Model cache WebKit eksperimental `3d5fa19` tidak dipertahankan.
- [Pages](https://github.com/Zwart04/ruzt-browser/actions/runs/49498386615) berhasil. [CI kode lama di main](https://github.com/Zwart04/ruzt-browser/actions/runs/49498386623) gagal pada render awal Linux/Windows dan pembacaan UI Android. Jangan gunakan hasil kandidat sebagai status main.
- [Audit kandidat](https://github.com/Zwart04/ruzt-browser/actions/runs/49497464638/job/152379044444): tiga peringatan (`RUSTSEC-2026-0543`, `RUSTSEC-2024-0370`, `RUSTSEC-2024-0429`). Penandatanganan produksi, pengujian fisik dan ketahanan 24 jam belum lulus.

### Riwayat pengujian

- [x] [Kandidat `e416a1c`](https://github.com/Zwart04/ruzt-browser/actions/runs/49491403440), 2026-12-15: 10 job lulus, ketahanan tidak dijalankan. Ubuntu/Xvfb: 32 tes desktop lulus, DHT publik dilewati. WebKitGTK memblokir skrip iklan pihak ketiga, membiarkan dua skrip kontrol dan menyembunyikan iklan dinamis; PNG dokumen 2.400 px lulus. Windows dan macOS lulus smoke, bukan bukti kesetaraan fitur.
- [x] Debian 13 x86_64/Xvfb WebKitGTK 2.54.3, 2026-12-15: setup, animasi, New Tab, pencarian Settings, zoom 110%, tampilan sempit dan konfirmasi terjemahan Example Domain ke Bahasa Indonesia. Median tiga sampel PSS satu halaman lokal setelah 5 detik: `2e566ae` 277,2 MiB, `e416a1c` 279,2 MiB; lima proses dan SwapPSS nol. Bukan pengukuran idle satu jam. YouTube: sesi uji dibatasi 650 MiB terkena OOM; batas 1.100 MiB lulus 23 frame pada 1,93 detik.
- [ ] Ekspor PNG penuh hanya Linux. Retensi jangka panjang, pengujian perangkat fisik, layanan terjemahan untuk situs lain dan penandatanganan produksi belum terverifikasi.

- [x] [CI `a740506`](https://github.com/Zwart04/ruzt-browser/actions/runs/49308102516) (2026-12-14): 10/10 job lulus setelah tes core macOS yang tidak mendapat runner dijalankan ulang. Dua belas navigasi dokumen lokal berurutan dan video H.264 lulus di Ubuntu 24.04.5/Xvfb, Windows Server 2025, macOS 26.7.3, emulator Android 15 x86_64 pada Ubuntu 26.04.1, dan simulator iPhone 17 Pro iOS 26.5 pada macOS 26.7.3 arm64. Ketiga desktop memulihkan 100 tab, workspace aktif dan pin. Ini uji singkat, bukan uji perangkat fisik atau pemakaian panjang.
- [x] Biner Linux dari CI yang sama, Debian 13 x86_64 (2026-12-14): favicon khusus, workspace, pencarian Bing dan pemulihan pin lulus pada Xvfb dan Weston nested; YouTube pada Xvfb mencapai 1,38 detik dengan 20 frame.

- [x] Revisi lokal setelah `4e1baff`, Debian 13 x86_64, WebKitGTK 2.54.3 (2026-12-14), Xvfb dan Weston 14 nested: favicon SVG dari halaman, nama duplikat ditolak, buat/ganti nama workspace, pencarian New Tab dengan Bing, URL langsung serta pin lama setelah restart lulus. Xvfb juga lulus perubahan tampilan, navigasi, dua unduhan, H.264 dan YouTube (16 frame, 2,28 detik). `cargo fmt`, Clippy dan 25 tes desktop lulus, satu tes torrent DHT dilewati.
- [x] Xvfb, Debian 13 x86_64 (2026-12-14), debug satu halaman lokal: 30 kali buka/tutup panel dan tiga siklus idle 36 detik. Setelah pembukaan pertama, jumlah proses tetap 8, sebelumnya naik dari 8 menjadi 11. PSS saat dibuka ulang terakhir 226,2 MiB. Bukan bukti stabilitas jangka panjang.
- [ ] Google, GitHub, Wikipedia, Mozilla, Google Earth dan YouTube memuat halaman dan ikon di Xvfb. DuckDuckGo ditolak karena jaringan memberi sertifikat `internetbaik.telkomsel.com`; `curl` juga menolak nama host. Uji ulang melalui jaringan dengan sertifikat valid. Interaksi visual workspace di Windows/macOS belum diuji.

- [x] [Kandidat `4e1baff`, 10/10 job](https://github.com/Zwart04/ruzt-browser/actions/runs/49297459913), 2026-12-14: render dan H.264 lokal di Ubuntu 24.04.5/Xvfb, Windows Server 2025, macOS 26.7.3, emulator Android 15 x86_64 (Ubuntu 26.04.1) dan simulator iPhone 17 Pro iOS 26.5 (macOS 26.7.3 arm64). Ubuntu juga memeriksa ketikan langsung setelah Ctrl+T dan penyimpanan dua ekstensi. 23 tes desktop dan 10 tes core/API lulus; uji torrent DHT publik tidak dijalankan.
- [ ] Rilis ditahan: verifikasi UI fisik, pemutaran panjang dan batas keamanan ekstensi masih terbuka. Tinjau tiga peringatan dependensi (lihat `SECURITY.md`).

- [x] Debian 13 x86_64 (2026-12-14): build debug, `cargo fmt --all -- --check`, Clippy desktop `-D warnings`, 17 tes desktop lulus (1 tes torrent jaringan diabaikan), cek sintaks JavaScript dan Python, serta `actionlint` untuk CI.
- [x] [CI kandidat `fc63a09`](https://github.com/Zwart04/ruzt-browser/actions/runs/49218282826): 9/9 job lulus. Windows membuktikan redirect dan render dengan cache lama; aturan EasyPrivacy bersyarat tidak lagi dianggap blokir untuk seluruh domain. Cache lama diabaikan dan diganti saat penyegaran daftar berhasil.
- [x] Debian 13 x86_64 (2026-12-14): Xvfb lulus redirect, dua unduhan dan pemulihan koneksi. Weston nested lulus Back/Forward, tab, unduhan, fullscreen/restore dan pemulihan sesi tanpa `DISPLAY` pada klien.
- [x] Debian 13 x86_64, Xvfb (2026-12-14): build `v0.1.0` mendeteksi rilis `v0.1.6` dari GitHub; klik **Update** membuka tab rilis pada lebar 1110 px dan 480 px. Setelan parsial `"update_check": false` menyembunyikan tombol.
- [x] Biner Linux kandidat CI membutuhkan maksimal `GLIBC_2.39`; `.deb` kandidat diekstrak dan binernya berhasil merender di Debian 13/Xvfb (2026-12-14), tanpa instalasi. Tarball publik `v0.1.6` lolos checksum dan berjalan dari `./target/release/ruzt-browser`.
- [x] APK debug CI memuat JNI untuk `arm64-v8a` dan `x86_64`; smoke Android 15 x86_64 lulus pada host Ubuntu 26.04.1 (2026-12-14). ABI ARM64 belum diuji di perangkat.
- [x] Tema gelap mengikuti preferensi sistem dan kepiting berubah antar-frame pada setup (Xvfb, Debian 13, 2026-12-12).
- [x] Build debug `0.1.7`, Debian 13 x86_64, WebKitGTK 2.54.3 (2026-12-14): Xvfb membuktikan setup gelap dengan animasi kepiting, Google pada profil baru, tab lama tetap utuh, dan penggantian mesin pencari tersimpan setelah restart. Menu dua titik dan Settings bisa diklik di Xvfb (termasuk lebar 480 px) dan Weston 14.0.2 nested dengan klien tanpa `DISPLAY`. Respons awal yang ditunda mempertahankan warna tema sampai situs menampilkan warnanya sendiri. Perubahan UI ini belum diuji di Windows/macOS atau GNOME fisik.
- [x] Audit debug `0.1.7`, Debian 13 x86_64/WebKitGTK 2.54.3 (2026-12-14): pada X11/Xvfb dan Weston 14.0.2 nested, setup tetap beranimasi, tab tersimpan utuh, Settings dapat dioperasikan dengan keyboard, dan klik pane split mengalihkan fokus tanpa menukar posisi. X11 juga lulus menu 480 px, Back/Forward dari New Tab dan perubahan URL satu dokumen, Reload pada URL yang sebelumnya gagal, serta dua unduhan tanpa mengganti halaman. Video lokal H.264 dan halaman tonton YouTube memajukan frame. `cargo fmt`, Clippy `-D warnings`, cek sintaks, dan 20 tes desktop lulus (1 tes torrent jaringan diabaikan). UI revisi ini belum diuji di Windows/macOS atau GNOME fisik.
- [ ] Resize dan interaksi ulang pada GNOME Wayland fisik, termasuk skala 125% dan 150%.
- [ ] Uji perangkat fisik dan pemasangan paket pada Windows/macOS/Android/iOS.
- [x] [CI iOS](https://github.com/Zwart04/ruzt-browser/actions/runs/49292894064/job/151664650646), 2026-12-14: simulator iPhone 17 Pro, iOS 26.5/Xcode 26.6 pada macOS 26.7.3 arm64. Render 402×690, 9 frame H.264 pada detik 1.00. [Timeout simulator iOS 18.5](https://github.com/Zwart04/ruzt-browser/actions/runs/49243183451/job/151494463306) tetap bukti untuk lingkungan lama, bukan hasil iOS 26.5.
- [x] [CI `bde1dd6`](https://github.com/Zwart04/ruzt-browser/actions/runs/49292894064), 2026-12-14: 10/10 job lulus. Video uji lokal melaju di Ubuntu 24.04.5/Xvfb, Windows Server 2025 x64, macOS 26.7.3 arm64, Android 15 x86_64 (emulator di Ubuntu 26.04.1) dan simulator iOS. Android juga lulus perubahan mesin pencari, tautan, tab, Back/Forward dan JNI. Uji ini tidak mencakup YouTube langsung di runner.
- [x] `4e1baff`, Debian 13 x86_64, WebKitGTK 2.54.3 (2026-12-14): menu kanan dan tiga ikon toolbar tidak memindah tab kiri pada Xvfb dan Weston 14 nested. Tab pin tetap dapat dipilih; mode ikon, tersembunyi, penuh, Escape, fokus split, penolakan URL salah dan ketik segera setelah tab baru lulus. Dua lampiran tersimpan utuh dengan nama berbeda. Dua ekstensi uji membaca nilai masing-masing tanpa mengekspos `chrome.storage` ke halaman. Hasil ini bukan bukti isolasi penuh.
- [x] Xvfb, Debian 13 x86_64 (2026-12-14): biner dari `.deb` debug yang diekstrak tanpa instalasi menerima magnet v1 lewat panel Downloads; 81.920 byte hasil transfer sama persis dengan sumber acak di peer libtorrent lokal. Belum menguji DHT publik atau unduhan besar. YouTube di Xvfb maju 12 frame pada posisi 1,76 detik; uji sebelumnya sempat timeout. Belum lolos uji pemutaran panjang.
- [x] Pengukuran singkat proses beserta turunannya, debug `4e1baff` dengan satu halaman lokal di Xvfb Debian 13 (2026-12-14): PSS 387,0 MiB saat awal, 409,8 MiB setelah 30 buka/tutup, 248,3 MiB setelah 38 detik diam, 290,5 MiB setelah panel dibuka kembali. Host mengalami tekanan RAM. Bukan angka rilis atau bukti bebas kebocoran.
- [x] Google Earth menampilkan globe 3D dan merespons zoom di Debian 13 x86_64, WebKitGTK 2.54.3, Xvfb (2026-12-14). Akselerasi GPU fisik belum diuji.
- [x] Halaman tonton YouTube memajukan waktu dan frame pada kandidat `fc63a09` di Debian 13 x86_64, WebKitGTK 2.54.3 (2026-12-14): X11/Xvfb, Weston nested, dan GNOME 48.7 headless tanpa X11. Uji X11 terpisah merekam sinyal audio dari sink PipeWire virtual. `WEBKIT_DISABLE_DMABUF_RENDERER=1` memicu crash proses web pada kontrol WebKitGTK; override dilepas dari CI, bukan dipaksakan dari aplikasi. Uji halaman tonton pada biner publik `v0.1.6` masih sempat tertahan di `0:00`.
- [x] Halaman tonton YouTube lulus pada APK debug kandidat `fc63a09`, Android 15 x86_64 dengan WebView 124.0.6367.219, emulator KVM pada Debian 13 (2026-12-14): 145 frame tercatat, posisi 18,34 detik, proses APK tetap hidup.
- [x] [CI media `9e4143b`](https://github.com/Zwart04/ruzt-browser/actions/runs/49237994319) memverifikasi frame H.264 lokal pada Ubuntu 24.04.5/Xvfb, Windows Server 2025 x64, macOS 26.7.3 arm64, dan Android 15 x86_64 di Ubuntu 26.04.1 (2026-12-14).
- [ ] YouTube lintas OS belum lulus: CI Windows/macOS/Android menerima permintaan verifikasi login dari YouTube; CI Ubuntu tidak memajukan frame dalam batas uji. Uji ulang Windows/macOS dan perangkat iOS/Android pada jaringan yang mengizinkan pemutaran. Tidak ada bypass login atau perubahan TLS.
- [ ] Uji durasi panjang lintas platform.
- [x] 2026-12-14, Debian 13 x86_64/Xvfb, WebKitGTK 2.54.3: `a740506` bertambah dari 7 ke 37 proses setelah 5 siklus tiga tab tambahan, video dan navigasi lokal. PSS awal 382,9 MiB; akhir 945,3 MiB ditambah SwapPSS 180,3 MiB. `cee8c0c` memutus retensi IPC GTK. Uji penutupan renderer lulus.
- [x] [Ketahanan Linux `f0fec09`](https://github.com/Zwart04/ruzt-browser/actions/runs/49320390610/job/151765148891), Ubuntu 24.04/Xvfb, 2026-12-14: 60 menit idle satu tab lokal (PSS 557,1–558,2 MiB), lalu 30 siklus masing-masing membuka tiga tab, memutar H.264 lokal, menutup ketiganya dan memuat ulang tab awal. Empat tab: 13 proses, 1.048,7–1.116,6 MiB sebelum video. Setelah penutupan selalu 7 proses. SwapPSS 0 pada 121 sampel.
- `f0fec09`: PSS satu tab lima detik setelah muat ulang naik dari 608,7 ke 667,8 MiB (siklus 1–30). Workflow gagal saat pembersihan profil Windows (`WinError 32`); core macOS dibatalkan. [CI `e2d5157`](https://github.com/Zwart04/ruzt-browser/actions/runs/49321515022) lulus 10/10 setelah pengulangan, tanpa uji ketahanan.
- [x] [CI `6ac31f9`](https://github.com/Zwart04/ruzt-browser/actions/runs/49438311216), 2026-12-15, 11/11 lulus. [Ubuntu 24.04/Xvfb](https://github.com/Zwart04/ruzt-browser/actions/runs/49438311216/job/152183450630): 126 sampel PSS, SwapPSS selalu nol. Idle satu jam 498,4–499,3 MiB, empat tab 992,1–1.031,9 MiB. Setelah 30 siklus H.264 lokal dan penutupan tab, selalu kembali ke 5 proses, PSS 547,1–579,5 MiB. Lima sampel pemulihan per menit tetap 578,0 MiB.
- [x] Debian 13 x86_64/WebKitGTK 2.54.3, 2026-12-15, Xvfb, biner CI `f0fec09` dibanding `6ac31f9`, dua siklus per biner tanpa swap terukur: PSS awal 378,4 vs 332,0 MiB; menu terbuka 436,1 vs 349,5 MiB. Build dev `6ac31f9` lulus pemulihan 100 tab, 12 navigasi dan video H.264 di Xvfb dan GNOME Shell 48.7 Wayland headless tanpa X11.
- [x] [CI `16b8ac2`](https://github.com/Zwart04/ruzt-browser/actions/runs/49461229523), 2026-12-15: 11/11 job lulus; 28 tes desktop lulus, satu tes DHT publik dilewati. [Ketahanan Ubuntu 24.04/Xvfb](https://github.com/Zwart04/ruzt-browser/actions/runs/49461229523/job/152260828042): PSS awal 355,0 MiB; 60 menit idle 353,8–354,8 MiB; 30 siklus empat tab 819,9–856,2 MiB, video lokal 870,8–908,4 MiB; sesudah ditutup selalu lima proses; 156 sampel tanpa SwapPSS. Setelah lima menit pemulihan 402,0 MiB. Tidak ada PID tambahan dari fase video yang masih hidup. Selisih 47,0 MiB dari awal terutama di dua proses WebKit yang tetap hidup (+19,3 dan +14,7 MiB) dan aplikasi (+12,5 MiB). Ini bukan bukti penyebab kebocoran.
- [x] Debian 13 x86_64/Xvfb, WebKitGTK 2.54.3, 2026-12-15: dua siklus lokal per biner CI, `6ac31f9` vs `16b8ac2`, PSS awal 330,4 vs 278,1 MiB, menu 348,5 vs 291,9 MiB. Magnet nonprivat dengan peer lokal menghasilkan 81.920 byte identik. Percobaan magnet privat `eafdaa8` tidak menerima data dalam 30 detik; belum terverifikasi.
- [x] `16b8ac2`, 2026-12-15: sampel setelah render / H.264 / pemulihan 100 tab pada sesi terpisah. Windows Server 2025 WebView2, private bytes pohon proses 209,2 / 207,2 / 214,7 MiB. macOS WKWebView, RSS aplikasi saja 98,6 / 98,9 / 99,6 MiB, tanpa helper WebKit. Metrik tidak dapat dibandingkan langsung. Simulator iOS sempat melewati tenggat render di `6b6469b`, lulus pada dua revisi berikutnya.
- [x] [Ketahanan `2724391`](https://github.com/Zwart04/ruzt-browser/actions/runs/49473886885/job/152303100554), Ubuntu 24.04/Xvfb, 2026-12-15: 157 sampel tanpa SwapPSS, 60 menit idle 352,4–353,3 MiB, 30 siklus termasuk 181,9 detik video H.264 lokal berulang. Lima proses setelah setiap siklus. PSS awal 353,5 MiB, akhir 399,2 MiB, setelah lima menit 383,4 MiB. Aplikasi utama 95,2 menjadi 94,0 MiB, dua renderer menetap bertambah 16,1 dan 14,5 MiB. Tidak ada PID tambahan dari fase video yang tersisa.
- [x] Debian 13/Xvfb, 2026-12-15: `2724391` mengimpor berkas .torrent privat dengan pemilih GTK. Tracker dan peer lokal; 81.920 byte cocok. Magnet publik bukan jalur privat. Uji manifest GPG dengan kunci sementara menolak berkas dan manifest yang diubah. Identitas produksi belum diuji.
- [x] [CI `2e566ae`](https://github.com/Zwart04/ruzt-browser/actions/runs/49482281742/job/152328458561), Ubuntu 24.04/Xvfb, 2026-12-15: 30 tes desktop lulus, DHT publik dilewati. Skrip iklan pihak ketiga tidak mencapai server lokal, skrip normal dan jalur pihak pertama berjalan, elemen iklan dinamis tersembunyi, artikel terlihat. Dua ekstensi menguji storage lokal/sesi, callback, tabs.query dan tabs.get. Debian 13/Xvfb: Wikipedia, GitHub, Mozilla tampil; YouTube maju 18 frame pada 1,84 detik. Hasil ini bukan bukti anti-deteksi atau pengujian iklan video.
- [ ] Target idle 150–350 MiB belum tercapai di runner Ubuntu. Uji 24 jam `2724391` di Debian 13/Xvfb dihentikan pengaman saat RAM tersedia turun ke 1.492 MiB; bukan hasil lulus. Ulangi pada host Linux/X11 kontinu dengan `python3 -Bu tests/desktop_runtime.py <biner> --endurance 24` atau `--endurance 72`. Uji perangkat fisik dan penandatanganan produksi tetap wajib.
- [ ] Verifikasi checksum paket rilis berikutnya dan tandatangani paket; tinjau peringatan audit sebelum publikasi.

[Audit `eafdaa8`](https://github.com/Zwart04/ruzt-browser/actions/runs/49450941569/job/152223949209) lulus tanpa pengecualian setelah pembaruan `ringbuf` 0.5.3. Masih ada lima peringatan, termasuk `glib` (`RUSTSEC-2024-0429`). Hasil smoke CI tidak menggantikan uji perangkat fisik.

## 7. Batasan yang diketahui (jangan dihilangkan dari dokumen)

- **Linux adblock jaringan**: `adblock-rust` dari Brave mengonversi aturan bawaan untuk WebKitGTK 4.1. Aturan jaringan terbatas pada sumber pihak ketiga tertentu. EasyList dan EasyPrivacy tambahan dipakai untuk kosmetik di Linux. Tidak setara penuh dengan Brave Shields.
- **macOS network adblock**: belum diimplementasikan; jangan sebut sudah.
- **Ekstensi**: Windows native WebView2; macOS/Linux runtime injeksi (content script + subset `chrome.storage`/`chrome.tabs`); background/service worker tidak didukung. Android/iOS tidak punya ekstensi.
- **iOS**: shell eksperimental tanpa integrasi Rust, profil terpisah, atau paket perangkat yang ditandatangani.
- **Wayland**: `v0.1.3` tidak mendukung; `v0.1.4` regresi di GNOME fraksional (§3.5). `v0.1.5` (GTK native) terverifikasi di Weston nested **dan di GNOME Wayland asli pengguna (2026-12-11, normal)**. Perangkat/driver lain tetap bisa berbeda — bila muncul crash, laporkan log terminalnya.
- **TLS**: validasi sertifikat tetap aktif. Pada kandidat, kesalahan sertifikat dapat dicoba ulang tanpa menawarkan penurunan ke HTTP.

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
| `docs/images/desktop.png` | Screenshot desktop versi terdahulu. |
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
