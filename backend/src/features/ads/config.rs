//! Ads settings (`ADS_*` env vars). Everything is TEST credits; the grant
//! endpoint is off unless `ADS_TEST_GRANTS=true` (dev/test only).

use crate::core::error::AppError;

use super::policy::Prices;

#[derive(Debug, Clone)]
pub struct AdsConfig {
    /// Enables `POST /ads/credits/grant` (free test credits). Default off.
    pub test_grants: bool,
    /// Largest single grant.
    pub grant_max: i64,
    /// Most credits one user can ever be granted.
    pub grant_lifetime_max: i64,
    /// Fixed test prices: per impression (views) and per click (clicks).
    pub prices: Prices,
    /// Serves per viewer per campaign per rolling 24 h.
    pub frequency_cap: i64,
    /// Even pacing of the daily budget over the UTC day.
    pub pacing: bool,
    /// Test hook: pretend this share of the UTC day has passed (not read
    /// from the environment).
    pub day_fraction_override: Option<f64>,
    /// Seconds after a serve during which its impression/click is accepted.
    pub event_window_secs: i64,
}

impl Default for AdsConfig {
    fn default() -> Self {
        Self {
            test_grants: false,
            grant_max: 100_000,
            grant_lifetime_max: 1_000_000,
            prices: Prices {
                impression: 1,
                click: 10,
            },
            frequency_cap: 3,
            pacing: true,
            day_fraction_override: None,
            event_window_secs: 3_600,
        }
    }
}

impl AdsConfig {
    pub fn from_env() -> Result<Self, AppError> {
        Self::from_lookup(|k| std::env::var(k).ok().filter(|v| !v.is_empty()))
    }

    pub fn from_lookup(get: impl Fn(&str) -> Option<String>) -> Result<Self, AppError> {
        fn parse<T: std::str::FromStr>(
            get: &impl Fn(&str) -> Option<String>,
            key: &str,
            default: T,
        ) -> Result<T, AppError> {
            match get(key) {
                Some(v) => v
                    .parse()
                    .map_err(|_| AppError::Config(format!("invalid {key}: {v}"))),
                None => Ok(default),
            }
        }
        fn positive(key: &str, v: i64) -> Result<i64, AppError> {
            if v > 0 {
                Ok(v)
            } else {
                Err(AppError::Config(format!("{key} must be positive")))
            }
        }
        let d = Self::default();
        Ok(Self {
            test_grants: parse(&get, "ADS_TEST_GRANTS", d.test_grants)?,
            prices: Prices {
                impression: positive(
                    "ADS_IMPRESSION_COST",
                    parse(&get, "ADS_IMPRESSION_COST", d.prices.impression)?,
                )?,
                click: positive(
                    "ADS_CLICK_COST",
                    parse(&get, "ADS_CLICK_COST", d.prices.click)?,
                )?,
            },
            frequency_cap: positive(
                "ADS_FREQUENCY_CAP",
                parse(&get, "ADS_FREQUENCY_CAP", d.frequency_cap)?,
            )?,
            pacing: parse(&get, "ADS_PACING", d.pacing)?,
            ..d
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lookup(pairs: &'static [(&'static str, &'static str)]) -> impl Fn(&str) -> Option<String> {
        move |k| {
            pairs
                .iter()
                .find(|(key, _)| *key == k)
                .map(|(_, v)| v.to_string())
        }
    }

    #[test]
    fn defaults_keep_test_grants_off() {
        let c = AdsConfig::from_lookup(lookup(&[])).unwrap();
        assert!(!c.test_grants);
        assert_eq!(c.prices.impression, 1);
        assert_eq!(c.prices.click, 10);
        assert_eq!(c.frequency_cap, 3);
        assert_eq!(c.grant_max, 100_000);
        assert_eq!(c.grant_lifetime_max, 1_000_000);
        assert!(c.pacing);
        assert_eq!(c.day_fraction_override, None);
    }

    #[test]
    fn env_overrides_are_parsed() {
        let c = AdsConfig::from_lookup(lookup(&[
            ("ADS_TEST_GRANTS", "true"),
            ("ADS_IMPRESSION_COST", "2"),
            ("ADS_CLICK_COST", "25"),
            ("ADS_FREQUENCY_CAP", "5"),
            ("ADS_PACING", "false"),
        ]))
        .unwrap();
        assert!(c.test_grants);
        assert_eq!(c.prices.impression, 2);
        assert_eq!(c.prices.click, 25);
        assert_eq!(c.frequency_cap, 5);
        assert!(!c.pacing);
    }

    #[test]
    fn prices_and_cap_must_be_positive() {
        for bad in [
            &[("ADS_IMPRESSION_COST", "0")][..],
            &[("ADS_CLICK_COST", "-3")][..],
            &[("ADS_FREQUENCY_CAP", "0")][..],
            &[("ADS_TEST_GRANTS", "yes please")][..],
        ] {
            let leaked: &'static [(&'static str, &'static str)] =
                Box::leak(bad.to_vec().into_boxed_slice());
            assert!(AdsConfig::from_lookup(lookup(leaked)).is_err(), "{bad:?}");
        }
    }
}
