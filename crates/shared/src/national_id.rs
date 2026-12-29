//! Iranian national ID (کد ملی) validation.
//!
//! Rules: exactly 10 digits, not all identical, and the control digit is derived
//! from the first 9 digits: `sum = Σ d[i] * (10 - i)` for i in 0..9, `r = sum % 11`,
//! `check = r if r < 2 else 11 - r`, and `check == d[9]`.

/// Validate an Iranian national ID string (ASCII digits).
pub fn is_valid(input: &str) -> bool {
    let bytes = input.as_bytes();
    if bytes.len() != 10 || !bytes.iter().all(u8::is_ascii_digit) {
        return false;
    }
    let digits: Vec<u32> = bytes.iter().map(|b| u32::from(b - b'0')).collect();
    if digits.iter().all(|&d| d == digits[0]) {
        return false;
    }
    let sum: u32 = digits[..9]
        .iter()
        .enumerate()
        .map(|(i, &d)| d * (10 - i as u32))
        .sum();
    let r = sum % 11;
    let check = if r < 2 { r } else { 11 - r };
    check == digits[9]
}

/// Compute the control digit for the first 9 digits (returns `None` for invalid input).
pub fn check_digit(first9: &str) -> Option<u8> {
    let bytes = first9.as_bytes();
    if bytes.len() != 9 || !bytes.iter().all(u8::is_ascii_digit) {
        return None;
    }
    let sum: u32 = bytes
        .iter()
        .enumerate()
        .map(|(i, b)| u32::from(b - b'0') * (10 - i as u32))
        .sum();
    let r = sum % 11;
    let check = if r < 2 { r } else { 11 - r };
    Some(check as u8)
}

/// Mask a national ID for display: only the last 4 digits are shown.
pub fn mask(input: &str) -> String {
    let digits: String = input.chars().filter(char::is_ascii_digit).collect();
    if digits.len() < 4 {
        return "******".to_string();
    }
    format!("******{}", &digits[digits.len() - 4..])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_valid_ids() {
        assert!(is_valid("0012345679"));
        assert!(is_valid("0499370899"));
        assert!(is_valid("0790419904"));
    }

    #[test]
    fn rejects_invalid_ids() {
        assert!(!is_valid("0012345678"));
        assert!(!is_valid("1111111111"));
        assert!(!is_valid("123456789"));
        assert!(!is_valid("12345678901"));
        assert!(!is_valid("00123456a9"));
        assert!(!is_valid(""));
    }

    #[test]
    fn generates_check_digit() {
        assert_eq!(check_digit("001234567"), Some(9));
        let base = "123456789";
        let d = check_digit(base).unwrap();
        assert!(is_valid(&format!("{base}{d}")));
    }

    #[test]
    fn masks() {
        assert_eq!(mask("0012345679"), "******5679");
        assert_eq!(mask("abc"), "******");
    }
}
