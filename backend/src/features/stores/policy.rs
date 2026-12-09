//! Pure validation for stores and products. No I/O; unit-tested directly.
//! Lengths count characters (not bytes) so non-Latin names get the same room.

use uuid::Uuid;

use crate::core::error::AppError;

pub const NAME_MAX: usize = 80;
pub const STORE_DESCRIPTION_MAX: usize = 2000;
pub const TITLE_MAX: usize = 120;
pub const PRODUCT_DESCRIPTION_MAX: usize = 4000;
pub const URL_MAX: usize = 2048;
pub const IMAGES_MAX: usize = 10;
pub const KEY_MAX: usize = 512;
/// 10 billion minor units (₹10 crore): far above any real product.
pub const MAX_PRICE_MINOR: i64 = 10_000_000_000;
/// Stores one user may own (archived ones included).
pub const STORES_PER_USER_MAX: i64 = 10;
/// Products in one store.
pub const PRODUCTS_PER_STORE_MAX: i64 = 500;

fn bad(msg: impl Into<String>) -> AppError {
    AppError::bad_request(msg)
}

/// Trim and require 1..=`max` characters.
fn required(field: &str, raw: &str, max: usize) -> Result<String, AppError> {
    let v = raw.trim();
    if v.is_empty() || v.chars().count() > max {
        return Err(bad(format!("{field} must be 1–{max} characters")));
    }
    Ok(v.to_string())
}

pub fn clean_name(raw: &str) -> Result<String, AppError> {
    required("name", raw, NAME_MAX)
}

pub fn clean_title(raw: &str) -> Result<String, AppError> {
    required("title", raw, TITLE_MAX)
}

pub fn check_text(field: &str, value: &str, max: usize) -> Result<(), AppError> {
    if value.chars().count() > max {
        return Err(bad(format!("{field} must be {max} characters or fewer")));
    }
    Ok(())
}

pub fn check_price(price_minor: i64) -> Result<(), AppError> {
    if !(0..=MAX_PRICE_MINOR).contains(&price_minor) {
        return Err(bad("price_minor must be between 0 and 10000000000"));
    }
    Ok(())
}

/// ISO 4217-shaped code, upper-cased; `None` → INR.
pub fn clean_currency(raw: Option<&str>) -> Result<String, AppError> {
    let Some(raw) = raw else {
        return Ok("INR".into());
    };
    let code = raw.trim().to_ascii_uppercase();
    if code.len() != 3 || !code.bytes().all(|b| b.is_ascii_uppercase()) {
        return Err(bad("currency must be a 3-letter code such as INR"));
    }
    Ok(code)
}

/// `http(s)://host…`, no whitespace or control characters, ≤ 2048 chars.
pub fn check_url(url: &str) -> Result<(), AppError> {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"));
    let ok = url.len() <= URL_MAX
        && !url.chars().any(|c| c.is_whitespace() || c.is_control())
        && rest.is_some_and(|r| {
            let host = r.split(['/', '?', '#']).next().unwrap_or("");
            !host.is_empty()
        });
    if !ok {
        return Err(bad("external_url must be an http(s) link"));
    }
    Ok(())
}

pub fn check_stock(stock: Option<i32>) -> Result<(), AppError> {
    if stock.is_some_and(|s| s < 0) {
        return Err(bad("stock cannot be negative"));
    }
    Ok(())
}

/// Object keys uploaded through `POST /stores/uploads` live under
/// `stores/{owner}/`; anything else (URLs, other users' keys) is refused.
pub fn check_image_key(owner: Uuid, key: &str) -> Result<(), AppError> {
    let prefix = format!("stores/{owner}/");
    let ok = key.len() <= KEY_MAX
        && key.starts_with(&prefix)
        && key.len() > prefix.len()
        && !key.split('/').any(|seg| seg.is_empty() || seg == "..")
        && !key.chars().any(|c| c.is_whitespace() || c.is_control());
    if !ok {
        return Err(bad("image key does not belong to you"));
    }
    Ok(())
}

pub fn check_image_keys(owner: Uuid, keys: &[String]) -> Result<(), AppError> {
    if keys.len() > IMAGES_MAX {
        return Err(bad("a product can have at most 10 images"));
    }
    for (i, key) in keys.iter().enumerate() {
        check_image_key(owner, key)?;
        if keys[..i].contains(key) {
            return Err(bad("duplicate image key"));
        }
    }
    Ok(())
}

/// Status a client may set with PATCH (`archived` only via DELETE).
pub fn check_store_status(status: &str) -> Result<(), AppError> {
    match status {
        "active" | "paused" => Ok(()),
        _ => Err(bad("status must be active or paused")),
    }
}

pub fn image_extension(content_type: &str) -> Result<&'static str, AppError> {
    match content_type {
        "image/jpeg" => Ok("jpg"),
        "image/png" => Ok("png"),
        "image/webp" => Ok("webp"),
        _ => Err(bad("content_type must be jpeg, png or webp")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    #[test]
    fn name_is_trimmed_and_bounded_in_characters() {
        assert_eq!(clean_name("  Chai Shop  ").unwrap(), "Chai Shop");
        assert!(clean_name("   ").is_err());
        assert!(clean_name(&"x".repeat(81)).is_err());
        // 80 multi-byte characters are fine: limits count characters, not bytes.
        assert!(clean_name(&"चाय".repeat(26)).is_ok());
    }

    #[test]
    fn description_is_bounded() {
        assert!(check_text("description", &"a".repeat(2000), 2000).is_ok());
        assert!(check_text("description", &"a".repeat(2001), 2000).is_err());
    }

    #[test]
    fn title_is_trimmed_and_required() {
        assert_eq!(clean_title(" Mug ").unwrap(), "Mug");
        assert!(clean_title("").is_err());
        assert!(clean_title(&"t".repeat(121)).is_err());
    }

    #[test]
    fn price_must_be_non_negative_and_bounded() {
        assert!(check_price(0).is_ok());
        assert!(check_price(49_900).is_ok());
        assert!(check_price(-1).is_err());
        assert!(check_price(MAX_PRICE_MINOR + 1).is_err());
    }

    #[test]
    fn currency_is_three_uppercase_letters_and_defaults_to_inr() {
        assert_eq!(clean_currency(None).unwrap(), "INR");
        assert_eq!(clean_currency(Some("usd")).unwrap(), "USD");
        for bad in ["", "RUPEE", "U$D", "₹₹₹"] {
            assert!(clean_currency(Some(bad)).is_err(), "{bad}");
        }
    }

    #[test]
    fn external_url_must_be_http_with_a_host() {
        assert!(check_url("https://shop.example.test/p/1?ref=circleup").is_ok());
        assert!(check_url("http://localhost:8080/x").is_ok());
        for bad in [
            "",
            "javascript:alert(1)",
            "ftp://x.test/a",
            "https://",
            "https:// spaced.test",
            "https://a.test/\nnext",
        ] {
            assert!(check_url(bad).is_err(), "{bad:?}");
        }
        assert!(check_url(&format!("https://a.test/{}", "p".repeat(2048))).is_err());
    }

    #[test]
    fn stock_cannot_be_negative() {
        assert!(check_stock(None).is_ok());
        assert!(check_stock(Some(0)).is_ok());
        assert!(check_stock(Some(-1)).is_err());
    }

    #[test]
    fn image_keys_must_be_in_the_owners_namespace_and_bounded() {
        let me = Uuid::from_u128(7);
        let mine = format!("stores/{me}/a.jpg");
        assert!(check_image_key(me, &mine).is_ok());
        assert!(check_image_key(me, &format!("stores/{}/a.jpg", Uuid::from_u128(8))).is_err());
        assert!(check_image_key(me, &format!("stores/{me}/../x.jpg")).is_err());
        assert!(check_image_key(me, "https://evil.test/a.jpg").is_err());

        let ten: Vec<String> = (0..10).map(|i| format!("stores/{me}/{i}.jpg")).collect();
        assert!(check_image_keys(me, &ten).is_ok());
        let mut eleven = ten.clone();
        eleven.push(format!("stores/{me}/x.jpg"));
        assert!(check_image_keys(me, &eleven).is_err());
        let dup = vec![mine.clone(), mine];
        assert!(check_image_keys(me, &dup).is_err());
    }

    #[test]
    fn store_status_values_are_closed() {
        assert!(check_store_status("active").is_ok());
        assert!(check_store_status("paused").is_ok());
        // `archived` is reached through DELETE only.
        assert!(check_store_status("archived").is_err());
        assert!(check_store_status("deleted").is_err());
    }

    #[test]
    fn upload_content_types_map_to_extensions() {
        assert_eq!(image_extension("image/jpeg").unwrap(), "jpg");
        assert_eq!(image_extension("image/png").unwrap(), "png");
        assert_eq!(image_extension("image/webp").unwrap(), "webp");
        assert!(image_extension("image/svg+xml").is_err());
    }
}
