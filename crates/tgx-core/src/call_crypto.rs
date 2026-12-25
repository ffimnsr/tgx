//! Diffie-Hellman key exchange helpers for Telegram phone calls (TD-405).

use num_bigint::BigUint;
use sha2::{Digest, Sha256};

/// Telegram's 2048-bit safe prime used for call key agreement.
const CALL_DH_PRIME: [u8; 256] = [
    0xC7, 0x1C, 0xAE, 0xB9, 0xC6, 0xB1, 0xC9, 0x04, 0x8E, 0x6C, 0x52, 0x2F, 0x70, 0xF1, 0x3F, 0x73,
    0x98, 0x0D, 0x40, 0x23, 0x8E, 0x3E, 0x21, 0xC1, 0x49, 0x34, 0xD0, 0x37, 0x56, 0x3D, 0x93, 0x0F,
    0x48, 0x19, 0x8A, 0x0A, 0xA7, 0xC1, 0x40, 0x58, 0x22, 0x94, 0x93, 0xD2, 0x25, 0x30, 0xF4, 0xDB,
    0xFA, 0x33, 0x6F, 0x6E, 0x0A, 0xC9, 0x25, 0x13, 0x95, 0x43, 0xAE, 0xD4, 0x4C, 0xCE, 0x7C, 0x37,
    0x20, 0xFD, 0x51, 0xF6, 0x94, 0x58, 0x70, 0x5A, 0xC6, 0x8C, 0xD4, 0xFE, 0x6B, 0x6B, 0x13, 0xAB,
    0xDC, 0x97, 0x46, 0x51, 0x29, 0x69, 0x32, 0x84, 0x54, 0xF1, 0x8F, 0xAF, 0x8C, 0x59, 0x5F, 0x64,
    0x24, 0x77, 0xFE, 0x96, 0xBB, 0x2A, 0x94, 0x1D, 0x5B, 0xCD, 0x1D, 0x4A, 0xC8, 0xCC, 0x49, 0x88,
    0x07, 0x08, 0xFA, 0x9B, 0x37, 0x8E, 0x3C, 0x4F, 0x3A, 0x90, 0x60, 0xBE, 0xE6, 0x7C, 0xF9, 0xA4,
    0xA4, 0xA6, 0x95, 0x81, 0x10, 0x51, 0x90, 0x7E, 0x16, 0x27, 0x53, 0xB5, 0x6B, 0x0F, 0x6B, 0x41,
    0x0D, 0xBA, 0x74, 0xD8, 0xA8, 0x4B, 0x2A, 0x14, 0xB3, 0x14, 0x4E, 0x0E, 0xF1, 0x28, 0x47, 0x54,
    0xFD, 0x17, 0xED, 0x95, 0x0D, 0x59, 0x65, 0xB4, 0xB9, 0xDD, 0x46, 0x58, 0x2D, 0xB1, 0x17, 0x8D,
    0x16, 0x9C, 0x6B, 0xC4, 0x65, 0xB0, 0xD6, 0xFF, 0x9C, 0xA3, 0x92, 0x8F, 0xEF, 0x5B, 0x9A, 0xE4,
    0xE4, 0x18, 0xFC, 0x15, 0xE8, 0x3E, 0xBE, 0xA0, 0xF8, 0x7F, 0xA9, 0xFF, 0x5E, 0xED, 0x70, 0x05,
    0x0D, 0xED, 0x28, 0x49, 0xF4, 0x7B, 0xF9, 0x59, 0xD9, 0x56, 0x85, 0x0C, 0xE9, 0x29, 0x85, 0x1F,
    0x0D, 0x81, 0x15, 0xF6, 0x35, 0xB1, 0x05, 0xEE, 0x2E, 0x4E, 0x15, 0xD0, 0x4B, 0x24, 0x54, 0xBF,
    0x6F, 0x4F, 0xAD, 0xF0, 0x34, 0xB1, 0x04, 0x03, 0x11, 0x9C, 0xD8, 0xE3, 0xB9, 0x2F, 0xCC, 0x5B,
];

const GENERATOR: u32 = 3;

/// Local key-exchange state generated for one call leg.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallKeyExchange {
    private: BigUint,
    public: Vec<u8>,
}

/// Shared secret established after both public values are exchanged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallSharedKey {
    pub key: Vec<u8>,
    pub fingerprint: i64,
}

impl CallKeyExchange {
    /// Generate a fresh random private exponent and public value.
    pub fn generate() -> Result<Self, String> {
        let mut entropy = [0u8; 32];
        getrandom::fill(&mut entropy)
            .map_err(|error| format!("failed to gather call key entropy: {error}"))?;
        // Avoid an all-zero exponent while keeping a compact 256-bit scalar.
        entropy[0] |= 0x80;
        entropy[31] |= 0x01;
        Ok(Self::with_private(BigUint::from_bytes_be(&entropy)))
    }

    /// Deterministic constructor used by tests and deterministic fakes.
    pub fn with_private(private: BigUint) -> Self {
        let prime = Self::prime();
        let public_int = BigUint::from(GENERATOR).modpow(&private, &prime);
        Self {
            private,
            public: public_int.to_bytes_be(),
        }
    }

    pub fn prime() -> BigUint {
        BigUint::from_bytes_be(&CALL_DH_PRIME)
    }

    pub fn public_bytes(&self) -> &[u8] {
        &self.public
    }

    pub fn public_hash(&self) -> Vec<u8> {
        Sha256::digest(&self.public).to_vec()
    }

    /// Finish the exchange using the remote side's public value.
    pub fn complete(&self, remote_public: &[u8]) -> CallSharedKey {
        let prime = Self::prime();
        let remote = BigUint::from_bytes_be(remote_public);
        let shared = remote.modpow(&self.private, &prime).to_bytes_be();
        let digest = Sha256::digest(&shared);
        let mut fingerprint_bytes = [0u8; 8];
        fingerprint_bytes.copy_from_slice(&digest[..8]);
        CallSharedKey {
            key: digest.to_vec(),
            fingerprint: i64::from_be_bytes(fingerprint_bytes),
        }
    }
}

/// Verify that a remote fingerprint matches the locally derived shared key.
pub fn verify_call_fingerprint(shared: &CallSharedKey, expected: i64) -> bool {
    shared.fingerprint == expected
}

/// Verify that a peer public value matches the advertised `g_a_hash`.
pub fn verify_public_hash(public: &[u8], expected_hash: &[u8]) -> bool {
    Sha256::digest(public).as_slice() == expected_hash
}

/// Generate a random positive i32 for Telegram `random_id` call fields.
pub fn random_i32() -> Result<i32, String> {
    let mut bytes = [0u8; 4];
    getrandom::fill(&mut bytes)
        .map_err(|error| format!("failed to gather random call id: {error}"))?;
    Ok((i32::from_be_bytes(bytes) & i32::MAX).max(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_sides_derive_same_key_and_fingerprint() {
        let alice = CallKeyExchange::with_private(BigUint::from(12345u64));
        let bob = CallKeyExchange::with_private(BigUint::from(67890u64));
        let alice_key = alice.complete(bob.public_bytes());
        let bob_key = bob.complete(alice.public_bytes());
        assert_eq!(alice_key, bob_key);
        assert!(verify_call_fingerprint(&alice_key, bob_key.fingerprint));
        assert_eq!(alice.public_hash().len(), 32);
        assert!(verify_public_hash(
            alice.public_bytes(),
            &alice.public_hash()
        ));
        assert!(!verify_public_hash(
            bob.public_bytes(),
            &alice.public_hash()
        ));
    }
}
