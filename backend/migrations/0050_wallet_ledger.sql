-- 0050_wallet_ledger: internal double-entry ledger (TEST MODE ONLY, test credits).
--
-- Money is BIGINT minor units (paise) + currency. A movement is one
-- `ledger_transactions` row plus >= 2 `ledger_entries` that sum to zero
-- (checked at COMMIT by a deferred constraint trigger). `balance_minor` is a
-- cache of the entries, updated in the same DB transaction under row locks;
-- the CHECK below is the hard no-negative-balance guarantee.

CREATE TABLE ledger_accounts (
    id            UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    -- NULL for the platform's system accounts.
    owner_id      UUID REFERENCES users(id) ON DELETE RESTRICT,
    kind          TEXT NOT NULL,
    currency      CHAR(3) NOT NULL DEFAULT 'INR',
    balance_minor BIGINT NOT NULL DEFAULT 0,
    created_at    TIMESTAMPTZ NOT NULL DEFAULT now(),

    CONSTRAINT ledger_accounts_kind CHECK (kind IN
        ('user_wallet', 'creator_earnings', 'platform_fee', 'external_clearing', 'payout_clearing')),
    -- System accounts have no owner; user accounts always do.
    CONSTRAINT ledger_accounts_owner CHECK (
        (owner_id IS NULL) = (kind IN ('platform_fee', 'external_clearing', 'payout_clearing'))),
    -- Only the external clearing account (money "outside" the platform) may go negative.
    CONSTRAINT ledger_accounts_non_negative CHECK (balance_minor >= 0 OR kind = 'external_clearing')
);

CREATE UNIQUE INDEX ledger_accounts_owner_kind ON ledger_accounts (owner_id, kind, currency)
    WHERE owner_id IS NOT NULL;
CREATE UNIQUE INDEX ledger_accounts_system_kind ON ledger_accounts (kind, currency)
    WHERE owner_id IS NULL;

INSERT INTO ledger_accounts (owner_id, kind, currency) VALUES
    (NULL, 'platform_fee', 'INR'),
    (NULL, 'external_clearing', 'INR'),
    (NULL, 'payout_clearing', 'INR');

CREATE TABLE ledger_transactions (
    id           UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    kind         TEXT NOT NULL,
    initiator_id UUID REFERENCES users(id) ON DELETE SET NULL,
    -- The business row this movement belongs to (intent, superlike, payout).
    reference_id UUID,
    memo         TEXT NOT NULL DEFAULT '',
    created_at   TIMESTAMPTZ NOT NULL DEFAULT now(),

    CONSTRAINT ledger_transactions_kind CHECK (kind IN ('topup', 'superlike', 'payout_request')),
    CONSTRAINT ledger_transactions_memo_len CHECK (char_length(memo) <= 200)
);

CREATE INDEX ledger_transactions_initiator ON ledger_transactions (initiator_id);
CREATE INDEX ledger_transactions_reference ON ledger_transactions (reference_id);

CREATE TABLE ledger_entries (
    id             UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    transaction_id UUID NOT NULL REFERENCES ledger_transactions(id) ON DELETE RESTRICT,
    account_id     UUID NOT NULL REFERENCES ledger_accounts(id) ON DELETE RESTRICT,
    amount_minor   BIGINT NOT NULL,
    balance_after  BIGINT NOT NULL,
    created_at     TIMESTAMPTZ NOT NULL DEFAULT now(),

    CONSTRAINT ledger_entries_nonzero CHECK (amount_minor <> 0)
);

-- Statement / history pages: one account, newest first.
CREATE INDEX ledger_entries_account_created ON ledger_entries (account_id, created_at DESC, id DESC);
CREATE INDEX ledger_entries_transaction ON ledger_entries (transaction_id);

CREATE FUNCTION ledger_check_balanced() RETURNS TRIGGER AS $$
DECLARE
    total BIGINT;
BEGIN
    SELECT COALESCE(SUM(amount_minor), 0) INTO total
      FROM ledger_entries WHERE transaction_id = NEW.transaction_id;
    IF total <> 0 THEN
        RAISE EXCEPTION 'unbalanced ledger transaction % (sum %)', NEW.transaction_id, total
            USING ERRCODE = '23514';
    END IF;
    RETURN NULL;
END;
$$ LANGUAGE plpgsql;

CREATE CONSTRAINT TRIGGER ledger_entries_balanced
    AFTER INSERT ON ledger_entries
    DEFERRABLE INITIALLY DEFERRED
    FOR EACH ROW EXECUTE FUNCTION ledger_check_balanced();

-- The audit trail is append-only.
CREATE FUNCTION ledger_entries_immutable() RETURNS TRIGGER AS $$
BEGIN
    RAISE EXCEPTION 'ledger entries are append-only' USING ERRCODE = '42501';
END;
$$ LANGUAGE plpgsql;

CREATE TRIGGER ledger_entries_no_update_delete
    BEFORE UPDATE OR DELETE ON ledger_entries
    FOR EACH ROW EXECUTE FUNCTION ledger_entries_immutable();

-- Idempotency-Key records, written in the same DB transaction as the
-- movement they guard. Scope = the operation (e.g. 'superlike').
CREATE TABLE idempotency_keys (
    user_id      UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    scope        TEXT NOT NULL,
    key          TEXT NOT NULL,
    request_hash TEXT NOT NULL,
    status_code  INT,
    response     JSONB,
    created_at   TIMESTAMPTZ NOT NULL DEFAULT now(),

    PRIMARY KEY (user_id, scope, key),
    CONSTRAINT idempotency_keys_key_len CHECK (char_length(key) BETWEEN 1 AND 128)
);

CREATE INDEX idempotency_keys_created ON idempotency_keys (created_at);
