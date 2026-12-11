//! Post-quantum hybrid encryption for data at rest (desktop only).
//!
//! Scheme: ML-KEM-768 (FIPS 203, RustCrypto `ml-kem`) encapsulates a fresh
//! shared secret to this device's key; AES-256-GCM (`aes-gcm`) encrypts the
//! payload under that secret. Wire format is a small JSON wrapper:
//! `{"v":1,"alg":"ML-KEM-768+A256GCM","ct":…,"nonce":…,"data":…}` (base64).
//!
//! Key management: the 64-byte ML-KEM seed lives in
//! `<config>/Ruzt/security/device-seed.key` with owner-only permissions
//! (0600 on Unix). This protects stored data against casual file access
//! and future quantum adversaries harvesting now/decrypt-later; it does
//! NOT protect against malware already running as the user (same-user
//! process can read the seed). OS-keychain integration is the tracked
//! hardening step — see SECURITY.md.
//!
//! TLS note: page TLS is handled by the system engines (WebKit/WebView2/
//! WebKitGTK), which negotiate hybrid post-quantum key exchange with
//! supporting servers where the OS provides it. Ruzt does not reimplement
//! TLS and never downgrades engine security settings.

use std::io;
use std::path::PathBuf;

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Key, Nonce};
use base64::Engine;
use ml_kem::kem::{Decapsulate, Encapsulate, Kem};
use ml_kem::{DecapsulationKey768, MlKem768};
use zeroize::Zeroize;

const SEED_LEN: usize = 64;
const WRAPPER_ALG: &str = "ML-KEM-768+A256GCM";

fn b64() -> impl Engine {
    base64::engine::general_purpose::STANDARD
}

/// `<config>/Ruzt` (mirrors main.rs config_dir_path; kept local so this
/// module stays free of UI dependencies).
fn config_base() -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        if let Ok(appdata) = std::env::var("APPDATA") {
            return PathBuf::from(appdata).join("Ruzt");
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Ok(home) = std::env::var("HOME") {
            return PathBuf::from(home).join("Library/Application Support/Ruzt");
        }
    }
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
        if !xdg.is_empty() {
            return PathBuf::from(xdg).join("ruzt");
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home).join(".config/ruzt");
    }
    PathBuf::from(".ruzt-config")
}

fn seed_path() -> PathBuf {
    if let Ok(v) = std::env::var("RUZT_PQ_KEY_PATH") {
        if !v.trim().is_empty() {
            return PathBuf::from(v);
        }
    }
    config_base().join("security").join("device-seed.key")
}

/// Load the device seed, generating and persisting a new one on first use.
fn load_or_create_seed() -> io::Result<[u8; SEED_LEN]> {
    let path = seed_path();
    if let Ok(bytes) = std::fs::read(&path) {
        if bytes.len() == SEED_LEN {
            let mut seed = [0u8; SEED_LEN];
            seed.copy_from_slice(&bytes);
            return Ok(seed);
        }
        eprintln!("[ruzt] security: seed file has wrong length; regenerating");
    }
    let (_dk, _ek) = MlKem768::generate_keypair();
    let seed_hybrid = _dk
        .to_seed()
        .ok_or_else(|| io::Error::other("seed export unavailable"))?;
    let mut seed = [0u8; SEED_LEN];
    seed.copy_from_slice(seed_hybrid.as_slice());
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&path)?;
        use std::io::Write;
        f.write_all(&seed)?;
    }
    #[cfg(not(unix))]
    {
        std::fs::write(&path, seed)?;
    }
    eprintln!(
        "[ruzt] security: generated ML-KEM-768 device key (seed {})",
        path.display()
    );
    Ok(seed)
}

fn decapsulation_key() -> Result<DecapsulationKey768, String> {
    let seed = load_or_create_seed().map_err(|e| format!("device seed: {e}"))?;
    // ml_kem Seed is a hybrid-array; build it from the byte slice.
    let hybrid_seed: ml_kem::Seed = {
        let mut arr = ml_kem::Seed::default();
        arr.copy_from_slice(&seed);
        arr
    };
    Ok(DecapsulationKey768::from_seed(hybrid_seed))
}

/// Encrypt `plaintext` for this device. Returns the JSON wrapper string.
pub fn encrypt_for_device(plaintext: &[u8]) -> Result<String, String> {
    let dk = decapsulation_key()?;
    let ek = dk.encapsulation_key();
    let (ct, shared) = ek.encapsulate();
    let mut key_bytes = [0u8; 32];
    key_bytes.copy_from_slice(shared.as_slice());
    let cipher = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(&key_bytes));
    let mut nonce_bytes = [0u8; 12];
    getrandom::fill(&mut nonce_bytes).map_err(|e| format!("random: {e}"))?;
    let ciphertext = cipher
        .encrypt(
            Nonce::from_slice(&nonce_bytes),
            Payload {
                msg: plaintext,
                aad: WRAPPER_ALG.as_bytes(),
            },
        )
        .map_err(|e| format!("aes-gcm encrypt: {e}"))?;
    key_bytes.zeroize();
    let wrapper = serde_json::json!({
        "v": 1,
        "alg": WRAPPER_ALG,
        "ct": b64().encode(ct.as_slice()),
        "nonce": b64().encode(nonce_bytes),
        "data": b64().encode(ciphertext),
    });
    Ok(wrapper.to_string())
}

/// Decrypt a wrapper produced by `encrypt_for_device`.
pub fn decrypt_for_device(encoded: &str) -> Result<Vec<u8>, String> {
    let wrapper: serde_json::Value =
        serde_json::from_str(encoded).map_err(|e| format!("wrapper json: {e}"))?;
    if wrapper.get("alg").and_then(|v| v.as_str()) != Some(WRAPPER_ALG) {
        return Err("unsupported wrapper alg".to_string());
    }
    let get_b64 = |field: &str| -> Result<Vec<u8>, String> {
        let s = wrapper
            .get(field)
            .and_then(|v| v.as_str())
            .ok_or_else(|| format!("missing field {field}"))?;
        b64().decode(s).map_err(|e| format!("base64 {field}: {e}"))
    };
    let ct_bytes = get_b64("ct")?;
    let nonce_bytes = get_b64("nonce")?;
    let data = get_b64("data")?;
    let dk = decapsulation_key()?;
    // ML-KEM-768 ciphertexts are exactly 1088 bytes; validate before
    // converting (hybrid-array from_slice panics on length mismatch).
    if ct_bytes.len() != 1088 {
        return Err("bad ML-KEM ciphertext length".to_string());
    }
    let ct: ml_kem::Ciphertext<MlKem768> = ct_bytes
        .as_slice()
        .try_into()
        .map_err(|_| "bad ML-KEM ciphertext length".to_string())?;
    let shared = dk.decapsulate(&ct);
    let mut key_bytes = [0u8; 32];
    key_bytes.copy_from_slice(shared.as_slice());
    let cipher = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(&key_bytes));
    let plain = cipher
        .decrypt(
            Nonce::from_slice(&nonce_bytes),
            Payload {
                msg: &data,
                aad: WRAPPER_ALG.as_bytes(),
            },
        )
        .map_err(|e| format!("aes-gcm decrypt (wrong key or tampered): {e}"))?;
    key_bytes.zeroize();
    Ok(plain)
}

/// True if `text` looks like one of our encrypted wrappers (vs legacy plaintext).
pub fn is_wrapped(text: &str) -> bool {
    text.trim_start().starts_with('{') && text.contains(WRAPPER_ALG)
}

#[cfg(test)]
pub static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pq_roundtrip_and_tamper_detection() {
        let _guard = ENV_LOCK.lock().unwrap();
        let dir = std::env::temp_dir().join("ruzt-pq-test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::env::set_var("RUZT_PQ_KEY_PATH", dir.join("seed.key"));

        let enc = encrypt_for_device(b"{\"hello\":\"pq\"}").unwrap();
        assert!(is_wrapped(&enc));
        // Ciphertext must not leak plaintext.
        assert!(!enc.contains("hello"));
        let dec = decrypt_for_device(&enc).unwrap();
        assert_eq!(dec, b"{\"hello\":\"pq\"}");

        // Tampering with the payload must fail authentication.
        let mut v: serde_json::Value = serde_json::from_str(&enc).unwrap();
        let mut data = b64().decode(v["data"].as_str().unwrap()).unwrap();
        data[0] ^= 0xff;
        v["data"] = serde_json::Value::String(b64().encode(data));
        assert!(decrypt_for_device(&v.to_string()).is_err());

        std::env::remove_var("RUZT_PQ_KEY_PATH");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
