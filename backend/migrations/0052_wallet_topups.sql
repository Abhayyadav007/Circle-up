-- 0052_wallet_topups: payment intents. The user pays outside the app (UPI
-- deep link or an on-chain transfer); a confirmation credits the wallet once.

CREATE TABLE topup_intents (
    id                       UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id                  UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    method                   TEXT NOT NULL,
    amount_minor             BIGINT NOT NULL,
    currency                 CHAR(3) NOT NULL DEFAULT 'INR',
    status                   TEXT NOT NULL DEFAULT 'pending',
    -- UPI `tr` reference (also unique for crypto intents).
    reference                TEXT NOT NULL UNIQUE,
    -- Crypto quote: base units as a decimal string (can exceed BIGINT), receiver.
    crypto_amount_base_units TEXT,
    crypto_to                TEXT,
    -- Canonical tx hash that paid this intent; one tx can credit only once.
    chain_tx_hash            TEXT,
    ledger_tx_id             UUID REFERENCES ledger_transactions(id),
    expires_at               TIMESTAMPTZ NOT NULL,
    confirmed_at             TIMESTAMPTZ,
    created_at               TIMESTAMPTZ NOT NULL DEFAULT now(),

    CONSTRAINT topup_intents_method CHECK (method IN ('upi', 'evm', 'solana')),
    CONSTRAINT topup_intents_status CHECK (status IN ('pending', 'confirmed', 'expired', 'failed')),
    CONSTRAINT topup_intents_amount CHECK (amount_minor BETWEEN 100 AND 1000000),
    CONSTRAINT topup_intents_confirmed CHECK ((status = 'confirmed') = (ledger_tx_id IS NOT NULL))
);

CREATE UNIQUE INDEX topup_intents_tx_hash ON topup_intents (method, chain_tx_hash)
    WHERE chain_tx_hash IS NOT NULL;
CREATE INDEX topup_intents_user ON topup_intents (user_id, created_at DESC, id DESC);
