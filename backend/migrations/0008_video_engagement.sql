-- 0008_video_engagement: likes and comments can target a post OR a video, and
-- comments get one level of replies.

-- Likes: (user_id, post_id) was the primary key, which cannot hold a nullable
-- post_id. Swap it for a surrogate key, keep uniqueness per target in indexes.
-- Done in place, so existing rows, their created_at and FKs are untouched.
ALTER TABLE likes DROP CONSTRAINT likes_pkey;
ALTER TABLE likes ADD COLUMN id UUID NOT NULL DEFAULT gen_random_uuid();
ALTER TABLE likes ADD PRIMARY KEY (id);
ALTER TABLE likes ALTER COLUMN post_id DROP NOT NULL;
ALTER TABLE likes ADD COLUMN video_id UUID REFERENCES videos(id) ON DELETE CASCADE;
ALTER TABLE likes ADD CONSTRAINT likes_one_target CHECK (num_nonnulls(post_id, video_id) = 1);

-- One like per user per target. NULLs are distinct, so each index only bites
-- for its own target; `INSERT … ON CONFLICT DO NOTHING` stays idempotent.
CREATE UNIQUE INDEX likes_user_post ON likes (user_id, post_id);
CREATE UNIQUE INDEX likes_user_video ON likes (user_id, video_id);
CREATE INDEX likes_video_id ON likes (video_id) WHERE video_id IS NOT NULL;

-- Comments: a target of either kind, plus an optional parent.
ALTER TABLE comments ALTER COLUMN post_id DROP NOT NULL;
ALTER TABLE comments ADD COLUMN video_id UUID REFERENCES videos(id) ON DELETE CASCADE;
-- Replies are one level deep; the handler points replies-of-replies at the
-- top-level comment. The DB only guarantees deleting a parent removes replies.
ALTER TABLE comments ADD COLUMN parent_id UUID REFERENCES comments(id) ON DELETE CASCADE;
ALTER TABLE comments ADD CONSTRAINT comments_one_target CHECK (num_nonnulls(post_id, video_id) = 1);

-- A video's comments oldest-first, keyset-paginated (mirrors the post index).
CREATE INDEX comments_video_created_at ON comments (video_id, created_at ASC, id ASC)
    WHERE video_id IS NOT NULL;
-- Replies under a comment.
CREATE INDEX comments_parent_created_at ON comments (parent_id, created_at ASC, id ASC)
    WHERE parent_id IS NOT NULL;
