//! Wallet-ownership proofs, verified locally (no network):
//!
//! * EVM: `personal_sign` (EIP-191) — recover the secp256k1 signer and compare
//!   its address.
//! * Solana: ed25519 signature over the raw UTF-8 message (Phantom
//!   `signMessage`).

use k256::ecdsa::{RecoveryId, Signature, VerifyingKey};
use sha3::{Digest, Keccak256};

use crate::core::error::AppError;

use super::model::Chain;

/// Longest signature string accepted before decoding (hex / base58).
const MAX_SIGNATURE_CHARS: usize = 200;

/// The exact text a wallet signs to prove ownership.
pub fn link_message(chain: Chain, address: &str, nonce: &str) -> String {
    format!(
        "Circleup wallet link\naddress: {address}\nchain: {}\nnonce: {nonce}",
        chain.as_str()
    )
}

/// keccak256("\x19Ethereum Signed Message:\n" + len + message).
pub fn eip191_hash(message: &[u8]) -> [u8; 32] {
    let mut h = Keccak256::new();
    h.update(format!("\x19Ethereum Signed Message:\n{}", message.len()).as_bytes());
    h.update(message);
    h.finalize().into()
}

/// Lowercase `0x` address of a secp256k1 public key.
pub fn evm_address(key: &VerifyingKey) -> String {
    let point = key.to_encoded_point(false);
    let hash = Keccak256::digest(&point.as_bytes()[1..]);
    format!("0x{}", hex::encode(&hash[12..]))
}

/// Check that `signature` over `message` was made by `address` (canonical form).
pub fn verify(chain: Chain, address: &str, message: &str, signature: &str) -> Result<(), AppError> {
    let bad = || AppError::bad_request("invalid signature");
    if signature.len() > MAX_SIGNATURE_CHARS {
        return Err(bad());
    }
    match chain {
        Chain::Evm => {
            let raw = hex::decode(signature.strip_prefix("0x").unwrap_or(signature))
                .map_err(|_| bad())?;
            if raw.len() != 65 {
                return Err(bad());
            }
            let v = match raw[64] {
                0 | 1 => raw[64],
                27 | 28 => raw[64] - 27,
                _ => return Err(bad()),
            };
            let sig = Signature::from_slice(&raw[..64]).map_err(|_| bad())?;
            let rec = RecoveryId::from_byte(v).ok_or_else(bad)?;
            let key =
                VerifyingKey::recover_from_prehash(&eip191_hash(message.as_bytes()), &sig, rec)
                    .map_err(|_| bad())?;
            if evm_address(&key) == address.to_ascii_lowercase() {
                Ok(())
            } else {
                Err(bad())
            }
        }
        Chain::Solana => {
            let key_bytes: [u8; 32] = bs58::decode(address)
                .into_vec()
                .map_err(|_| bad())?
                .try_into()
                .map_err(|_| bad())?;
            let key = ed25519_dalek::VerifyingKey::from_bytes(&key_bytes).map_err(|_| bad())?;
            let sig_bytes: [u8; 64] = bs58::decode(signature)
                .into_vec()
                .map_err(|_| bad())?
                .try_into()
                .map_err(|_| bad())?;
            key.verify_strict(
                message.as_bytes(),
                &ed25519_dalek::Signature::from_bytes(&sig_bytes),
            )
            .map_err(|_| bad())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::features::wallet::mock::{EvmTestKey, SolanaTestKey};

    #[test]
    fn link_message_names_address_chain_and_nonce() {
        let m = link_message(Chain::Evm, "0xabc", "n123");
        assert_eq!(
            m,
            "Circleup wallet link\naddress: 0xabc\nchain: evm\nnonce: n123"
        );
    }

    #[test]
    fn eip191_hash_matches_the_known_vector() {
        // personal_sign("hello") digest, as computed by ethers/web3.
        assert_eq!(
            hex::encode(eip191_hash(b"hello")),
            "50b2c43fd39106bafbba0da34fc430e1f91e3c96ea2acee2bc34119f92b37750"
        );
    }

    #[test]
    fn evm_address_matches_the_known_vector() {
        // Private key 1 → the well-known address 0x7e5f…bdf.
        let mut one = [0u8; 32];
        one[31] = 1;
        let key = k256::ecdsa::SigningKey::from_bytes(&one.into()).unwrap();
        assert_eq!(
            evm_address(key.verifying_key()),
            "0x7e5f4552091a69125d5dfcb7b8c2659029395bdf"
        );
    }

    #[test]
    fn evm_signature_from_the_owner_verifies() {
        let key = EvmTestKey::new(1);
        let msg = link_message(Chain::Evm, &key.address(), "nonce-1");
        verify(Chain::Evm, &key.address(), &msg, &key.sign(&msg)).unwrap();
    }

    #[test]
    fn evm_v_may_be_0_or_1_as_some_wallets_send() {
        let key = EvmTestKey::new(2);
        let msg = "m";
        let sig = key.sign(msg);
        let v = u8::from_str_radix(&sig[sig.len() - 2..], 16).unwrap();
        let low = format!("{}{:02x}", &sig[..sig.len() - 2], v - 27);
        verify(Chain::Evm, &key.address(), msg, &low).unwrap();
    }

    #[test]
    fn evm_rejects_wrong_signer_message_or_malformed_input() {
        let (a, b) = (EvmTestKey::new(3), EvmTestKey::new(4));
        let sig = a.sign("msg");
        assert!(verify(Chain::Evm, &b.address(), "msg", &sig).is_err());
        assert!(verify(Chain::Evm, &a.address(), "other", &sig).is_err());
        let truncated = &sig[..sig.len() - 2];
        let bad_v = format!("{}1f", &sig[..sig.len() - 2]);
        for bad in ["", "0x", "zz", truncated, bad_v.as_str(), &"0x".repeat(500)] {
            assert!(
                verify(Chain::Evm, &a.address(), "msg", bad).is_err(),
                "{bad:?}"
            );
        }
        let zero = format!("0x{}1b", "00".repeat(64));
        assert!(verify(Chain::Evm, &a.address(), "msg", &zero).is_err());
    }

    #[test]
    fn solana_signature_from_the_owner_verifies() {
        let key = SolanaTestKey::new(1);
        let msg = link_message(Chain::Solana, &key.address(), "nonce-2 ✓ ünïcode");
        verify(Chain::Solana, &key.address(), &msg, &key.sign(&msg)).unwrap();
    }

    #[test]
    fn solana_rejects_wrong_signer_message_or_malformed_input() {
        let (a, b) = (SolanaTestKey::new(1), SolanaTestKey::new(2));
        let sig = a.sign("msg");
        assert!(verify(Chain::Solana, &b.address(), "msg", &sig).is_err());
        assert!(verify(Chain::Solana, &a.address(), "msg2", &sig).is_err());
        let short = bs58::encode([7u8; 63]).into_string();
        for bad in ["", "0OIl", short.as_str(), &"1".repeat(500)] {
            assert!(
                verify(Chain::Solana, &a.address(), "msg", bad).is_err(),
                "{bad:?}"
            );
        }
        assert!(verify(Chain::Solana, "not-a-key", "msg", &sig).is_err());
    }
}
