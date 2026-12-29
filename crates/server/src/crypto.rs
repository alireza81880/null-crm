//! Hashing, HMAC, randomness and AES-256-GCM field encryption.

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::Engine;
use hmac::{Hmac, Mac};
use rand::rngs::OsRng;
use rand::RngCore;
use sha2::{Digest, Sha256};

const FORMAT_VERSION: u8 = 1;
const NONCE_LEN: usize = 12;

pub fn sha256_bytes(data: &[u8]) -> Vec<u8> {
    let mut hasher = Sha256::new();
    hasher.update(data);
    hasher.finalize().to_vec()
}

pub fn sha256_hex(data: &[u8]) -> String {
    hex::encode(sha256_bytes(data))
}

pub fn hmac_sha256_hex(secret: &[u8], data: &[u8]) -> String {
    let mut mac =
        <Hmac<Sha256> as Mac>::new_from_slice(secret).expect("HMAC accepts any key length");
    mac.update(data);
    hex::encode(mac.finalize().into_bytes())
}

pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    use subtle::ConstantTimeEq;
    if a.len() != b.len() {
        return false;
    }
    a.ct_eq(b).into()
}

pub fn random_bytes(n: usize) -> Vec<u8> {
    let mut buf = vec![0u8; n];
    OsRng.fill_bytes(&mut buf);
    buf
}

pub fn random_b64(n: usize) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(random_bytes(n))
}

pub fn random_hex(n: usize) -> String {
    hex::encode(random_bytes(n))
}

pub fn base64_url_no_pad(data: &[u8]) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(data)
}

/// Parse a 32-byte key from either 64-char hex or standard base64.
pub fn parse_key_32(raw: &str) -> Result<[u8; 32], String> {
    let trimmed = raw.trim();
    let bytes = if trimmed.len() == 64 && trimmed.chars().all(|c| c.is_ascii_hexdigit()) {
        hex::decode(trimmed).map_err(|_| "FIELD_ENCRYPTION_KEY: invalid hex".to_string())?
    } else {
        base64::engine::general_purpose::STANDARD
            .decode(trimmed)
            .map_err(|_| "FIELD_ENCRYPTION_KEY must be 32-byte base64 or 64-char hex".to_string())?
    };
    if bytes.len() != 32 {
        return Err("FIELD_ENCRYPTION_KEY must decode to exactly 32 bytes".to_string());
    }
    let mut key = [0u8; 32];
    key.copy_from_slice(&bytes);
    Ok(key)
}

/// AES-256-GCM field cipher: `[version(1) || nonce(12) || ciphertext+tag]`.
#[derive(Clone)]
pub struct FieldCipher {
    key: [u8; 32],
}

impl FieldCipher {
    pub fn new(key: [u8; 32]) -> Self {
        Self { key }
    }

    pub fn encrypt_bytes(&self, plaintext: &[u8]) -> Vec<u8> {
        let cipher = Aes256Gcm::new_from_slice(&self.key).expect("32-byte key");
        let mut nonce_bytes = [0u8; NONCE_LEN];
        OsRng.fill_bytes(&mut nonce_bytes);
        let ciphertext = cipher
            .encrypt(Nonce::from_slice(&nonce_bytes), plaintext)
            .expect("encryption cannot fail for in-memory buffers");
        let mut out = Vec::with_capacity(1 + NONCE_LEN + ciphertext.len());
        out.push(FORMAT_VERSION);
        out.extend_from_slice(&nonce_bytes);
        out.extend_from_slice(&ciphertext);
        out
    }

    pub fn encrypt_str(&self, plaintext: &str) -> Vec<u8> {
        self.encrypt_bytes(plaintext.as_bytes())
    }

    pub fn decrypt_bytes(&self, data: &[u8]) -> Result<Vec<u8>, &'static str> {
        if data.len() < 1 + NONCE_LEN || data[0] != FORMAT_VERSION {
            return Err("invalid ciphertext format");
        }
        let cipher = Aes256Gcm::new_from_slice(&self.key).expect("32-byte key");
        let nonce = Nonce::from_slice(&data[1..1 + NONCE_LEN]);
        cipher
            .decrypt(nonce, &data[1 + NONCE_LEN..])
            .map_err(|_| "decryption failed")
    }

    pub fn decrypt_str(&self, data: &[u8]) -> Result<String, &'static str> {
        let bytes = self.decrypt_bytes(data)?;
        String::from_utf8(bytes).map_err(|_| "decrypted value is not valid UTF-8")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encrypt_roundtrip() {
        let cipher = FieldCipher::new([7u8; 32]);
        let ct = cipher.encrypt_str("0012345679");
        assert_ne!(ct, b"0012345679");
        assert_eq!(cipher.decrypt_str(&ct).unwrap(), "0012345679");
        // random nonces: same plaintext twice yields different ciphertexts
        let ct2 = cipher.encrypt_str("0012345679");
        assert_ne!(ct, ct2);
        // wrong key fails
        let other = FieldCipher::new([8u8; 32]);
        assert!(other.decrypt_str(&ct).is_err());
    }

    #[test]
    fn parses_keys() {
        let hex_key = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";
        let expected: [u8; 32] = hex::decode(hex_key).unwrap().try_into().unwrap();
        assert_eq!(parse_key_32(hex_key).unwrap(), expected);
        let b64 = base64::engine::general_purpose::STANDARD.encode([5u8; 32]);
        assert_eq!(parse_key_32(&b64).unwrap(), [5u8; 32]);
        assert!(parse_key_32("short").is_err());
    }

    #[test]
    fn hmac_known_vector() {
        // RFC 4231 test case 1 with a 20-byte key of 0x0b
        let secret = vec![0x0bu8; 20];
        let data = b"Hi There";
        assert_eq!(
            hmac_sha256_hex(&secret, data),
            "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7"
        );
    }

    #[test]
    fn constant_time_compare() {
        assert!(constant_time_eq(b"abc", b"abc"));
        assert!(!constant_time_eq(b"abc", b"abd"));
        assert!(!constant_time_eq(b"abc", b"ab"));
    }
}
