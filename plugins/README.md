# Mosyn Studio Community Plugin Registry

Direktori ini menyimpan katalog resmi **Plugin Store** (`registry.json`, `schema_version: 1`) serta contoh plugin bagi kontributor.

- **Spesifikasi lengkap:** lihat [docs/PLUGIN_STANDARD.md](../docs/PLUGIN_STANDARD.md)
- **Contoh plugin efek siap pakai:** [examples/warm_vintage_effect/](examples/warm_vintage_effect/)
  (uji langsung lewat **Plugins → Installed → Install Folder…** di Mosyn Studio).

## Format Entri `registry.json`

```json
{
  "id": "com.yourname.plugin_name",
  "name": "Plugin Display Name",
  "version": "1.0.0",
  "api_version": 1,
  "kind": "effect",
  "author": "Your Name",
  "license": "MIT",
  "description": "Short factual description.",
  "download_url": "https://github.com/<user>/<repo>/releases/download/v1.0.0/plugin.zip",
  "sha256": "<64-char-lowercase-hex-sha256>",
  "size_bytes": 12345,
  "tags": ["color"],
  "permissions": [],
  "verified": false,
  "source_repo": "https://github.com/<user>/<repo>"
}
```
