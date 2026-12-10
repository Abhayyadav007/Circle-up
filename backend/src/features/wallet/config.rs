//! Wallet configuration (TEST MODE ONLY). Every default is safe: mock chain
//! verifier, fake receiver addresses, webhook disabled.

use crate::core::error::AppError;

use super::mock::{EvmTestKey, SolanaTestKey};
use super::model::Chain;

/// Which [`super::chain::ChainVerifier`] to build.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChainVerifierKind {
    /// In-memory table (default). Unknown tx hashes are "not found".
    Mock,
    /// Public JSON-RPC, Sepolia + Solana devnet only.
    Testnet,
}

#[derive(Debug, Clone)]
pub struct WalletConfig {
    /// `WALLET_MOCK_PAYMENTS` (default true): enables `POST .../mock-confirm`.
    pub mock_payments: bool,
    /// `WALLET_WEBHOOK_SECRET`: HMAC key for the UPI webhook; `None` disables it.
    pub webhook_secret: Option<String>,
    /// `WALLET_CHAIN_VERIFIER` = `mock` (default) | `testnet`.
    pub chain_verifier: ChainVerifierKind,
    /// `WALLET_EVM_RPC_URL` (Sepolia).
    pub evm_rpc_url: String,
    /// `WALLET_SOLANA_RPC_URL` (devnet).
    pub solana_rpc_url: String,
    /// `WALLET_UPI_VPA` / `WALLET_UPI_NAME`: payee shown in the UPI deep link.
    pub upi_payee_vpa: String,
    pub upi_payee_name: String,
    /// `WALLET_EVM_RECEIVER` / `WALLET_SOLANA_RECEIVER`: platform test addresses (canonical).
    pub evm_receiver: String,
    pub solana_receiver: String,
}

impl WalletConfig {
    pub fn from_lookup(get: impl Fn(&str) -> Option<String>) -> Result<Self, AppError> {
        let bool_of = |key: &str, default: bool| match get(key).as_deref() {
            None | Some("") => Ok(default),
            Some(v) => v
                .parse::<bool>()
                .map_err(|e| AppError::Config(format!("invalid {key}: {e}"))),
        };
        let chain_verifier = match get("WALLET_CHAIN_VERIFIER").as_deref() {
            None | Some("") | Some("mock") => ChainVerifierKind::Mock,
            Some("testnet") => ChainVerifierKind::Testnet,
            Some(other) => {
                return Err(AppError::Config(format!(
                    "invalid WALLET_CHAIN_VERIFIER: {other} (mock | testnet)"
                )))
            }
        };
        let address = |key: &str, chain: Chain, default: String| {
            let raw = get(key).filter(|v| !v.is_empty()).unwrap_or(default);
            chain
                .normalize_address(&raw)
                .map_err(|_| AppError::Config(format!("invalid {key}")))
        };
        let text = |key: &str, default: &str| {
            get(key)
                .filter(|v| !v.is_empty())
                .unwrap_or_else(|| default.to_string())
        };
        Ok(WalletConfig {
            mock_payments: bool_of("WALLET_MOCK_PAYMENTS", true)?,
            webhook_secret: get("WALLET_WEBHOOK_SECRET").filter(|v| !v.is_empty()),
            chain_verifier,
            evm_rpc_url: text(
                "WALLET_EVM_RPC_URL",
                "https://ethereum-sepolia-rpc.publicnode.com",
            ),
            solana_rpc_url: text("WALLET_SOLANA_RPC_URL", "https://api.devnet.solana.com"),
            upi_payee_vpa: text("WALLET_UPI_VPA", "circleup.test@upi"),
            upi_payee_name: text("WALLET_UPI_NAME", "Circleup Test"),
            // Defaults are public mock test keys: testnet/test credits only, never real funds.
            evm_receiver: address(
                "WALLET_EVM_RECEIVER",
                Chain::Evm,
                EvmTestKey::new(200).address(),
            )?,
            solana_receiver: address(
                "WALLET_SOLANA_RECEIVER",
                Chain::Solana,
                SolanaTestKey::new(200).address(),
            )?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lookup(pairs: Vec<(&'static str, String)>) -> impl Fn(&str) -> Option<String> {
        move |k| {
            pairs
                .iter()
                .find(|(key, _)| *key == k)
                .map(|(_, v)| v.clone())
        }
    }

    #[test]
    fn defaults_are_test_mode_and_safe() {
        let c = WalletConfig::from_lookup(lookup(vec![])).unwrap();
        assert!(c.mock_payments);
        assert_eq!(c.webhook_secret, None);
        assert_eq!(c.chain_verifier, ChainVerifierKind::Mock);
        assert!(c.evm_rpc_url.contains("sepolia"));
        assert!(c.solana_rpc_url.contains("devnet"));
        assert_eq!(c.upi_payee_vpa, "circleup.test@upi");
        assert_eq!(
            Chain::Evm.normalize_address(&c.evm_receiver).unwrap(),
            c.evm_receiver
        );
        assert_eq!(
            Chain::Solana.normalize_address(&c.solana_receiver).unwrap(),
            c.solana_receiver
        );
    }

    #[test]
    fn overrides_are_parsed_and_addresses_canonicalised() {
        let evm = EvmTestKey::new(5)
            .address()
            .to_uppercase()
            .replace("0X", "0x");
        let sol = SolanaTestKey::new(5).address();
        let c = WalletConfig::from_lookup(lookup(vec![
            ("WALLET_MOCK_PAYMENTS", "false".into()),
            ("WALLET_WEBHOOK_SECRET", "whsec".into()),
            ("WALLET_CHAIN_VERIFIER", "testnet".into()),
            ("WALLET_EVM_RECEIVER", evm.clone()),
            ("WALLET_SOLANA_RECEIVER", sol.clone()),
        ]))
        .unwrap();
        assert!(!c.mock_payments);
        assert_eq!(c.webhook_secret.as_deref(), Some("whsec"));
        assert_eq!(c.chain_verifier, ChainVerifierKind::Testnet);
        assert_eq!(c.evm_receiver, evm.to_lowercase());
        assert_eq!(c.solana_receiver, sol);
    }

    #[test]
    fn bad_values_are_config_errors() {
        for pairs in [
            vec![("WALLET_CHAIN_VERIFIER", "mainnet".to_string())],
            vec![("WALLET_MOCK_PAYMENTS", "maybe".to_string())],
            vec![("WALLET_EVM_RECEIVER", "0x123".to_string())],
            vec![("WALLET_SOLANA_RECEIVER", "nope".to_string())],
        ] {
            assert!(matches!(
                WalletConfig::from_lookup(lookup(pairs)),
                Err(AppError::Config(_))
            ));
        }
    }
}
