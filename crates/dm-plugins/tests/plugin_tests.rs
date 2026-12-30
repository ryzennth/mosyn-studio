use std::fs::{self, File};
use std::io::Write;
use std::path::PathBuf;

use dm_plugins::{
    scaffold_starter_plugin, sha256_file_hex, sha256_hex, PluginKind, PluginManifest,
    PluginRegistry, StoreCatalog, PLUGIN_API_VERSION,
};
use dm_storage::EffectRegistry;
use tempfile::TempDir;
use zip::write::SimpleFileOptions;
use zip::ZipWriter;

#[test]
fn sha256_matches_nist_vectors() {
    assert_eq!(
        sha256_hex(b""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(
        sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
        "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
    );
}

#[test]
fn manifest_validates_id_api_version_entry_and_models() {
    let valid = r#"
id = "com.example.caption_tool"
name = "Caption Tool"
version = "1.0.0"
api_version = 1
kind = "sidecar_tool"
description = "Speech to text sidecar."
author = "Alice"
license = "Apache-2.0"
entry = "bin/caption.exe"
permissions = ["read_project_media", "write_scene_layers", "subprocess"]

[[models]]
id = "id-ms"
name = "Indonesian + Malay"
url = "https://example.com/id-ms.tzf.gz"
sha256 = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
size_bytes = 31307751
compressed = "gzip"
language = "id"
"#;
    let m = PluginManifest::from_toml_str(valid).expect("valid manifest");
    assert_eq!(m.api_version, PLUGIN_API_VERSION);
    assert_eq!(m.models.len(), 1);

    // Unsupported api_version rejected.
    assert!(PluginManifest::from_toml_str(&valid.replace("api_version = 1", "api_version = 99")).is_err());
    // Uppercase / invalid ID rejected.
    assert!(PluginManifest::from_toml_str(&valid.replace("com.example.caption_tool", "Bad/ID")).is_err());
    // Path traversal entry rejected.
    assert!(PluginManifest::from_toml_str(&valid.replace("bin/caption.exe", "../evil.exe")).is_err());
    // HTTP non-localhost model URL rejected.
    assert!(PluginManifest::from_toml_str(&valid.replace("https://example.com", "http://example.com")).is_err());
}

#[test]
fn zip_install_supports_wrapper_dir_checksum_and_rejects_zip_slip() {
    let dir = TempDir::new().unwrap();
    let plugins_root = dir.path().join("plugins");
    let mut reg = PluginRegistry::load(plugins_root);

    // 1. Build valid ZIP with single top-level wrapper folder.
    let good_zip = dir.path().join("good.zip");
    {
        let f = File::create(&good_zip).unwrap();
        let mut zw = ZipWriter::new(f);
        let opts = SimpleFileOptions::default();
        zw.start_file("my-plugin-v1/mosyn-plugin.toml", opts).unwrap();
        zw.write_all(
            br#"
id = "com.test.wrapped_fx"
name = "Wrapped FX"
version = "1.2.3"
api_version = 1
kind = "effect"
description = "Test wrapped plugin."
author = "Tester"
entry = "effects"
"#,
        )
        .unwrap();
        zw.start_file("my-plugin-v1/effects/test_fx.toml", opts).unwrap();
        zw.write_all(
            br#"
id = "test_fx"
name = "Test FX"
description = "Minimal effect"
category = "color"
effect_type = "shader"

[[passes]]
name = "main"
shader_id = "test_fx"
reads_previous = true
"#,
        )
        .unwrap();
        zw.start_file("my-plugin-v1/effects/test_fx.wgsl", opts).unwrap();
        zw.write_all(b"// placeholder shader").unwrap();
        zw.finish().unwrap();
    }

    let expected_sha = sha256_file_hex(&good_zip).unwrap();
    // Mismatched SHA-256 must fail.
    assert!(reg
        .install_from_zip(
            &good_zip,
            Some("0000000000000000000000000000000000000000000000000000000000000000"),
            "store"
        )
        .is_err());

    // Valid install succeeds and merges into EffectRegistry.
    let installed = reg
        .install_from_zip(&good_zip, Some(&expected_sha), "store")
        .expect("install good zip");
    assert_eq!(installed.id, "com.test.wrapped_fx");
    assert_eq!(reg.enabled_effect_dirs().len(), 1);

    let mut eff_reg = EffectRegistry::default();
    let merged = eff_reg.merge_from_dir(&reg.enabled_effect_dirs()[0]).unwrap();
    assert_eq!(merged, 1);
    assert!(eff_reg.get("test_fx").is_some());

    // Disable removes it from enabled_effect_dirs.
    reg.set_enabled("com.test.wrapped_fx", false).unwrap();
    assert!(reg.enabled_effect_dirs().is_empty());

    // Uninstall removes folder cleanly.
    reg.uninstall("com.test.wrapped_fx").unwrap();
    assert!(reg.installed().is_empty());

    // 2. Zip-slip archive must be rejected.
    let evil_zip = dir.path().join("evil.zip");
    {
        let f = File::create(&evil_zip).unwrap();
        let mut zw = ZipWriter::new(f);
        zw.start_file("../escape.txt", SimpleFileOptions::default())
            .unwrap();
        zw.write_all(b"boom").unwrap();
        zw.finish().unwrap();
    }
    assert!(reg.install_from_zip(&evil_zip, None, "local").is_err());
}

#[test]
fn scaffold_starter_plugin_and_repo_example_validate_and_merge() {
    let dir = TempDir::new().unwrap();
    let target = dir.path().join("scaffold_fx");
    scaffold_starter_plugin(&target, "com.demo.sepia", "Demo Sepia", "Dev", PluginKind::Effect)
        .expect("scaffold effect plugin");

    let mut reg = PluginRegistry::load(dir.path().join("installed"));
    let m = reg.install_from_dir(&target).expect("install scaffolded plugin");
    assert_eq!(m.id, "com.demo.sepia");

    let mut eff_reg = EffectRegistry::default();
    assert_eq!(eff_reg.merge_from_dir(&reg.enabled_effect_dirs()[0]).unwrap(), 1);

    // Verify repo starter registry.json and example plugin!
    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
    let catalog = StoreCatalog::load_from_file(&repo_root.join("plugins").join("registry.json"))
        .expect("load repo registry.json");
    assert_eq!(catalog.schema_version, 1);

    let ex_dir = repo_root
        .join("plugins")
        .join("examples")
        .join("warm_vintage_effect");
    let ex_manifest = PluginManifest::load_from_dir(&ex_dir).expect("load example plugin manifest");
    assert_eq!(ex_manifest.kind, PluginKind::Effect);
    assert!(fs::read_to_string(ex_dir.join("effects").join("plugin_warm_vintage.wgsl"))
        .unwrap()
        .contains("fs_effect"));
    let mut ex_reg = EffectRegistry::default();
    assert_eq!(ex_reg.merge_from_dir(&ex_dir.join("effects")).unwrap(), 1);
}

#[test]
fn store_catalog_search_and_validation() {
    let raw = r#"{
        "schema_version": 1,
        "updated_at": "2026-12-30",
        "plugins": [
            {
                "id": "com.community.asr_captions",
                "name": "Auto Captions",
                "version": "0.1.0",
                "api_version": 1,
                "kind": "sidecar_tool",
                "author": "Community",
                "license": "Apache-2.0",
                "description": "Offline speech recognition captions.",
                "download_url": "https://example.com/captions.zip",
                "sha256": "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
                "size_bytes": 4096,
                "tags": ["asr", "captions", "speech"],
                "permissions": ["read_project_media", "write_scene_layers", "subprocess"],
                "verified": true
            }
        ]
    }"#;
    let cat = StoreCatalog::from_json_str(raw).expect("valid catalog");
    assert_eq!(cat.search("speech", Some(PluginKind::SidecarTool)).len(), 1);
    assert_eq!(cat.search("speech", Some(PluginKind::Effect)).len(), 0);
    assert!(StoreCatalog::from_json_str(&raw.replace("\"schema_version\": 1", "\"schema_version\": 2")).is_err());
}
