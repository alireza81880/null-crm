//! Shared types and pure domain helpers for Null CRM (server + UI).

pub mod dto;
pub mod jalali;
pub mod national_id;

/// Phone number pattern used across the API: 11 digits starting with 09.
pub fn is_valid_phone(phone: &str) -> bool {
    let b = phone.as_bytes();
    b.len() == 11 && b[0] == b'0' && b[1] == b'9' && b[2..].iter().all(u8::is_ascii_digit)
}

/// Mask a phone for logs/UI: `0912***4567`.
pub fn mask_phone(phone: &str) -> String {
    if phone.len() >= 7 {
        format!("{}***{}", &phone[..4], &phone[phone.len() - 4..])
    } else {
        "***".to_string()
    }
}

/// Cursor pagination helpers (opaque base64url of `<rfc3339>|<uuid>`).
pub fn encode_cursor(at: chrono::DateTime<chrono::Utc>, id: uuid::Uuid) -> String {
    use base64::Engine;
    let raw = format!("{}|{}", at.to_rfc3339(), id);
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(raw)
}

pub fn decode_cursor(cursor: &str) -> Option<(chrono::DateTime<chrono::Utc>, uuid::Uuid)> {
    use base64::Engine;
    let raw = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(cursor)
        .ok()?;
    let text = String::from_utf8(raw).ok()?;
    let (at, id) = text.split_once('|')?;
    let at = chrono::DateTime::parse_from_rfc3339(at)
        .ok()?
        .with_timezone(&chrono::Utc);
    let id = id.parse().ok()?;
    Some((at, id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phone_validation() {
        assert!(is_valid_phone("09151234567"));
        assert!(!is_valid_phone("0915123456"));
        assert!(!is_valid_phone("08151234567"));
        assert!(!is_valid_phone("0915123456a"));
    }

    #[test]
    fn phone_masking() {
        assert_eq!(mask_phone("09151234567"), "0915***4567");
    }

    #[test]
    fn cursor_roundtrip() {
        let id = uuid::Uuid::now_v7();
        let at = chrono::Utc::now();
        let c = encode_cursor(at, id);
        let (at2, id2) = decode_cursor(&c).unwrap();
        assert_eq!(at, at2);
        assert_eq!(id, id2);
        assert!(decode_cursor("not-a-cursor").is_none());
    }
}
