-- 0031_pod_messages: chat messages, mentions, reactions and per-member read cursors.

CREATE TABLE pod_messages (
    id           UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    channel_id   UUID NOT NULL REFERENCES pod_channels(id) ON DELETE CASCADE,
    author_id    UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    body         TEXT NOT NULL,
    -- A deleted parent keeps its tombstone row, so this rarely nulls out.
    reply_to_id  UUID REFERENCES pod_messages(id) ON DELETE SET NULL,
    -- Optional client id for idempotent (optimistic) sends.
    client_nonce TEXT,
    created_at   TIMESTAMPTZ NOT NULL DEFAULT now(),
    -- Bumped by edits, deletes and reaction changes: drives `changes?since=`.
    updated_at   TIMESTAMPTZ NOT NULL DEFAULT now(),
    edited_at    TIMESTAMPTZ,
    -- Soft delete: body cleared, tombstone kept for replies and catch-up.
    deleted_at   TIMESTAMPTZ,

    CONSTRAINT pod_messages_body_len CHECK (char_length(body) <= 4000),
    CONSTRAINT pod_messages_body_present CHECK (deleted_at IS NOT NULL OR char_length(body) >= 1),
    CONSTRAINT pod_messages_nonce_len CHECK (client_nonce IS NULL OR char_length(client_nonce) BETWEEN 1 AND 64)
);

-- History (newest first) and unread counting.
CREATE INDEX pod_messages_channel_created ON pod_messages (channel_id, created_at DESC, id DESC);
-- Reconnect catch-up.
CREATE INDEX pod_messages_channel_updated ON pod_messages (channel_id, updated_at, id);
CREATE INDEX pod_messages_author_id ON pod_messages (author_id);
CREATE INDEX pod_messages_reply_to_id ON pod_messages (reply_to_id) WHERE reply_to_id IS NOT NULL;
CREATE UNIQUE INDEX pod_messages_nonce ON pod_messages (channel_id, author_id, client_nonce)
    WHERE client_nonce IS NOT NULL;

CREATE TRIGGER pod_messages_set_updated_at
    BEFORE UPDATE ON pod_messages
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();

CREATE TABLE pod_message_mentions (
    message_id UUID NOT NULL REFERENCES pod_messages(id) ON DELETE CASCADE,
    user_id    UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    PRIMARY KEY (message_id, user_id)
);

CREATE INDEX pod_message_mentions_user_id ON pod_message_mentions (user_id);

CREATE TABLE pod_reactions (
    message_id UUID NOT NULL REFERENCES pod_messages(id) ON DELETE CASCADE,
    user_id    UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    emoji      TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),

    PRIMARY KEY (message_id, user_id, emoji),
    CONSTRAINT pod_reactions_emoji CHECK (emoji IN ('👍', '❤️', '😂', '😮', '😢', '🎉', '🔥', '👀'))
);

CREATE INDEX pod_reactions_user_id ON pod_reactions (user_id);

CREATE TABLE pod_read_states (
    channel_id           UUID NOT NULL REFERENCES pod_channels(id) ON DELETE CASCADE,
    user_id              UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    last_read_at         TIMESTAMPTZ NOT NULL,
    last_read_message_id UUID REFERENCES pod_messages(id) ON DELETE SET NULL,

    PRIMARY KEY (channel_id, user_id)
);

CREATE INDEX pod_read_states_user_id ON pod_read_states (user_id);
CREATE INDEX pod_read_states_last_read_message_id ON pod_read_states (last_read_message_id);
