//! Pure domain values for the wallet: currency, bounds, tiers, fees, chains.

use serde::{Deserialize, Serialize};

use crate::core::error::AppError;

/// The only currency. All amounts are minor units (paise).
pub const CURRENCY: &str = "INR";
/// Smallest top-up: ₹1.
pub const MIN_TOPUP_MINOR: i64 = 100;
/// Largest top-up per intent: ₹10,000.
pub const MAX_TOPUP_MINOR: i64 = 1_000_000;
/// Smallest payout request: ₹100.
pub const MIN_PAYOUT_MINOR: i64 = 10_000;
/// Platform fee on superlikes, percent.
pub const PLATFORM_FEE_PERCENT: i64 = 10;
/// Fake test rate: wei per paisa.
pub const WEI_PER_PAISA: u128 = 10_000_000_000;
/// Fake test rate: lamports per paisa.
pub const LAMPORTS_PER_PAISA: u128 = 1_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Chain {
    Evm,
    Solana,
}

impl Chain {
    pub fn as_str(self) -> &'static str {
        match self {
            Chain::Evm => "evm",
            Chain::Solana => "solana",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "evm" => Some(Chain::Evm),
            "solana" => Some(Chain::Solana),
            _ => None,
        }
    }

    /// Validate an address for this chain and return its canonical form
    /// (EVM: lowercase `0x` + 40 hex; Solana: base58 of a valid ed25519 key).
    pub fn normalize_address(self, raw: &str) -> Result<String, AppError> {
        let bad = || AppError::bad_request(format!("invalid {} address", self.as_str()));
        match self {
            Chain::Evm => {
                let hex = raw.strip_prefix("0x").ok_or_else(bad)?;
                if hex.len() != 40 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
                    return Err(bad());
                }
                Ok(format!("0x{}", hex.to_ascii_lowercase()))
            }
            Chain::Solana => {
                if raw.len() > 64 {
                    return Err(bad());
                }
                let bytes = bs58::decode(raw).into_vec().map_err(|_| bad())?;
                let key: [u8; 32] = bytes.try_into().map_err(|_| bad())?;
                ed25519_dalek::VerifyingKey::from_bytes(&key).map_err(|_| bad())?;
                Ok(raw.to_string())
            }
        }
    }

    /// `(amount in base units, unit name)` for a top-up of `amount_minor`.
    pub fn quote(self, amount_minor: i64) -> (u128, &'static str) {
        let paise = amount_minor.max(0) as u128;
        match self {
            Chain::Evm => (paise * WEI_PER_PAISA, "wei"),
            Chain::Solana => (paise * LAMPORTS_PER_PAISA, "lamports"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PaymentMethod {
    Upi,
    Evm,
    Solana,
}

impl PaymentMethod {
    pub fn as_str(self) -> &'static str {
        match self {
            PaymentMethod::Upi => "upi",
            PaymentMethod::Evm => "evm",
            PaymentMethod::Solana => "solana",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "upi" => Some(PaymentMethod::Upi),
            "evm" => Some(PaymentMethod::Evm),
            "solana" => Some(PaymentMethod::Solana),
            _ => None,
        }
    }

    pub fn chain(self) -> Option<Chain> {
        match self {
            PaymentMethod::Upi => None,
            PaymentMethod::Evm => Some(Chain::Evm),
            PaymentMethod::Solana => Some(Chain::Solana),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ContentType {
    Post,
    Video,
}

impl ContentType {
    pub fn as_str(self) -> &'static str {
        match self {
            ContentType::Post => "post",
            ContentType::Video => "video",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "post" => Some(ContentType::Post),
            "video" => Some(ContentType::Video),
            _ => None,
        }
    }
}

/// Superlike tier: 1x / 5x / 10x of ₹10.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tier(u8);

impl Tier {
    pub const UNIT_MINOR: i64 = 1_000;

    pub fn new(units: i64) -> Result<Self, AppError> {
        match units {
            1 | 5 | 10 => Ok(Tier(units as u8)),
            _ => Err(AppError::bad_request("tier must be 1, 5 or 10")),
        }
    }

    pub fn units(self) -> i64 {
        self.0 as i64
    }

    pub fn amount_minor(self) -> i64 {
        self.units() * Self::UNIT_MINOR
    }
}

/// `(fee, creator_share)` for a superlike of `amount_minor`. Fee rounds down.
pub fn split_fee(amount_minor: i64) -> (i64, i64) {
    let fee = amount_minor * PLATFORM_FEE_PERCENT / 100;
    (fee, amount_minor - fee)
}

pub fn validate_topup_amount(amount_minor: i64) -> Result<(), AppError> {
    if (MIN_TOPUP_MINOR..=MAX_TOPUP_MINOR).contains(&amount_minor) {
        Ok(())
    } else {
        Err(AppError::bad_request(format!(
            "amount_minor must be between {MIN_TOPUP_MINOR} and {MAX_TOPUP_MINOR}"
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiers_are_only_1_5_10_and_cost_ten_rupees_per_unit() {
        assert_eq!(Tier::new(1).unwrap().amount_minor(), 1_000);
        assert_eq!(Tier::new(5).unwrap().amount_minor(), 5_000);
        assert_eq!(Tier::new(10).unwrap().amount_minor(), 10_000);
        for bad in [0, 2, 3, 11, -1, 100, i64::MAX, i64::MIN] {
            assert!(Tier::new(bad).is_err(), "tier {bad} accepted");
        }
    }

    #[test]
    fn fee_is_ten_percent_rounded_down_and_parts_add_up() {
        assert_eq!(split_fee(1_000), (100, 900));
        assert_eq!(split_fee(10_000), (1_000, 9_000));
        assert_eq!(split_fee(9), (0, 9));
        assert_eq!(split_fee(19), (1, 18));
        for amount in [1, 7, 99, 101, 12_345, 1_000_000] {
            let (fee, creator) = split_fee(amount);
            assert_eq!(fee + creator, amount);
            assert!(fee >= 0 && creator > 0);
        }
    }

    #[test]
    fn topup_amount_is_bounded() {
        assert!(validate_topup_amount(MIN_TOPUP_MINOR).is_ok());
        assert!(validate_topup_amount(MAX_TOPUP_MINOR).is_ok());
        for bad in [
            0,
            -100,
            MIN_TOPUP_MINOR - 1,
            MAX_TOPUP_MINOR + 1,
            i64::MAX,
            i64::MIN,
        ] {
            assert!(validate_topup_amount(bad).is_err(), "{bad} accepted");
        }
    }

    #[test]
    fn enums_round_trip_through_strings() {
        for c in [Chain::Evm, Chain::Solana] {
            assert_eq!(Chain::parse(c.as_str()), Some(c));
        }
        for m in [
            PaymentMethod::Upi,
            PaymentMethod::Evm,
            PaymentMethod::Solana,
        ] {
            assert_eq!(PaymentMethod::parse(m.as_str()), Some(m));
        }
        for t in [ContentType::Post, ContentType::Video] {
            assert_eq!(ContentType::parse(t.as_str()), Some(t));
        }
        assert_eq!(Chain::parse("EVM"), None);
        assert_eq!(PaymentMethod::parse("bitcoin"), None);
        assert_eq!(ContentType::parse("reel"), None);
        assert_eq!(PaymentMethod::Upi.chain(), None);
        assert_eq!(PaymentMethod::Evm.chain(), Some(Chain::Evm));
        assert_eq!(PaymentMethod::Solana.chain(), Some(Chain::Solana));
    }

    #[test]
    fn evm_addresses_are_validated_and_lowercased() {
        let mixed = "0x52908400098527886E0F7030069857D2E4169EE7";
        assert_eq!(
            Chain::Evm.normalize_address(mixed).unwrap(),
            "0x52908400098527886e0f7030069857d2e4169ee7"
        );
        for bad in [
            "",
            "0x",
            "52908400098527886E0F7030069857D2E4169EE7",
            "0x52908400098527886E0F7030069857D2E4169EE",
            "0x52908400098527886E0F7030069857D2E4169EE7a",
            "0xZZ908400098527886E0F7030069857D2E4169EE7",
            "0x52908400098527886E0F7030069857D2E4169EÉ",
        ] {
            assert!(
                Chain::Evm.normalize_address(bad).is_err(),
                "{bad:?} accepted"
            );
        }
    }

    #[test]
    fn solana_addresses_must_be_base58_ed25519_keys() {
        let key = ed25519_dalek::SigningKey::from_bytes(&[9u8; 32]).verifying_key();
        let addr = bs58::encode(key.as_bytes()).into_string();
        assert_eq!(Chain::Solana.normalize_address(&addr).unwrap(), addr);
        let short = bs58::encode([1u8; 31]).into_string();
        for bad in ["", "0OIl", short.as_str(), "not base58!", &"1".repeat(200)] {
            assert!(
                Chain::Solana.normalize_address(bad).is_err(),
                "{bad:?} accepted"
            );
        }
    }

    #[test]
    fn crypto_quotes_use_the_fake_test_rates() {
        assert_eq!(Chain::Evm.quote(100), (1_000_000_000_000, "wei"));
        assert_eq!(Chain::Solana.quote(100), (100_000, "lamports"));
        assert_eq!(Chain::Evm.quote(MAX_TOPUP_MINOR).0, 10_000_000_000_000_000);
    }
}
