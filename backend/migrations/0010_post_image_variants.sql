-- 0010_post_image_variants: downscaled JPEG variants of a post's image.
--
-- Object keys (not URLs), next to the original, e.g.
-- "posts/<author>/<id>_thumb.jpg" (320 px wide) and "..._medium.jpg" (1080 px).
-- NULL for posts created before this migration or whose variants could not be
-- generated: clients then fall back to image_key's URL. Both or neither.

ALTER TABLE posts ADD COLUMN image_thumb_key TEXT;
ALTER TABLE posts ADD COLUMN image_medium_key TEXT;
ALTER TABLE posts ADD CONSTRAINT posts_image_variants_together
    CHECK ((image_thumb_key IS NULL) = (image_medium_key IS NULL));
