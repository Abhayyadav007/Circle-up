-- 0009_avatar_key: store avatar/banner object keys (not URLs) and channel defaults.
--
-- `avatar_url` is kept for now: the auth/profiles/posts/comments/search slices
-- still read it, and Google sign-in stores external picture URLs there that
-- are not our objects. It is dropped once the code reads `avatar_key`.

ALTER TABLE users ADD COLUMN avatar_key TEXT;
ALTER TABLE users ADD COLUMN banner_key TEXT;
ALTER TABLE users ADD COLUMN default_visibility TEXT NOT NULL DEFAULT 'public';
ALTER TABLE users ADD CONSTRAINT users_default_visibility
    CHECK (default_visibility IN ('public', 'unlisted', 'private'));

-- Backfill keys for avatars that live in our storage. The storage public base
-- (R2_PUBLIC_BASE_URL, or PUBLIC_URL || '/media' for local storage) is runtime
-- config, so the migration reads it from the `circleup.storage_public_base`
-- setting, e.g. `ALTER DATABASE circleup SET circleup.storage_public_base = '…'`.
-- Unset → nothing is backfilled and avatar_key stays NULL (avatar_url is kept).
UPDATE users
   SET avatar_key = substr(avatar_url, char_length(base) + 2)
  FROM (SELECT rtrim(NULLIF(current_setting('circleup.storage_public_base', true), ''), '/') AS base) cfg
 WHERE cfg.base IS NOT NULL
   AND avatar_url LIKE replace(replace(cfg.base, '%', '\%'), '_', '\_') || '/_%';
