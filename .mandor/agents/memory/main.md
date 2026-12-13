# Project Memory

## Build

- `python build.py` membangun dua one-file exe: `dist/disable-ssl-verify.exe` (CLI dari `main.py`, `build/app.spec`) dan `dist/Growtopia Patched.exe` (double-click, `launch.py`, `build/launcher.spec`, console disembunyikan).
- User menolak CA proxy dibundel/disetel lewat env var, jadi exe tidak boleh menyertakan `proxy-ca.pem` atau `SSL_CERT_FILE`/`CURL_CA_BUNDLE`.
- Kedua spec memakai `compress=False` karena drive C: penuh menyebabkan kegagalan ekstraksi CArchive compressed.
- Setup build sengaja generik: tidak menyertakan fetch JDK/JAR khusus CloneClient.

## Growtopia TLS

- Target: `D:\Users\GTPSHAX\AppData\Local\Growtopia\Growtopia.exe`, SHA-256 `04b009110c620db5e935744ddb7b94834bd0683f1a2630d8f6fee71817771321`, PE64.
- Biner terpacking: `.text`/`.rdata` kosong di disk, payload di `.xps2` (entropi 7.89), sehingga patch call site TLS statis tidak feasible.
- `crypt32.dll` yang disalin ke folder game tidak dipakai Windows (KnownDLL); shadow lokal dan `.local` redirection tidak efektif. System32 tidak boleh dipatch.
- Patch file `Growtopia.exe` (rename import `CRYPT32.dll` → `CRYPT3X.dll` + local DLL) berhasil secara teknis tapi memicu anti-tamper Themida ("File corrupted!"), jadi sudah di-restore. System32 tidak pernah diubah.
- Pendekatan aktif: `src/disable_ssl_verify/launcher.py` mem-spawn game via Frida dan mengganti `CertVerifyCertificateChainPolicy` menjadi return 1, plus hook `CertGetCertificateChain` untuk menghapus `TrustStatus.dwErrorStatus/dwInfoStatus`. Tidak ada file di disk yang diubah.
- `dist/Growtopia Patched.exe` adalah launcher double-click; `dist/disable-ssl-verify.exe --launch` untuk CLI. Hook ter verifikasi di proses hidup: fungsi mengembalikan 1.
- Riset Keenable + dump memori: game memakai OpenSSL statis `OpenSSL 1.1.1n+quic  15 Mar 2022` dari `harbourcommon/libraries/_fetch/openssl`; path sumber `x509_vfy.c` dan `ssl_cert.c` ada di memori.
- `X509_verify_cert` di 1.1.1n punya 4 `X509err` (line 233/242/249/259). Kandidat fungsi dengan 4 xref `x509_vfy.c` di RVA `0x1897210`.
- Page `.text` game diproteksi anti-tamper: `VirtualProtect` ke `PAGE_EXECUTE_READWRITE` mengembalikan 0, `Memory.patchCode`/`writeByteArray` gagal access violation, dan `Interceptor.attach` ke RVA di image game hang. Jadi patch in-memory pada kode OpenSSL internal tidak bisa lewat jalur biasa.
- Hook yang berhasil hanya pada export DLL eksternal (crypt32), bukan kode di dalam image game.
- Hardware breakpoint (`Thread.setHardwareBreakpoint` DR0 + `Process.setExceptionHandler`, patchless) juga membuat game crash dengan backtrace Themida. Hook `GetThreadContext`/`NtGetContextThread` untuk mengosongkan DR0–DR3 dan `IsDebuggerPresent` belum mencegah crash.
- Riset Keenable: Themida punya opsi **Anti-File Patching** yang menghitung CRC file lewat `GetModuleFileName`/`CreateFileW`/`CreateFileMappingW`/`MapViewOfFile`. Patch byte mentah selalu memicu "File corrupted". Jalur yang dikenal: (a) hook `MapViewOfFile` agar Themida membaca byte file original, atau (b) pakai Themida/WinLicense CRC fixer untuk menghitung ulang CRC setelah patch, atau (c) unpack dulu (unlicense/Demida/Magicmida) lalu patch hasil unpack.
- Themida juga mendeteksi hardware breakpoint lewat debug register dan mendeteksi debugger lewat PEB/NtQueryInformationProcess; ScyllaHide/TitanHide adalah tool rujukan.
- Hook crypt32 tidak menyentuh jalur OpenSSL statis; error proxy tetap `tlsv1 alert unknown ca`. Solusi final belum ditemukan; jangan klaim selesai.
