-- 0041_product_tags: products tagged on a video/reel or a post.
-- At most 10 per content item (enforced by the API inside one transaction);
-- a timecode only makes sense on a video.

CREATE TABLE product_tags (
    id          UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    product_id  UUID NOT NULL REFERENCES products(id) ON DELETE CASCADE,
    video_id    UUID REFERENCES videos(id) ON DELETE CASCADE,
    post_id     UUID REFERENCES posts(id) ON DELETE CASCADE,
    timecode_ms INTEGER,
    position    SMALLINT NOT NULL DEFAULT 0,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now(),

    CONSTRAINT product_tags_one_target CHECK (num_nonnulls(video_id, post_id) = 1),
    CONSTRAINT product_tags_timecode CHECK (
        timecode_ms IS NULL OR (timecode_ms >= 0 AND video_id IS NOT NULL)
    ),
    CONSTRAINT product_tags_position CHECK (position BETWEEN 0 AND 9)
);

CREATE UNIQUE INDEX product_tags_video_product ON product_tags (video_id, product_id);
CREATE UNIQUE INDEX product_tags_post_product ON product_tags (post_id, product_id);
CREATE INDEX product_tags_product ON product_tags (product_id);
