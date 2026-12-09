-- 0043_product_image_variants: which product images have thumb/medium
-- variants. Variant keys are derived from the original key
-- (`posts::variants::variant_keys`), so only the originals are listed here.
-- Generation is best-effort; images not listed fall back to the original.

ALTER TABLE products ADD COLUMN variant_ready TEXT[] NOT NULL DEFAULT '{}';
