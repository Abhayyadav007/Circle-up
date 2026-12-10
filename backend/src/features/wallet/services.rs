//! The wallet's external dependencies, assembled once into [`AppState`]:
//! the payment providers (UPI + crypto) and the chain verifier behind them.
//!
//! [`AppState`]: crate::core::state::AppState

use std::sync::Arc;

use super::chain::{ChainVerifier, HttpTransport, JsonRpcChainVerifier, MockChainVerifier};
use super::config::{ChainVerifierKind, WalletConfig};
use super::model::{Chain, PaymentMethod};
use super::payments::{CryptoProvider, PaymentProvider, UpiProvider};

pub struct WalletServices {
    upi: UpiProvider,
    evm: CryptoProvider,
    solana: CryptoProvider,
    /// `POST .../mock-confirm` is available (test mode).
    pub mock_payments: bool,
    /// UPI webhook HMAC key; `None` = webhook disabled.
    pub webhook_secret: Option<String>,
}

impl WalletServices {
    pub fn new(cfg: &WalletConfig, chain: Arc<dyn ChainVerifier>) -> Self {
        WalletServices {
            upi: UpiProvider {
                payee_vpa: cfg.upi_payee_vpa.clone(),
                payee_name: cfg.upi_payee_name.clone(),
            },
            evm: CryptoProvider {
                chain: Chain::Evm,
                receiver: cfg.evm_receiver.clone(),
                verifier: chain.clone(),
            },
            solana: CryptoProvider {
                chain: Chain::Solana,
                receiver: cfg.solana_receiver.clone(),
                verifier: chain,
            },
            mock_payments: cfg.mock_payments,
            webhook_secret: cfg.webhook_secret.clone(),
        }
    }

    pub fn provider(&self, method: PaymentMethod) -> &dyn PaymentProvider {
        match method {
            PaymentMethod::Upi => &self.upi,
            PaymentMethod::Evm => &self.evm,
            PaymentMethod::Solana => &self.solana,
        }
    }
}

/// The verifier selected by `WALLET_CHAIN_VERIFIER` (mock unless `testnet`).
pub fn build_chain_verifier(cfg: &WalletConfig) -> Arc<dyn ChainVerifier> {
    match cfg.chain_verifier {
        ChainVerifierKind::Mock => Arc::new(MockChainVerifier::new()),
        ChainVerifierKind::Testnet => {
            tracing::warn!(
                evm = %cfg.evm_rpc_url,
                solana = %cfg.solana_rpc_url,
                "wallet: TESTNET chain verifier (Sepolia / Solana devnet only) — test mode, no real money"
            );
            Arc::new(JsonRpcChainVerifier::new(
                HttpTransport::new(),
                &cfg.evm_rpc_url,
                &cfg.solana_rpc_url,
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn providers_match_their_method() {
        let cfg = WalletConfig::from_lookup(|_| None).unwrap();
        let s = WalletServices::new(&cfg, build_chain_verifier(&cfg));
        for m in [
            PaymentMethod::Upi,
            PaymentMethod::Evm,
            PaymentMethod::Solana,
        ] {
            assert_eq!(s.provider(m).method(), m);
        }
        assert!(s.mock_payments);
        assert!(s.webhook_secret.is_none());
    }
}
