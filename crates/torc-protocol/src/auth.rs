//! Frame authentication and firmware signing.
//!
//! # Threat model
//!
//! TORC runs on an internal robot network. The primary attack surface is the
//! external tool ports (M12 connectors) — anyone who plugs in is on the LAN.
//!
//! # Authentication tiers
//!
//! | Tier     | Topics                           | Requirement           |
//! |----------|----------------------------------|-----------------------|
//! | Critical | /drive/cmd, /torc/assign, /torc/ota | HMAC required      |
//! | Safety   | /drive/estop                     | Accept unauthenticated (safe direction) |
//! | Telemetry| /drive/status, /torc/heartbeat   | HMAC optional         |
//! | Public   | /torc/announce, /torc/time        | None                  |
//!
//! # Key management
//!
//! - **PSK (pre-shared key)**: 32-byte key provisioned at manufacturing. Same
//!   key across all nodes in one robot. Used for HMAC-SHA256 on control frames.
//!   Stored in ESP32 NVS (encrypted partition).
//!
//! - **OTA signing key**: Ed25519 keypair. Private key on the build machine.
//!   Public key burned into every node's flash. Firmware images are signed at
//!   build time; nodes verify before applying.

use crate::topics::TopicId;
use ed25519_dalek::{Signature, VerifyingKey};
use hmac::{Hmac, Mac};
use sha2::Sha256;

type HmacSha256 = Hmac<Sha256>;

/// Truncated HMAC-SHA256 tag length (bytes). Appended to authenticated frames.
pub const HMAC_TAG_LEN: usize = 16;

/// Authentication tier for a topic.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthTier {
    /// HMAC required. Reject unauthenticated frames.
    Critical,
    /// Accept both authenticated and unauthenticated. Safe direction only.
    /// E.g., e-stop is always accepted. E-stop *release* requires auth.
    Safety,
    /// HMAC verified if present, but unauthenticated frames accepted.
    Telemetry,
    /// No authentication.
    Public,
}

/// Get the authentication tier for a topic.
pub fn topic_auth_tier(topic_id: TopicId) -> AuthTier {
    use crate::topics::Topic;
    match Topic::from_id(topic_id) {
        Some(Topic::DriveCmd) => AuthTier::Critical,
        Some(Topic::ToolCmd) => AuthTier::Critical,
        Some(Topic::Assign) => AuthTier::Critical,
        Some(Topic::Ota) => AuthTier::Critical,
        Some(Topic::DriveEstop) => AuthTier::Safety,
        Some(Topic::DriveStatus) => AuthTier::Telemetry,
        Some(Topic::ToolStatus) => AuthTier::Telemetry,
        Some(Topic::Heartbeat) => AuthTier::Telemetry,
        Some(Topic::PowerStatus) => AuthTier::Telemetry,
        Some(Topic::SensorImu) => AuthTier::Telemetry,
        Some(Topic::SensorAdc) => AuthTier::Telemetry,
        Some(Topic::Announce) => AuthTier::Public,
        Some(Topic::TimeSync) => AuthTier::Public,
        None => AuthTier::Critical, // unknown topics require auth by default
    }
}

/// Compute HMAC-SHA256 over frame data, return truncated 16-byte tag.
pub fn hmac_sha256_tag(key: &[u8; 32], data: &[u8]) -> [u8; HMAC_TAG_LEN] {
    let mut mac = HmacSha256::new_from_slice(key).expect("HMAC key length always valid");
    mac.update(data);
    let result = mac.finalize().into_bytes();
    let mut tag = [0u8; HMAC_TAG_LEN];
    tag.copy_from_slice(&result[..HMAC_TAG_LEN]);
    tag
}

/// Verify an HMAC tag on a received frame. Constant-time comparison.
pub fn verify_hmac(key: &[u8; 32], data: &[u8], tag: &[u8; HMAC_TAG_LEN]) -> bool {
    let expected = hmac_sha256_tag(key, data);
    // Constant-time comparison to prevent timing attacks.
    let mut diff = 0u8;
    for (a, b) in expected.iter().zip(tag.iter()) {
        diff |= a ^ b;
    }
    diff == 0
}

/// Sign + append HMAC tag to a frame buffer. Returns new total length.
///
/// `buf` must have room for `data_len + HMAC_TAG_LEN` bytes.
pub fn sign_frame(key: &[u8; 32], buf: &mut [u8], data_len: usize) -> usize {
    let tag = hmac_sha256_tag(key, &buf[..data_len]);
    buf[data_len..data_len + HMAC_TAG_LEN].copy_from_slice(&tag);
    data_len + HMAC_TAG_LEN
}

/// Verify and strip HMAC tag from a received frame. Returns payload length
/// (without tag) or `None` if verification fails.
pub fn verify_frame(key: &[u8; 32], buf: &[u8]) -> Option<usize> {
    if buf.len() < HMAC_TAG_LEN {
        return None;
    }
    let data_len = buf.len() - HMAC_TAG_LEN;
    let mut tag = [0u8; HMAC_TAG_LEN];
    tag.copy_from_slice(&buf[data_len..]);
    if verify_hmac(key, &buf[..data_len], &tag) {
        Some(data_len)
    } else {
        None
    }
}

/// OTA image signature verification using Ed25519.
pub fn verify_firmware_signature(
    pub_key: &[u8; 32],
    firmware: &[u8],
    signature: &[u8; 64],
) -> bool {
    let Ok(verifying_key) = VerifyingKey::from_bytes(pub_key) else {
        return false;
    };
    let Ok(sig) = Signature::from_slice(signature) else {
        return false;
    };
    use ed25519_dalek::Verifier;
    verifying_key.verify(firmware, &sig).is_ok()
}

/// Sign a firmware image for OTA distribution. Returns 64-byte Ed25519 signature.
///
/// Only used on the build machine, not on nodes.
#[cfg(feature = "std")]
pub fn sign_firmware(signing_key: &ed25519_dalek::SigningKey, firmware: &[u8]) -> [u8; 64] {
    use ed25519_dalek::Signer;
    signing_key.sign(firmware).to_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::topics::Topic;

    #[test]
    fn drive_cmd_is_critical() {
        assert_eq!(topic_auth_tier(Topic::DriveCmd.id()), AuthTier::Critical);
    }

    #[test]
    fn estop_is_safety() {
        assert_eq!(topic_auth_tier(Topic::DriveEstop.id()), AuthTier::Safety);
    }

    #[test]
    fn announce_is_public() {
        assert_eq!(topic_auth_tier(Topic::Announce.id()), AuthTier::Public);
    }

    #[test]
    fn unknown_topics_require_auth() {
        assert_eq!(topic_auth_tier(0xBEEF), AuthTier::Critical);
    }

    #[test]
    fn hmac_roundtrip() {
        let key = [0x42u8; 32];
        let data = b"hello torc";
        let tag = hmac_sha256_tag(&key, data);
        assert!(verify_hmac(&key, data, &tag));
    }

    #[test]
    fn hmac_rejects_tampered_data() {
        let key = [0x42u8; 32];
        let data = b"hello torc";
        let tag = hmac_sha256_tag(&key, data);
        assert!(!verify_hmac(&key, b"hello evil", &tag));
    }

    #[test]
    fn hmac_rejects_wrong_key() {
        let key = [0x42u8; 32];
        let wrong_key = [0x43u8; 32];
        let data = b"hello torc";
        let tag = hmac_sha256_tag(&key, data);
        assert!(!verify_hmac(&wrong_key, data, &tag));
    }

    #[test]
    fn sign_verify_frame() {
        let key = [0xABu8; 32];
        let mut buf = [0u8; 128];
        let payload = b"drive cmd payload";
        buf[..payload.len()].copy_from_slice(payload);

        let total = sign_frame(&key, &mut buf, payload.len());
        assert_eq!(total, payload.len() + HMAC_TAG_LEN);

        let verified_len = verify_frame(&key, &buf[..total]);
        assert_eq!(verified_len, Some(payload.len()));

        // Tamper with one byte
        buf[0] ^= 0xFF;
        assert_eq!(verify_frame(&key, &buf[..total]), None);
    }

    #[test]
    fn ed25519_sign_verify() {
        use ed25519_dalek::SigningKey;
        let secret = [0x01u8; 32];
        let signing_key = SigningKey::from_bytes(&secret);
        let pub_key = signing_key.verifying_key().to_bytes();

        let firmware = b"torc firmware v1.0.0 binary blob here";
        let sig = sign_firmware(&signing_key, firmware);

        assert!(verify_firmware_signature(&pub_key, firmware, &sig));
    }

    #[test]
    fn ed25519_rejects_bad_signature() {
        use ed25519_dalek::SigningKey;
        let signing_key = SigningKey::from_bytes(&[0x01u8; 32]);
        let pub_key = signing_key.verifying_key().to_bytes();

        let firmware = b"legit firmware";
        let sig = sign_firmware(&signing_key, firmware);

        // Verify with different firmware
        assert!(!verify_firmware_signature(&pub_key, b"evil firmware", &sig));
    }

    #[test]
    fn ed25519_rejects_wrong_key() {
        use ed25519_dalek::SigningKey;
        let signing_key = SigningKey::from_bytes(&[0x01u8; 32]);
        let wrong_key = SigningKey::from_bytes(&[0x02u8; 32]);

        let firmware = b"legit firmware";
        let sig = sign_firmware(&signing_key, firmware);

        let wrong_pub = wrong_key.verifying_key().to_bytes();
        assert!(!verify_firmware_signature(&wrong_pub, firmware, &sig));
    }
}
