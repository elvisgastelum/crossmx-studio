//! `GET /api/status` (`handleStatus`).

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::fault::Fault;
use crate::http::Response;
use crate::server::Ctx;

const PLUGIN_CAPABILITIES: &str = "catalog.lists,catalog.notices,catalog.bundle_install,\
catalog.version_tracking,catalog.compatibility,catalog.item_details,catalog.encoded_item_fields,\
catalog.list_index_mapping,catalog.list_requirements,catalog.server_paths";

pub(crate) fn status(ctx: &Ctx<'_>) -> Response {
    let profile = &ctx.state.profile;
    let mut doc = json!({
        "version": profile.version,
        "firmwareFamily": "crosspoint",
        "pluginApi": 1,
        "pluginCapabilities": PLUGIN_CAPABILITIES,
        "ip": ctx.local_ip.to_string(),
        "mode": "STA",
        "rssi": -55,
        "freeHeap": profile.free_heap,
        "uptime": ctx.state.started.elapsed().as_secs(),
        "embeddedFonts": profile.embedded_fonts,
        "device": profile.device,
    });
    // FAT folder names ignore case, so the firmware lowercases the name
    // (ASCII only, like Arduino's String::toLowerCase).
    let plugin = ctx
        .req
        .arg("plugin")
        .unwrap_or_default()
        .to_ascii_lowercase();
    if !plugin.is_empty() && plugin.len() <= 64 && !ctx.has(&Fault::MissingDeviceId) {
        doc["deviceId"] = Value::String(device_id(&ctx.state.device_secret, &plugin));
    }
    doc["serial"] = match &profile.serial {
        Some(serial) if !ctx.has(&Fault::SerialNotFound) => Value::String(serial.clone()),
        _ => Value::String("Not found".into()),
    };
    Response::json(&doc)
}

/// sha256(secret || plugin name) as lowercase hex.
fn device_id(secret: &[u8; 32], plugin: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(secret);
    hasher.update(plugin.as_bytes());
    hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_id_hashes_secret_then_name() {
        // shasum -a 256 of 32 x 'Z' (0x5a) followed by "sync".
        assert_eq!(
            device_id(&[0x5a; 32], "sync"),
            "0de2e1bc3a24be2a82ce1ebea991aca79ec03dda1dfea20a21c2b30e06758d7f"
        );
    }

    #[test]
    fn device_id_is_hex_and_differs_per_plugin() {
        let a = device_id(&[1; 32], "sync");
        assert_eq!(a.len(), 64);
        assert!(
            a.bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        );
        assert_ne!(a, device_id(&[1; 32], "other"));
        assert_ne!(a, device_id(&[2; 32], "sync"));
    }
}
