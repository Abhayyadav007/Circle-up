-- 0051_wallet_links: crypto wallets a user proved they own (signature over a
-- single-use server nonce).

CREATE TABLE wallet_link_nonces (
    id         UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id    UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    chain      TEXT NOT NULL,
    address    TEXT NOT NULL,
    nonce      TEXT NOT NULL UNIQUE,
    expires_at TIMESTAMPTZ NOT NULL,
    used_at    TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),

    CONSTRAINT wallet_link_nonces_chain CHECK (chain IN ('evm', 'solana'))
);

CREATE INDEX wallet_link_nonces_user ON wallet_link_nonces (user_id, created_at DESC);

CREATE TABLE linked_wallets (
    id         UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id    UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    chain      TEXT NOT NULL,
    -- Canonical form: lowercase 0x-hex (EVM) or base58 (Solana).
    address    TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),

    CONSTRAINT linked_wallets_chain CHECK (chain IN ('evm', 'solana')),
    CONSTRAINT linked_wallets_address_len CHECK (char_length(address) BETWEEN 1 AND 64),
    -- An address belongs to at most one user at a time.
    CONSTRAINT linked_wallets_chain_address UNIQUE (chain, address)
);

CREATE INDEX linked_wallets_user ON linked_wallets (user_id, created_at DESC);
