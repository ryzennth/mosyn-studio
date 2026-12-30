# Mosyn Studio Plugin Standard (API v1)

Panduan standar resmi untuk membuat, menguji, mengemas, dan mendistribusikan plugin komunitas di **Mosyn Studio** tanpa perlu meng-compile ulang `Mosyn.exe`.

## 1. Jenis Plugin (`kind`)

| `kind` | Isi Paket | Cara Kerja di Mosyn Studio |
|---|---|---|
| `effect` | Shader `.wgsl` + skema `.toml` di folder `effects/` | Dimuat dinamis ke `EffectRegistry` & GPU compositor (berjalan real-time & ikut diekspor). |
| `sidecar_tool` | Executable standalone (`bin/<nama>.exe`) | Berkomunikasi lewat **Mosyn Plugin Protocol v1** (JSON-RPC 2.0 via `stdio`). Bisa ditulis dalam bahasa apa pun (Rust, Python, Go, C++, Node.js) — cocok untuk **ASR / auto-caption**, stem separator, beat detector, dll. |
| `template_pack` | File Open XML `<mosyn-template version="1">` di `templates/` | Paket template scene/lower-third siap impor. |
| `script_pack` | File ekspresi Rhai (`.rhai`) di `scripts/` | Preset ekspresi animasi reusable. |
| `font_pack` | Font berlisensi terbuka (`.ttf`/`.otf`) di `fonts/` | Bundel tipografi (wajib menyertakan file lisensi, mis. SIL OFL 1.1). |

## 2. Manifest Wajib: `mosyn-plugin.toml`

Setiap plugin wajib memiliki `mosyn-plugin.toml` di root paket (atau di dalam satu folder wrapper tunggal):

```toml
id = "com.yourname.warm_vintage"   # [a-z0-9._-], 3..=80 karakter, tanpa '..'
name = "Warm Vintage"
version = "1.0.0"
api_version = 1                    # Wajib bernilai 1
kind = "effect"                    # effect | sidecar_tool | template_pack | script_pack | font_pack
description = "Warm nostalgic sepia color grading shader."
author = "Your Name"
license = "MIT"
entry = "effects"                  # Wajib untuk sidecar_tool (path relatif ke executable)
homepage = "https://github.com/..." # Opsional (harus https://)
repository = "https://github.com/..." # Opsional (harus https://)
capabilities = ["effect_shader"]   # Opsional
permissions = []                   # Deklarasi transparan: read_scene, write_scene_layers, read_project_media, subprocess, network, file_read, file_write
tags = ["color", "vintage"]
```

### Deklarasi Model Unduhan On-Demand (`[[models]]`)

Plugin AI / ML (mis. speech recognition / auto-caption) **tidak disarankan** memasukkan bobot model puluhan/ratusan MB ke dalam arsip ZIP plugin. Deklarasikan model eksternal di `mosyn-plugin.toml`:

```toml
[[models]]
id = "id-ms"
name = "Indonesian + Malay INT4"
url = "https://example.com/models/id-ms.tzf.gz"
sha256 = "<64-char-hex-sha256>"
size_bytes = 31307751
compressed = "gzip"
language = "id"
```

## 3. Struktur Folder Contoh

### A. Plugin Efek (`kind = "effect"`)
```text
com.yourname.warm_vintage/
├── mosyn-plugin.toml
├── README.md
└── effects/
    ├── plugin_warm_vintage.toml
    └── plugin_warm_vintage.wgsl
```

### B. Plugin Sidecar Tool (`kind = "sidecar_tool"`)
```text
com.yourname.auto_caption/
├── mosyn-plugin.toml
├── README.md
└── bin/
    └── auto_caption.exe
```

## 4. Kontrak Shader Efek (`WGSL`)

Setiap shader efek menggunakan bind group `0` dan entry point `vs_fullscreen` / `fs_effect`:
- `@binding(0) var<uniform> u: EffectUniforms;`
- `@binding(1) var input_tex: texture_2d<f32>;` (linear premultiplied alpha `Rgba16Float`)
- `@binding(2) var samp: sampler;`

```wgsl
struct EffectUniforms {
    resolution_time: vec4<f32>, // (width, height, local_time_sec, 1.0)
    p0: vec4<f32>,              // scalar param 0..3
    p1: vec4<f32>,              // scalar param 4..7
    p2: vec4<f32>,              // scalar param 8..11
    p3: vec4<f32>,              // scalar param 12..15
    color0: vec4<f32>,          // color param 0 (linear premultiplied)
    color1: vec4<f32>,          // color param 1 (linear premultiplied)
};
```

## 5. Mosyn Plugin Protocol v1 (`sidecar_tool`)

Komunikasi menggunakan **newline-delimited JSON-RPC 2.0** melalui `stdin` / `stdout` (log debug wajib ke `stderr`).

### `plugin/info`
Request:
```json
{"jsonrpc":"2.0","id":1,"method":"plugin/info","params":{}}
```
Response:
```json
{
  "jsonrpc": "2.0",
  "id": 1,
  "result": {
    "id": "com.yourname.auto_caption",
    "name": "Auto Caption Tool",
    "version": "1.0.0",
    "api_version": 1,
    "commands": ["transcribe"]
  }
}
```

### `plugin/run`
Request:
```json
{
  "jsonrpc": "2.0",
  "id": 2,
  "method": "plugin/run",
  "params": {
    "command": "transcribe",
    "media_path": "C:/path/to/video.mp4",
    "options": { "language": "id" },
    "scene_summary": null
  }
}
```
Response:
```json
{
  "jsonrpc": "2.0",
  "id": 2,
  "result": {
    "status": "ok",
    "message": "Generated 12 caption segments",
    "outputs": { "segments": [] }
  }
}
```

## 6. Lokasi Penyimpanan Lokal & Keamanan

- **Folder install default (Windows):** `%LOCALAPPDATA%\Mosyn\plugins\`
- **File status enable/disable:** `%LOCALAPPDATA%\Mosyn\plugins\plugins_state.json`
- **Batas keamanan installer ZIP:**
  - Ukuran arsip maksimum: `256 MiB`
  - Total ukuran hasil ekstrak maksimum: `512 MiB`
  - Jumlah entri maksimum: `1000`
  - Proteksi **zip-slip** aktif (path absolut, drive prefix `C:`, dan `..` selalu ditolak)
  - Verifikasi **SHA-256** wajib untuk unduhan dari Plugin Store (dan model deklaratif `[[models]]`)
  - URL remote wajib `https://` (kecuali `http://localhost` / `http://127.0.0.1` untuk pengujian lokal)
  - **Offline-first:** Mosyn Studio tidak pernah melakukan request jaringan otomatis saat startup; katalog hanya diambil saat pengguna menekan **Refresh Catalog**.

## 7. Menguji & Mengirim Plugin ke Plugin Store

1. Di Mosyn Studio, buka **Plugins → Developer → Create Starter Plugin…** untuk membuat kerangka awal.
2. Uji lokal via **Plugins → Installed → Install Folder…**.
3. Kemas folder plugin menjadi `.zip` atau `.mosynplugin` lalu hitung SHA-256-nya (`Get-FileHash -Algorithm SHA256`).
4. Host arsip rilis di GitHub Releases (HTTPS), lalu ajukan Pull Request menambahkan entri ke `plugins/registry.json`.
