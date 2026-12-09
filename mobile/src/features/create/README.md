# create

Create tab: record in-app (expo-camera) or pick from the library (expo-image-picker), add details, upload with progress.

- `screens/CreateScreen` — choice (record/upload video, record/upload reel, image post); library picks are length-checked here.
- `screens/RecordScreen` — camera + mic; reels stop at 90 s (`maxDuration`), videos at 15 min.
- `screens/DetailsScreen` — title/description/visibility, progress, processing status, retry.
- `api/uploadApi` — `POST /videos/uploads` → PUT bytes to `upload_url` (progress) → `POST /videos/{id}/finalize`.
- `hooks/useUpload` — idle/uploading/done/error state machine with `retry`.
- `lib/rules` — duration limits (mirror backend `REEL_MAX_SECS`=90, `VIDEO_MAX_SECS`=900).

Wire contract: `backend/src/features/videos/dto.rs`; types in `src/api/types.ts`.
