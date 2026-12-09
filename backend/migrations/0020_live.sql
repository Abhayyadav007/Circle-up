-- Live streaming (features::live). See docs/superpowers/specs/2026-12-10-live-design.md.

CREATE TABLE live_streams (
    id              UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    owner_id        UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    title           TEXT NOT NULL,
    status          TEXT NOT NULL DEFAULT 'live',
    -- Highest accepted chunk; NULL until the first one arrives.
    last_seq        INTEGER,
    last_segment_at TIMESTAMPTZ,
    started_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    ended_at        TIMESTAMPTZ,
    -- The recording, once the stream ended with at least one segment.
    vod_video_id    UUID REFERENCES videos(id) ON DELETE SET NULL,

    CONSTRAINT live_streams_status CHECK (status IN ('live', 'ended')),
    CONSTRAINT live_streams_title_len CHECK (char_length(title) BETWEEN 1 AND 100),
    CONSTRAINT live_streams_last_seq CHECK (last_seq IS NULL OR last_seq >= 0),
    CONSTRAINT live_streams_ended CHECK ((status = 'ended') = (ended_at IS NOT NULL))
);

-- One live stream per person at a time.
CREATE UNIQUE INDEX live_streams_one_live_per_owner
    ON live_streams (owner_id) WHERE status = 'live';
-- "Live now" listing (keyset on started_at, id).
CREATE INDEX live_streams_live_started
    ON live_streams (started_at DESC, id DESC) WHERE status = 'live';

CREATE TABLE live_segments (
    stream_id   UUID NOT NULL REFERENCES live_streams(id) ON DELETE CASCADE,
    seq         INTEGER NOT NULL,
    key         TEXT NOT NULL,
    duration_ms INTEGER NOT NULL,
    -- sha256 (hex) of the uploaded chunk, for idempotent replays.
    sha256      TEXT NOT NULL,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (stream_id, seq),
    CONSTRAINT live_segments_seq CHECK (seq >= 0),
    CONSTRAINT live_segments_duration CHECK (duration_ms > 0)
);

CREATE TABLE live_chat_messages (
    -- Monotonic id doubles as the polling cursor.
    id         BIGSERIAL PRIMARY KEY,
    stream_id  UUID NOT NULL REFERENCES live_streams(id) ON DELETE CASCADE,
    author_id  UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    body       TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    deleted_at TIMESTAMPTZ,
    CONSTRAINT live_chat_body_len CHECK (char_length(body) BETWEEN 1 AND 500)
);

CREATE INDEX live_chat_by_stream ON live_chat_messages (stream_id, id);
-- Per-author rate limit lookups.
CREATE INDEX live_chat_by_author ON live_chat_messages (stream_id, author_id, created_at DESC);

CREATE TABLE live_viewers (
    stream_id UUID NOT NULL REFERENCES live_streams(id) ON DELETE CASCADE,
    viewer_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    last_seen TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (stream_id, viewer_id)
);

CREATE INDEX live_viewers_recent ON live_viewers (stream_id, last_seen);

CREATE TABLE live_chat_mutes (
    stream_id  UUID NOT NULL REFERENCES live_streams(id) ON DELETE CASCADE,
    user_id    UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    muted_by   UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (stream_id, user_id)
);

CREATE TABLE live_chat_reports (
    message_id  BIGINT NOT NULL REFERENCES live_chat_messages(id) ON DELETE CASCADE,
    reporter_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    reason      TEXT NOT NULL DEFAULT '',
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (message_id, reporter_id),
    CONSTRAINT live_chat_reports_reason_len CHECK (char_length(reason) <= 500)
);
