-- 0040_stores: creator stores and their products.
--
-- Money is integer minor units + ISO 4217 code (default INR). Image columns
-- hold object keys, never URLs. A store is never hard-deleted by the API
-- (DELETE archives it) so campaign escrow is always refundable.

CREATE TABLE stores (
    id          UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    owner_id    UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    name        TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    logo_key    TEXT,
    status      TEXT NOT NULL DEFAULT 'active',
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at  TIMESTAMPTZ NOT NULL DEFAULT now(),

    CONSTRAINT stores_name_len CHECK (char_length(name) BETWEEN 1 AND 80),
    CONSTRAINT stores_description_len CHECK (char_length(description) <= 2000),
    CONSTRAINT stores_status CHECK (status IN ('active', 'paused', 'archived'))
);

-- "My stores" and a profile's store list, newest first (keyset).
CREATE INDEX stores_owner_created ON stores (owner_id, created_at DESC, id DESC);

CREATE TRIGGER stores_set_updated_at
    BEFORE UPDATE ON stores
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();

CREATE TABLE products (
    id           UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    store_id     UUID NOT NULL REFERENCES stores(id) ON DELETE CASCADE,
    title        TEXT NOT NULL,
    description  TEXT NOT NULL DEFAULT '',
    price_minor  BIGINT NOT NULL,
    currency     TEXT NOT NULL DEFAULT 'INR',
    image_keys   TEXT[] NOT NULL DEFAULT '{}',
    external_url TEXT NOT NULL,
    stock        INTEGER,
    active       BOOLEAN NOT NULL DEFAULT true,
    created_at   TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at   TIMESTAMPTZ NOT NULL DEFAULT now(),

    CONSTRAINT products_title_len CHECK (char_length(title) BETWEEN 1 AND 120),
    CONSTRAINT products_description_len CHECK (char_length(description) <= 4000),
    CONSTRAINT products_price CHECK (price_minor >= 0),
    CONSTRAINT products_currency CHECK (currency ~ '^[A-Z]{3}$'),
    CONSTRAINT products_images CHECK (cardinality(image_keys) <= 10),
    CONSTRAINT products_url CHECK (char_length(external_url) BETWEEN 1 AND 2048),
    CONSTRAINT products_stock CHECK (stock IS NULL OR stock >= 0)
);

-- A store's products, newest first (keyset).
CREATE INDEX products_store_created ON products (store_id, created_at DESC, id DESC);

CREATE TRIGGER products_set_updated_at
    BEFORE UPDATE ON products
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
