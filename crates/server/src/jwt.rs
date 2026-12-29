//! Access token (JWT HS256) issuing and verification.

use chrono::Utc;
use jsonwebtoken::{decode, encode, Algorithm, DecodingKey, EncodingKey, Header, Validation};
use null_crm_shared::dto::Role;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Claims {
    /// user id
    pub sub: Uuid,
    /// tenant id
    pub tid: Uuid,
    pub role: String,
    pub exp: i64,
    pub iat: i64,
    pub jti: Uuid,
}

pub fn issue_access_token(
    secret: &str,
    user_id: Uuid,
    tenant_id: Uuid,
    role: Role,
    ttl_secs: i64,
) -> Result<(String, i64), jsonwebtoken::errors::Error> {
    let now = Utc::now().timestamp();
    let claims = Claims {
        sub: user_id,
        tid: tenant_id,
        role: role.as_str().to_string(),
        iat: now,
        exp: now + ttl_secs,
        jti: Uuid::now_v7(),
    };
    let header = Header::new(Algorithm::HS256);
    let token = encode(
        &header,
        &claims,
        &EncodingKey::from_secret(secret.as_bytes()),
    )?;
    Ok((token, ttl_secs))
}

pub fn verify_access_token(
    secret: &str,
    token: &str,
) -> Result<Claims, jsonwebtoken::errors::Error> {
    let mut validation = Validation::new(Algorithm::HS256);
    validation.validate_exp = true;
    validation.leeway = 0;
    let data = decode::<Claims>(
        token,
        &DecodingKey::from_secret(secret.as_bytes()),
        &validation,
    )?;
    Ok(data.claims)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_reject_bad_signature() {
        let secret = "0123456789abcdef0123456789abcdef";
        let uid = Uuid::now_v7();
        let tid = Uuid::now_v7();
        let (token, ttl) = issue_access_token(secret, uid, tid, Role::Owner, 900).unwrap();
        assert_eq!(ttl, 900);
        let claims = verify_access_token(secret, &token).unwrap();
        assert_eq!(claims.sub, uid);
        assert_eq!(claims.tid, tid);
        assert_eq!(claims.role, "owner");
        assert!(verify_access_token("another-secret-0123456789abcdef", &token).is_err());
    }

    #[test]
    fn rejects_expired_token() {
        let secret = "0123456789abcdef0123456789abcdef";
        let (token, _) =
            issue_access_token(secret, Uuid::now_v7(), Uuid::now_v7(), Role::Staff, -10).unwrap();
        assert!(verify_access_token(secret, &token).is_err());
    }
}
