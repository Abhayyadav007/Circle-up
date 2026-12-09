-- 0044: ad keyword targeting reads a viewer's recent views.
CREATE INDEX video_views_viewer_created_at ON video_views (viewer_id, created_at DESC)
    WHERE viewer_id IS NOT NULL;
