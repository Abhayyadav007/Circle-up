//! Handlers for `comments`: on posts, on videos, and one level of replies.

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Json,
};
use uuid::Uuid;

use crate::core::auth::current_user::{CurrentUser, MaybeUser};
use crate::core::error::AppError;
use crate::core::pagination::{Page, PageParams};
use crate::core::state::AppState;
use crate::core::storage::avatar_url;
use crate::features::videos::repository as videos;

use super::dto::{validate_body, CommentAuthor, CommentView, CreateCommentRequest};
use super::repository::{self, CommentRow, Target};

/// Replies are one level deep: a reply to a reply attaches to that reply's
/// own (top-level) parent.
pub fn top_level_parent(comment_id: Uuid, comment_parent: Option<Uuid>) -> Uuid {
    comment_parent.unwrap_or(comment_id)
}

/// A comment may be deleted by its author or by the owner of the post/video.
pub fn may_delete(viewer: Option<Uuid>, author: Uuid, content_owner: Uuid) -> bool {
    viewer.is_some_and(|v| v == author || v == content_owner)
}

// ------------------------------------------------------------------ posts --

pub async fn create(
    user: CurrentUser,
    Path(post_id): Path<Uuid>,
    State(state): State<AppState>,
    Json(body): Json<CreateCommentRequest>,
) -> Result<(StatusCode, Json<CommentView>), AppError> {
    add(&state, &user, Target::Post(post_id), &body.body, None).await
}

pub async fn list(
    MaybeUser(viewer): MaybeUser,
    Path(post_id): Path<Uuid>,
    Query(params): Query<PageParams>,
    State(state): State<AppState>,
) -> Result<Json<Page<CommentView>>, AppError> {
    let viewer = viewer.map(|v| v.id);
    let limit = params.limit();
    let rows = repository::list(
        state.db(),
        Target::Post(post_id),
        params.decode_cursor()?,
        limit,
    )
    .await?;
    Ok(Json(page(&state, rows, viewer, limit)))
}

// ----------------------------------------------------------------- videos --

pub async fn create_on_video(
    user: CurrentUser,
    Path(video_id): Path<Uuid>,
    State(state): State<AppState>,
    Json(body): Json<CreateCommentRequest>,
) -> Result<(StatusCode, Json<CommentView>), AppError> {
    ensure_target_visible(&state, Some(user.id), Target::Video(video_id)).await?;
    add(&state, &user, Target::Video(video_id), &body.body, None).await
}

pub async fn list_on_video(
    MaybeUser(viewer): MaybeUser,
    Path(video_id): Path<Uuid>,
    Query(params): Query<PageParams>,
    State(state): State<AppState>,
) -> Result<Json<Page<CommentView>>, AppError> {
    let viewer = viewer.map(|v| v.id);
    ensure_target_visible(&state, viewer, Target::Video(video_id)).await?;
    let limit = params.limit();
    let rows = repository::list(
        state.db(),
        Target::Video(video_id),
        params.decode_cursor()?,
        limit,
    )
    .await?;
    Ok(Json(page(&state, rows, viewer, limit)))
}

// ---------------------------------------------------------------- replies --

pub async fn reply(
    user: CurrentUser,
    Path(id): Path<Uuid>,
    State(state): State<AppState>,
    Json(body): Json<CreateCommentRequest>,
) -> Result<(StatusCode, Json<CommentView>), AppError> {
    let parent = visible_comment(&state, Some(user.id), id).await?;
    let top = top_level_parent(parent.id, parent.parent_id);
    add(&state, &user, parent.target(), &body.body, Some(top)).await
}

pub async fn list_replies(
    MaybeUser(viewer): MaybeUser,
    Path(id): Path<Uuid>,
    Query(params): Query<PageParams>,
    State(state): State<AppState>,
) -> Result<Json<Page<CommentView>>, AppError> {
    let viewer = viewer.map(|v| v.id);
    let parent = visible_comment(&state, viewer, id).await?;
    let limit = params.limit();
    let rows = repository::replies(state.db(), parent.id, params.decode_cursor()?, limit).await?;
    Ok(Json(page(&state, rows, viewer, limit)))
}

// ----------------------------------------------------------------- delete --

pub async fn remove(
    user: CurrentUser,
    Path(id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<StatusCode, AppError> {
    if repository::delete_permitted(state.db(), id, user.id).await? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        // Either it doesn't exist or the caller isn't allowed — don't leak which.
        Err(AppError::NotFound("comment"))
    }
}

// ---------------------------------------------------------------- helpers --

async fn add(
    state: &AppState,
    user: &CurrentUser,
    target: Target,
    body: &str,
    parent: Option<Uuid>,
) -> Result<(StatusCode, Json<CommentView>), AppError> {
    let text = validate_body(body)?;
    let row = repository::create(state.db(), target, user.id, &text, parent).await?;
    Ok((StatusCode::CREATED, Json(view(state, row, Some(user.id)))))
}

/// Videos follow `videos::repository::visible_to`: a private (or unfinished)
/// video is 404 for everyone but its owner. Posts have no visibility.
async fn ensure_target_visible(
    state: &AppState,
    viewer: Option<Uuid>,
    target: Target,
) -> Result<(), AppError> {
    match target {
        Target::Video(id) if !videos::is_visible(state.db(), viewer, id).await? => {
            Err(AppError::NotFound("video"))
        }
        _ => Ok(()),
    }
}

/// A comment whose post/video `viewer` may see; 404 otherwise.
async fn visible_comment(
    state: &AppState,
    viewer: Option<Uuid>,
    id: Uuid,
) -> Result<CommentRow, AppError> {
    let row = repository::by_id(state.db(), id)
        .await?
        .ok_or(AppError::NotFound("comment"))?;
    ensure_target_visible(state, viewer, row.target())
        .await
        .map_err(|_| AppError::NotFound("comment"))?;
    Ok(row)
}

fn page(
    state: &AppState,
    rows: Vec<CommentRow>,
    viewer: Option<Uuid>,
    limit: i64,
) -> Page<CommentView> {
    let rows = Page::build(rows, limit, CommentRow::cursor);
    Page {
        items: rows
            .items
            .into_iter()
            .map(|r| view(state, r, viewer))
            .collect(),
        next_cursor: rows.next_cursor,
    }
}

fn view(state: &AppState, row: CommentRow, viewer: Option<Uuid>) -> CommentView {
    CommentView {
        can_delete: may_delete(viewer, row.author_id, row.target_author_id),
        id: row.id,
        body: row.body,
        created_at: row.created_at,
        author: CommentAuthor {
            id: row.author_id,
            username: row.author_username,
            avatar_url: avatar_url(
                state.storage().as_ref(),
                row.author_avatar_key.as_deref(),
                row.author_avatar_url,
            ),
        },
        parent_id: row.parent_id,
        reply_count: row.reply_count,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: Uuid = Uuid::from_u128(1);
    const B: Uuid = Uuid::from_u128(2);

    #[test]
    fn replying_to_a_top_level_comment_attaches_to_it() {
        assert_eq!(top_level_parent(A, None), A);
    }

    #[test]
    fn replying_to_a_reply_attaches_to_its_parent() {
        assert_eq!(top_level_parent(B, Some(A)), A);
    }

    #[test]
    fn comment_author_and_content_owner_may_delete() {
        let author = Uuid::from_u128(10);
        let owner = Uuid::from_u128(20);
        assert!(may_delete(Some(author), author, owner));
        assert!(may_delete(Some(owner), author, owner));
        assert!(!may_delete(Some(Uuid::from_u128(30)), author, owner));
        assert!(!may_delete(None, author, owner));
    }
}
