//! Mock data for the wallet slice, shared by unit tests, e2e tests and the
//! seeder: deterministic test keys that sign like MetaMask / Phantom.
//!
//! These keys are public test fixtures. They hold nothing, on any chain.

use k256::ecdsa::SigningKey as EvmSigningKey;

use super::signature::eip191_hash;

/// A deterministic EVM key (secp256k1) that signs like `personal_sign`.
pub struct EvmTestKey(EvmSigningKey);

impl EvmTestKey {
    /// `seed` picks one of 255 fixed keys (0 is invalid and maps to 1).
    pub fn new(seed: u8) -> Self {
        let mut bytes = [0u8; 32];
        bytes[31] = seed.max(1);
        bytes[0] = 0x11;
        EvmTestKey(EvmSigningKey::from_bytes(&bytes.into()).expect("valid test key"))
    }

    /// Lowercase `0x` address.
    pub fn address(&self) -> String {
        super::signature::evm_address(self.0.verifying_key())
    }

    /// `0x` + 65-byte hex `r || s || v` with `v ∈ {27, 28}`.
    pub fn sign(&self, message: &str) -> String {
        let (sig, rec) = self
            .0
            .sign_prehash_recoverable(&eip191_hash(message.as_bytes()))
            .expect("sign");
        let mut out = sig.to_bytes().to_vec();
        out.push(27 + rec.to_byte());
        format!("0x{}", hex::encode(out))
    }
}

/// A deterministic Solana key (ed25519) that signs like Phantom `signMessage`.
pub struct SolanaTestKey(ed25519_dalek::SigningKey);

impl SolanaTestKey {
    pub fn new(seed: u8) -> Self {
        let mut bytes = [0x22u8; 32];
        bytes[31] = seed;
        SolanaTestKey(ed25519_dalek::SigningKey::from_bytes(&bytes))
    }

    /// Base58 public key.
    pub fn address(&self) -> String {
        bs58::encode(self.0.verifying_key().as_bytes()).into_string()
    }

    /// Base58 64-byte signature over the UTF-8 message.
    pub fn sign(&self, message: &str) -> String {
        use ed25519_dalek::Signer;
        bs58::encode(self.0.sign(message.as_bytes()).to_bytes()).into_string()
    }
}
