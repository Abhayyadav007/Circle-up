-- 0030_pods: Discord-like communities ("pods"), their members, bans and channels.
-- Enums are TEXT + CHECK. icon_key is a storage key, never a URL.

CREATE TABLE pods (
    id          UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    owner_id    UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    name        TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    icon_key    TEXT,
    visibility  TEXT NOT NULL DEFAULT 'public',
    -- Rotatable; rotating invalidates the old code immediately.
    invite_code TEXT NOT NULL UNIQUE,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at  TIMESTAMPTZ NOT NULL DEFAULT now(),

    CONSTRAINT pods_name_len CHECK (char_length(name) BETWEEN 1 AND 50),
    CONSTRAINT pods_description_len CHECK (char_length(description) <= 500),
    CONSTRAINT pods_visibility CHECK (visibility IN ('public', 'private'))
);

CREATE INDEX pods_owner_id ON pods (owner_id);
-- Discover: newest public pods, keyset-paginated.
CREATE INDEX pods_discover ON pods (created_at DESC, id DESC) WHERE visibility = 'public';

CREATE TRIGGER pods_set_updated_at
    BEFORE UPDATE ON pods
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();

CREATE TABLE pod_members (
    pod_id      UUID NOT NULL REFERENCES pods(id) ON DELETE CASCADE,
    user_id     UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    role        TEXT NOT NULL DEFAULT 'member',
    joined_at   TIMESTAMPTZ NOT NULL DEFAULT now(),
    -- Timed mute: no posting or reacting while in the future.
    muted_until TIMESTAMPTZ,

    PRIMARY KEY (pod_id, user_id),
    CONSTRAINT pod_members_role CHECK (role IN ('owner', 'admin', 'member'))
);

-- "My pods", newest join first.
CREATE INDEX pod_members_user_joined ON pod_members (user_id, joined_at DESC, pod_id DESC);
-- Members list keyset.
CREATE INDEX pod_members_pod_joined ON pod_members (pod_id, joined_at, user_id);
-- Exactly one owner per pod.
CREATE UNIQUE INDEX pod_members_one_owner ON pod_members (pod_id) WHERE role = 'owner';

CREATE TABLE pod_bans (
    pod_id     UUID NOT NULL REFERENCES pods(id) ON DELETE CASCADE,
    user_id    UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    banned_by  UUID REFERENCES users(id) ON DELETE SET NULL,
    reason     TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),

    PRIMARY KEY (pod_id, user_id),
    CONSTRAINT pod_bans_reason_len CHECK (reason IS NULL OR char_length(reason) <= 500)
);

CREATE INDEX pod_bans_user_id ON pod_bans (user_id);
CREATE INDEX pod_bans_banned_by ON pod_bans (banned_by);
CREATE INDEX pod_bans_pod_created ON pod_bans (pod_id, created_at DESC, user_id DESC);

CREATE TABLE pod_channels (
    id         UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    pod_id     UUID NOT NULL REFERENCES pods(id) ON DELETE CASCADE,
    name       TEXT NOT NULL,
    kind       TEXT NOT NULL DEFAULT 'text',
    position   INTEGER NOT NULL DEFAULT 0,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),

    CONSTRAINT pod_channels_kind CHECK (kind IN ('text', 'announcement')),
    CONSTRAINT pod_channels_name CHECK (name ~ '^[a-z0-9-]{1,32}$'),
    CONSTRAINT pod_channels_unique_name UNIQUE (pod_id, name)
);

CREATE INDEX pod_channels_pod_position ON pod_channels (pod_id, position, created_at);
