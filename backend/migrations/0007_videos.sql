-- 0007_videos: reels and long videos, their transcode queue, and raw views.
--
-- Enums are TEXT + CHECK (easy to extend, no ALTER TYPE dance). Bytes live in
-- object storage; every *_key column is an object key, never a URL.

CREATE TABLE videos (
    id               UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    author_id        UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    kind             TEXT NOT NULL,
    title            TEXT NOT NULL DEFAULT '',
    description      TEXT NOT NULL DEFAULT '',
    status           TEXT NOT NULL DEFAULT 'uploaded',
    -- Original upload; cleared/deleted once transcoding succeeds.
    source_key       TEXT,
    hls_manifest_key TEXT,
    thumbnail_key    TEXT,
    duration_ms      INTEGER,
    width            INTEGER,
    height           INTEGER,
    visibility       TEXT NOT NULL DEFAULT 'public',
    created_at       TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at       TIMESTAMPTZ NOT NULL DEFAULT now(),
    -- Set when the video first becomes ready; feeds order by it.
    published_at     TIMESTAMPTZ,

    CONSTRAINT videos_kind CHECK (kind IN ('reel', 'video')),
    CONSTRAINT videos_status CHECK (status IN ('uploaded', 'processing', 'ready', 'failed')),
    CONSTRAINT videos_visibility CHECK (visibility IN ('public', 'unlisted', 'private')),
    CONSTRAINT videos_dimensions_positive CHECK (
        (duration_ms IS NULL OR duration_ms >= 0)
        AND (width IS NULL OR width > 0)
        AND (height IS NULL OR height > 0)
    )
);

-- Studio content list / channel page: a creator's videos, newest first.
CREATE INDEX videos_author_created_at ON videos (author_id, created_at DESC, id DESC);
-- Reels pager and videos grid: published public videos of one kind, keyset-paginated.
CREATE INDEX videos_feed ON videos (kind, published_at DESC, id DESC)
    WHERE status = 'ready' AND visibility = 'public';

CREATE TRIGGER videos_set_updated_at
    BEFORE UPDATE ON videos
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();

-- Postgres-backed job queue. Workers claim with FOR UPDATE SKIP LOCKED; a stale
-- `locked_at` lets another worker reclaim a job whose worker died.
CREATE TABLE video_jobs (
    id         UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    -- One job per video: finalizing twice cannot enqueue a second transcode.
    video_id   UUID NOT NULL UNIQUE REFERENCES videos(id) ON DELETE CASCADE,
    state      TEXT NOT NULL DEFAULT 'queued',
    attempts   INTEGER NOT NULL DEFAULT 0,
    last_error TEXT,
    locked_at  TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),

    CONSTRAINT video_jobs_state CHECK (state IN ('queued', 'running', 'done', 'failed')),
    CONSTRAINT video_jobs_attempts CHECK (attempts >= 0)
);

-- Claim query: oldest claimable jobs first.
CREATE INDEX video_jobs_claimable ON video_jobs (created_at)
    WHERE state IN ('queued', 'running');

CREATE TRIGGER video_jobs_set_updated_at
    BEFORE UPDATE ON video_jobs
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();

-- Raw view events; Studio analytics aggregates over these.
CREATE TABLE video_views (
    id         UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    video_id   UUID NOT NULL REFERENCES videos(id) ON DELETE CASCADE,
    -- NULL for signed-out viewers, and kept (as anonymous) if the viewer deletes
    -- their account so the creator's history does not change.
    viewer_id  UUID REFERENCES users(id) ON DELETE SET NULL,
    watched_ms INTEGER NOT NULL DEFAULT 0,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),

    CONSTRAINT video_views_watched_ms CHECK (watched_ms >= 0)
);

-- Per-video views/watch time over time.
CREATE INDEX video_views_video_created_at ON video_views (video_id, created_at);
