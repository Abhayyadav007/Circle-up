//! Payment methods behind [`PaymentProvider`] (TEST MODE ONLY).
//!
//! A provider turns a top-up intent into instructions the client follows
//! outside the app (a UPI deep link, or "send X wei to Y"), and later checks
//! a proof that the payment happened. Crediting the ledger is not its job.

use std::sync::Arc;

use async_trait::async_trait;
use serde::Serialize;
use uuid::Uuid;

use crate::core::error::AppError;

use super::chain::{check_transfer, normalize_tx_hash, ChainVerifier};
use super::model::{Chain, PaymentMethod, CURRENCY};

/// What the client must do to pay.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum Instructions {
    Upi(UpiInstructions),
    Crypto(CryptoInstructions),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UpiInstructions {
    /// `upi://pay?...` — opens Paytm / PhonePe / GPay via the OS chooser.
    pub uri: String,
    pub payee_vpa: String,
    #[serde(rename = "ref")]
    pub reference: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CryptoInstructions {
    pub chain: Chain,
    /// `11155111` (Sepolia) or `devnet`.
    pub chain_id: String,
    pub to: String,
    /// Decimal string: base units can exceed 2^53.
    pub amount_base_units: String,
    pub unit: &'static str,
}

/// The intent facts a provider needs to confirm a payment.
#[derive(Debug, Clone)]
pub struct IntentFacts {
    pub id: Uuid,
    pub amount_minor: i64,
    pub reference: String,
    pub crypto_amount_base_units: Option<u128>,
    pub crypto_to: Option<String>,
}

/// Evidence that a payment happened.
#[derive(Debug, Clone)]
pub enum Proof<'a> {
    /// Test-mode button: trust the caller (gated by `WALLET_MOCK_PAYMENTS`).
    Mock,
    /// A UPI gateway webhook whose HMAC was already verified.
    UpiWebhook { amount_minor: i64 },
    /// An on-chain transaction, plus the caller's linked addresses on that chain.
    TxHash { hash: &'a str, linked: &'a [String] },
}

/// What a successful confirmation established.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Confirmation {
    /// Canonical tx hash for crypto payments (stored to block replays).
    pub tx_hash: Option<String>,
}

#[async_trait]
pub trait PaymentProvider: Send + Sync {
    fn method(&self) -> PaymentMethod;
    fn instructions(&self, intent_id: Uuid, amount_minor: i64) -> Instructions;
    async fn confirm(
        &self,
        intent: &IntentFacts,
        proof: Proof<'_>,
    ) -> Result<Confirmation, AppError>;
}

/// The UPI reference (`tr`) for an intent: ≤ 35 chars, alphanumeric.
pub fn upi_reference(intent_id: Uuid) -> String {
    format!("CU{}", intent_id.simple()).to_ascii_uppercase()
}

/// Percent-encode everything but RFC 3986 unreserved characters (and `@`,
/// which every UPI app expects literally in a VPA).
fn encode(text: &str, keep_at: bool) -> String {
    let mut out = String::with_capacity(text.len());
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) || (keep_at && b == b'@') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// `upi://pay?pa=..&pn=..&am=12.34&cu=INR&tr=..&tn=..`
pub fn upi_uri(payee_vpa: &str, payee_name: &str, amount_minor: i64, reference: &str) -> String {
    format!(
        "upi://pay?pa={}&pn={}&am={}.{:02}&cu={CURRENCY}&tr={}&tn=Circleup%20top-up",
        encode(payee_vpa, true),
        encode(payee_name, false),
        amount_minor / 100,
        amount_minor % 100,
        encode(reference, false),
    )
}

pub struct UpiProvider {
    pub payee_vpa: String,
    pub payee_name: String,
}

#[async_trait]
impl PaymentProvider for UpiProvider {
    fn method(&self) -> PaymentMethod {
        PaymentMethod::Upi
    }

    fn instructions(&self, intent_id: Uuid, amount_minor: i64) -> Instructions {
        let reference = upi_reference(intent_id);
        Instructions::Upi(UpiInstructions {
            uri: upi_uri(&self.payee_vpa, &self.payee_name, amount_minor, &reference),
            payee_vpa: self.payee_vpa.clone(),
            reference,
        })
    }

    async fn confirm(
        &self,
        intent: &IntentFacts,
        proof: Proof<'_>,
    ) -> Result<Confirmation, AppError> {
        match proof {
            Proof::Mock => Ok(Confirmation::default()),
            Proof::UpiWebhook { amount_minor } if amount_minor == intent.amount_minor => {
                Ok(Confirmation::default())
            }
            Proof::UpiWebhook { .. } => {
                Err(AppError::bad_request("amount does not match the intent"))
            }
            Proof::TxHash { .. } => Err(AppError::bad_request("UPI intents are not paid on chain")),
        }
    }
}

pub struct CryptoProvider {
    pub chain: Chain,
    /// Platform receiving address (test-mode, canonical form).
    pub receiver: String,
    pub verifier: Arc<dyn ChainVerifier>,
}

impl CryptoProvider {
    pub fn chain_id(&self) -> &'static str {
        match self.chain {
            Chain::Evm => "11155111",
            Chain::Solana => "devnet",
        }
    }
}

#[async_trait]
impl PaymentProvider for CryptoProvider {
    fn method(&self) -> PaymentMethod {
        match self.chain {
            Chain::Evm => PaymentMethod::Evm,
            Chain::Solana => PaymentMethod::Solana,
        }
    }

    fn instructions(&self, _intent_id: Uuid, amount_minor: i64) -> Instructions {
        let (amount, unit) = self.chain.quote(amount_minor);
        Instructions::Crypto(CryptoInstructions {
            chain: self.chain,
            chain_id: self.chain_id().to_string(),
            to: self.receiver.clone(),
            amount_base_units: amount.to_string(),
            unit,
        })
    }

    async fn confirm(
        &self,
        intent: &IntentFacts,
        proof: Proof<'_>,
    ) -> Result<Confirmation, AppError> {
        match proof {
            Proof::Mock => Ok(Confirmation::default()),
            Proof::UpiWebhook { .. } => {
                Err(AppError::bad_request("crypto intents have no UPI webhook"))
            }
            Proof::TxHash { hash, linked } => {
                let hash = normalize_tx_hash(self.chain, hash)?;
                let transfer = self
                    .verifier
                    .lookup(self.chain, &hash)
                    .await?
                    .ok_or_else(|| AppError::bad_request("transaction not found"))?;
                let expected_to = intent.crypto_to.as_deref().unwrap_or(&self.receiver);
                let min = intent
                    .crypto_amount_base_units
                    .unwrap_or_else(|| self.chain.quote(intent.amount_minor).0);
                check_transfer(self.chain, &transfer, expected_to, min, linked)?;
                Ok(Confirmation {
                    tx_hash: Some(hash),
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::features::wallet::chain::{MockChainVerifier, Transfer};
    use crate::features::wallet::mock::EvmTestKey;

    fn upi() -> UpiProvider {
        UpiProvider {
            payee_vpa: "circleup.test@upi".into(),
            payee_name: "Circleup Test".into(),
        }
    }

    fn facts(amount_minor: i64) -> IntentFacts {
        IntentFacts {
            id: Uuid::from_u128(7),
            amount_minor,
            reference: upi_reference(Uuid::from_u128(7)),
            crypto_amount_base_units: None,
            crypto_to: None,
        }
    }

    #[test]
    fn upi_reference_is_short_and_alphanumeric() {
        let r = upi_reference(Uuid::new_v4());
        assert!(r.len() <= 35 && r.starts_with("CU"));
        assert!(r.bytes().all(|b| b.is_ascii_alphanumeric()));
        assert_ne!(r, upi_reference(Uuid::new_v4()));
    }

    #[test]
    fn upi_uri_formats_rupees_and_encodes_text() {
        assert_eq!(
            upi_uri("circleup.test@upi", "Circleup Test", 12_345, "CU1"),
            "upi://pay?pa=circleup.test@upi&pn=Circleup%20Test&am=123.45&cu=INR&tr=CU1&tn=Circleup%20top-up"
        );
        assert!(upi_uri("a@b", "x", 100, "r").contains("&am=1.00&"));
        assert!(upi_uri("a@b", "x", 5, "r").contains("&am=0.05&"));
        assert!(upi_uri("a@b", "A&B=C", 100, "r").contains("pn=A%26B%3DC&"));
    }

    #[test]
    fn upi_instructions_carry_the_deep_link() {
        let id = Uuid::from_u128(1);
        let Instructions::Upi(i) = upi().instructions(id, 5_000) else {
            panic!()
        };
        assert_eq!(i.reference, upi_reference(id));
        assert_eq!(i.payee_vpa, "circleup.test@upi");
        assert!(i.uri.starts_with("upi://pay?") && i.uri.contains("am=50.00"));
    }

    #[tokio::test]
    async fn upi_accepts_mock_and_exact_webhook_only() {
        let p = upi();
        p.confirm(&facts(5_000), Proof::Mock).await.unwrap();
        p.confirm(
            &facts(5_000),
            Proof::UpiWebhook {
                amount_minor: 5_000,
            },
        )
        .await
        .unwrap();
        assert!(p
            .confirm(
                &facts(5_000),
                Proof::UpiWebhook {
                    amount_minor: 4_999
                }
            )
            .await
            .is_err());
        assert!(p
            .confirm(
                &facts(5_000),
                Proof::TxHash {
                    hash: "0x",
                    linked: &[]
                }
            )
            .await
            .is_err());
    }

    const HASH: &str = "0x88df016429689c079f3b2f6ad39fa052532c56795b733da78a91ebe6a713944b";

    fn evm(mock: Arc<MockChainVerifier>) -> CryptoProvider {
        CryptoProvider {
            chain: Chain::Evm,
            receiver: EvmTestKey::new(200).address(),
            verifier: mock,
        }
    }

    #[test]
    fn crypto_instructions_quote_the_fake_rate_to_the_platform() {
        let p = evm(Arc::new(MockChainVerifier::new()));
        let Instructions::Crypto(i) = p.instructions(Uuid::nil(), 100) else {
            panic!()
        };
        assert_eq!(i.chain, Chain::Evm);
        assert_eq!(i.chain_id, "11155111");
        assert_eq!(i.to, p.receiver);
        assert_eq!(i.amount_base_units, "1000000000000");
        assert_eq!(i.unit, "wei");
    }

    #[tokio::test]
    async fn crypto_confirms_a_matching_transfer_and_returns_the_canonical_hash() {
        let mock = Arc::new(MockChainVerifier::new());
        let p = evm(mock.clone());
        let me = EvmTestKey::new(1).address();
        mock.insert(
            Chain::Evm,
            HASH,
            Transfer {
                from: me.clone(),
                to: p.receiver.clone(),
                amount_base_units: 1_000_000_000_000,
                success: true,
            },
        );
        let mut f = facts(100);
        f.crypto_amount_base_units = Some(1_000_000_000_000);
        f.crypto_to = Some(p.receiver.clone());
        let linked = vec![me];
        let upper = HASH.to_uppercase().replace("0X", "0x");
        let c = p
            .confirm(
                &f,
                Proof::TxHash {
                    hash: &upper,
                    linked: &linked,
                },
            )
            .await
            .unwrap();
        assert_eq!(c.tx_hash.as_deref(), Some(HASH));
    }

    #[tokio::test]
    async fn crypto_rejects_unknown_malformed_or_non_crypto_proofs() {
        let p = evm(Arc::new(MockChainVerifier::new()));
        let mut f = facts(100);
        f.crypto_amount_base_units = Some(1);
        f.crypto_to = Some(p.receiver.clone());
        let err = p
            .confirm(
                &f,
                Proof::TxHash {
                    hash: HASH,
                    linked: &[],
                },
            )
            .await
            .unwrap_err();
        assert!(err.to_string().contains("not found"), "{err}");
        assert!(p
            .confirm(
                &f,
                Proof::TxHash {
                    hash: "nope",
                    linked: &[]
                }
            )
            .await
            .is_err());
        assert!(p
            .confirm(&f, Proof::UpiWebhook { amount_minor: 100 })
            .await
            .is_err());
        p.confirm(&f, Proof::Mock).await.unwrap();
    }
}
