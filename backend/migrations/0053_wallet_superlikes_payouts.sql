-- 0053_wallet_superlikes_payouts: superlikes (paid likes with a platform fee)
-- and creator payout requests (recorded as pending only).

CREATE TABLE superlikes (
    id           UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    sender_id    UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    creator_id   UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    -- Polymorphic target, no FK: earnings history must survive content deletion.
    content_type TEXT NOT NULL,
    content_id   UUID NOT NULL,
    tier         SMALLINT NOT NULL,
    amount_minor BIGINT NOT NULL,
    fee_minor    BIGINT NOT NULL,
    ledger_tx_id UUID REFERENCES ledger_transactions(id),
    created_at   TIMESTAMPTZ NOT NULL DEFAULT now(),

    CONSTRAINT superlikes_content_type CHECK (content_type IN ('post', 'video')),
    CONSTRAINT superlikes_tier CHECK (tier IN (1, 5, 10)),
    CONSTRAINT superlikes_amount CHECK (amount_minor = tier * 1000),
    CONSTRAINT superlikes_fee CHECK (fee_minor >= 0 AND fee_minor < amount_minor),
    CONSTRAINT superlikes_not_self CHECK (sender_id <> creator_id)
);

CREATE INDEX superlikes_content ON superlikes (content_type, content_id);
CREATE INDEX superlikes_creator ON superlikes (creator_id, created_at DESC);
CREATE INDEX superlikes_sender ON superlikes (sender_id, created_at DESC);

CREATE TABLE payout_requests (
    id           UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id      UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    amount_minor BIGINT NOT NULL,
    currency     CHAR(3) NOT NULL DEFAULT 'INR',
    method       TEXT NOT NULL,
    destination  TEXT NOT NULL,
    status       TEXT NOT NULL DEFAULT 'pending',
    ledger_tx_id UUID REFERENCES ledger_transactions(id),
    created_at   TIMESTAMPTZ NOT NULL DEFAULT now(),

    CONSTRAINT payout_requests_method CHECK (method IN ('upi', 'evm', 'solana')),
    -- Payouts are recorded only; nothing executes them (test mode).
    CONSTRAINT payout_requests_status CHECK (status IN ('pending')),
    CONSTRAINT payout_requests_amount CHECK (amount_minor > 0),
    CONSTRAINT payout_requests_destination_len CHECK (char_length(destination) BETWEEN 1 AND 100)
);

CREATE INDEX payout_requests_user ON payout_requests (user_id, created_at DESC, id DESC);
