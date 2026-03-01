//! Secure over-the-air firmware update receiver.
//!
//! # Security model
//!
//! Firmware images are Ed25519-signed at build time. The signing private key
//! lives on the build machine (never on the robot). Every TORC node has the
//! corresponding public key burned into flash at manufacturing.
//!
//! The OTA flow:
//!
//! 1. Brain sends OTA header: target node, total size, SHA-256 hash, Ed25519
//!    signature over the hash.
//! 2. Node verifies the signature using its embedded public key. If invalid,
//!    reject immediately — don't write a single byte.
//! 3. Brain sends firmware in chunks (1024-byte). Each chunk is HMAC-authenticated
//!    (same PSK as control messages).
//! 4. Node writes chunks to a staging partition (ESP32 OTA partition).
//! 5. After last chunk: compute SHA-256 over staged image, compare to header hash.
//! 6. If match: mark staging partition as bootable, reboot.
//! 7. If mismatch: erase staging partition, report error.
//!
//! # Rollback protection
//!
//! The OTA header includes a monotonic version counter. Nodes reject firmware
//! with a version counter ≤ the currently running version. This prevents replay
//! attacks with older (potentially vulnerable) firmware.

use torc_protocol::NodeId;

/// OTA image header, sent before chunks begin.
#[derive(Debug)]
pub struct OtaHeader {
    pub target: NodeId,
    /// Total firmware size in bytes.
    pub size: u32,
    /// Monotonic version counter (must be > current).
    pub version_counter: u32,
    /// SHA-256 hash of the firmware image.
    pub image_hash: [u8; 32],
    /// Ed25519 signature over the image hash.
    pub signature: [u8; 64],
}

/// OTA receiver state machine.
pub enum OtaState {
    /// Waiting for an OTA header.
    Idle,
    /// Header received, signature verified. Receiving chunks.
    Receiving {
        header: OtaHeader,
        bytes_received: u32,
        chunk_index: u32,
    },
    /// All chunks received. Verifying image hash.
    Verifying,
    /// Verification passed. Ready to reboot.
    Ready,
    /// Error state.
    Failed(OtaError),
}

#[derive(Debug)]
pub enum OtaError {
    /// Ed25519 signature verification failed.
    BadSignature,
    /// Image hash doesn't match after all chunks received.
    HashMismatch,
    /// Version counter too low (rollback attempt).
    VersionTooOld,
    /// HMAC on a chunk failed (tampered or wrong PSK).
    ChunkAuthFailed,
    /// Unexpected chunk index.
    ChunkOutOfOrder,
    /// Flash write failed.
    WriteFailed,
}

pub struct OtaReceiver {
    /// Ed25519 public key (burned into flash at manufacturing).
    pub signing_key: [u8; 32],
    /// Current firmware version counter (reject anything ≤ this).
    pub current_version: u32,
    pub state: OtaState,
}

impl OtaReceiver {
    pub fn new(signing_key: [u8; 32], current_version: u32) -> Self {
        Self {
            signing_key,
            current_version,
            state: OtaState::Idle,
        }
    }

    /// Process an OTA header. Returns Ok if signature is valid and version is newer.
    pub fn on_header(&mut self, header: OtaHeader) -> Result<(), OtaError> {
        // Reject old firmware (rollback protection)
        if header.version_counter <= self.current_version {
            self.state = OtaState::Failed(OtaError::VersionTooOld);
            return Err(OtaError::VersionTooOld);
        }

        // Verify Ed25519 signature over the image hash
        if !torc_protocol::auth::verify_firmware_signature(
            &self.signing_key,
            &header.image_hash,
            &header.signature,
        ) {
            self.state = OtaState::Failed(OtaError::BadSignature);
            return Err(OtaError::BadSignature);
        }

        self.state = OtaState::Receiving {
            header,
            bytes_received: 0,
            chunk_index: 0,
        };
        Ok(())
    }

    // TODO: on_chunk(), finalize(), abort()
}
