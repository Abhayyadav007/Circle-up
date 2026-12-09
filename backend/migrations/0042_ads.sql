-- 0042_ads: test-credit accounts, campaigns, creatives, serves, events and
-- per-day stats. Credits are integer TEST credits, never real money.

CREATE TABLE ad_credit_accounts (
    user_id       UUID PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
    balance       BIGINT NOT NULL DEFAULT 0,
    granted_total BIGINT NOT NULL DEFAULT 0,
    updated_at    TIMESTAMPTZ NOT NULL DEFAULT now(),

    CONSTRAINT ad_credit_accounts_balance CHECK (balance >= 0),
    CONSTRAINT ad_credit_accounts_granted CHECK (granted_total >= 0)
);

CREATE TABLE campaigns (
    id           UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    store_id     UUID NOT NULL REFERENCES stores(id) ON DELETE CASCADE,
    owner_id     UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    name         TEXT NOT NULL,
    objective    TEXT NOT NULL,
    daily_budget BIGINT NOT NULL,
    total_budget BIGINT NOT NULL,
    spent_total  BIGINT NOT NULL DEFAULT 0,
    starts_at    TIMESTAMPTZ NOT NULL,
    ends_at      TIMESTAMPTZ,
    status       TEXT NOT NULL DEFAULT 'active',
    placements   TEXT[] NOT NULL DEFAULT '{feed,reels,videos}',
    keywords     TEXT[] NOT NULL DEFAULT '{}',
    -- Unspent escrow returned to the owner (once) when archived.
    refunded     BOOLEAN NOT NULL DEFAULT false,
    created_at   TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at   TIMESTAMPTZ NOT NULL DEFAULT now(),

    CONSTRAINT campaigns_name_len CHECK (char_length(name) BETWEEN 1 AND 80),
    CONSTRAINT campaigns_objective CHECK (objective IN ('views', 'clicks')),
    CONSTRAINT campaigns_budgets CHECK (
        daily_budget > 0 AND total_budget > 0 AND daily_budget <= total_budget
    ),
    CONSTRAINT campaigns_spend CHECK (spent_total >= 0 AND spent_total <= total_budget),
    CONSTRAINT campaigns_dates CHECK (ends_at IS NULL OR ends_at > starts_at),
    CONSTRAINT campaigns_status CHECK (status IN ('active', 'paused', 'archived')),
    CONSTRAINT campaigns_placements CHECK (
        cardinality(placements) BETWEEN 1 AND 3
        AND placements <@ ARRAY['feed', 'reels', 'videos']
    ),
    CONSTRAINT campaigns_keywords CHECK (cardinality(keywords) <= 20)
);

CREATE INDEX campaigns_owner_created ON campaigns (owner_id, created_at DESC, id DESC);
CREATE INDEX campaigns_store ON campaigns (store_id);
-- Serving scans only running campaigns.
CREATE INDEX campaigns_serving ON campaigns (starts_at) WHERE status = 'active';

CREATE TRIGGER campaigns_set_updated_at
    BEFORE UPDATE ON campaigns
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();

-- Audit trail of every credit movement (grants, escrow, refunds).
CREATE TABLE ad_credit_entries (
    id          UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id     UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    amount      BIGINT NOT NULL,
    reason      TEXT NOT NULL,
    campaign_id UUID REFERENCES campaigns(id) ON DELETE SET NULL,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now(),

    CONSTRAINT ad_credit_entries_reason CHECK (reason IN ('grant', 'escrow', 'refund')),
    CONSTRAINT ad_credit_entries_amount CHECK (amount <> 0)
);

CREATE INDEX ad_credit_entries_user ON ad_credit_entries (user_id, created_at DESC);
CREATE INDEX ad_credit_entries_campaign ON ad_credit_entries (campaign_id);

CREATE TABLE creatives (
    id          UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    campaign_id UUID NOT NULL REFERENCES campaigns(id) ON DELETE CASCADE,
    video_id    UUID REFERENCES videos(id) ON DELETE CASCADE,
    post_id     UUID REFERENCES posts(id) ON DELETE CASCADE,
    headline    TEXT NOT NULL,
    cta         TEXT NOT NULL,
    product_id  UUID REFERENCES products(id) ON DELETE SET NULL,
    active      BOOLEAN NOT NULL DEFAULT true,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now(),

    CONSTRAINT creatives_one_target CHECK (num_nonnulls(video_id, post_id) = 1),
    CONSTRAINT creatives_headline_len CHECK (char_length(headline) BETWEEN 1 AND 90),
    CONSTRAINT creatives_cta CHECK (cta IN ('shop_now', 'learn_more', 'watch_more', 'visit_store'))
);

CREATE INDEX creatives_campaign ON creatives (campaign_id);
CREATE INDEX creatives_video ON creatives (video_id) WHERE video_id IS NOT NULL;
CREATE INDEX creatives_post ON creatives (post_id) WHERE post_id IS NOT NULL;
CREATE INDEX creatives_product ON creatives (product_id) WHERE product_id IS NOT NULL;

-- One row per sponsored item handed to a viewer. Gates events and drives the
-- frequency cap.
CREATE TABLE ad_serves (
    id          UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    creative_id UUID NOT NULL REFERENCES creatives(id) ON DELETE CASCADE,
    campaign_id UUID NOT NULL REFERENCES campaigns(id) ON DELETE CASCADE,
    viewer_id   UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    placement   TEXT NOT NULL,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now(),

    CONSTRAINT ad_serves_placement CHECK (placement IN ('feed', 'reels', 'videos'))
);

CREATE INDEX ad_serves_viewer_campaign ON ad_serves (viewer_id, campaign_id, created_at DESC);
CREATE INDEX ad_serves_creative ON ad_serves (creative_id);
CREATE INDEX ad_serves_campaign ON ad_serves (campaign_id);

CREATE TABLE ad_events (
    id          UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    serve_id    UUID NOT NULL REFERENCES ad_serves(id) ON DELETE CASCADE,
    campaign_id UUID NOT NULL REFERENCES campaigns(id) ON DELETE CASCADE,
    kind        TEXT NOT NULL,
    cost        BIGINT NOT NULL DEFAULT 0,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now(),

    CONSTRAINT ad_events_kind CHECK (kind IN ('impression', 'click')),
    CONSTRAINT ad_events_cost CHECK (cost >= 0)
);

-- Dedupe: one impression and one click per serve.
CREATE UNIQUE INDEX ad_events_serve_kind ON ad_events (serve_id, kind);
CREATE INDEX ad_events_campaign_created ON ad_events (campaign_id, created_at);

CREATE TABLE campaign_daily_stats (
    campaign_id UUID NOT NULL REFERENCES campaigns(id) ON DELETE CASCADE,
    day         DATE NOT NULL,
    impressions BIGINT NOT NULL DEFAULT 0,
    clicks      BIGINT NOT NULL DEFAULT 0,
    spend       BIGINT NOT NULL DEFAULT 0,

    PRIMARY KEY (campaign_id, day),
    CONSTRAINT campaign_daily_stats_nonneg CHECK (impressions >= 0 AND clicks >= 0 AND spend >= 0)
);
