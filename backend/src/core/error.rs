//! The one error type every handler returns.
//!
//! `AppError` implements [`IntoResponse`], so handlers can just `?` their way
//! through fallible code and every failure becomes a consistent JSON envelope:
//!
//! ```json
//! { "error": { "code": "not_found", "message": "post not found" } }
//! ```

use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::json;

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("configuration error: {0}")]
    Config(String),

    #[error("{0}")]
    BadRequest(String),

    #[error("unauthorized")]
    Unauthorized,

    #[error("forbidden")]
    Forbidden,

    /// 403 with a reason the client may show (e.g. "you are muted").
    #[error("{0}")]
    Denied(String),

    #[error("{0} not found")]
    NotFound(&'static str),

    #[error("{0}")]
    Conflict(String),

    #[error("{0}")]
    TooManyRequests(String),
    /// A money movement would take a balance below zero.
    #[error("insufficient funds")]
    InsufficientFunds,

    #[error("validation failed")]
    Validation(Vec<FieldError>),

    #[error("upstream provider error: {0}")]
    Upstream(String),

    #[error("storage error: {0}")]
    Storage(String),

    #[error(transparent)]
    Database(#[from] sqlx::Error),

    #[error(transparent)]
    Migration(#[from] sqlx::migrate::MigrateError),

    #[error(transparent)]
    Unexpected(#[from] anyhow::Error),
}

#[derive(Debug, serde::Serialize)]
pub struct FieldError {
    pub field: String,
    pub message: String,
}

impl AppError {
    fn parts(&self) -> (StatusCode, &'static str) {
        match self {
            AppError::BadRequest(_) => (StatusCode::BAD_REQUEST, "bad_request"),
            AppError::Unauthorized => (StatusCode::UNAUTHORIZED, "unauthorized"),
            AppError::Forbidden | AppError::Denied(_) => (StatusCode::FORBIDDEN, "forbidden"),
            AppError::NotFound(_) => (StatusCode::NOT_FOUND, "not_found"),
            AppError::Conflict(_) => (StatusCode::CONFLICT, "conflict"),
            AppError::TooManyRequests(_) => (StatusCode::TOO_MANY_REQUESTS, "rate_limited"),
            AppError::InsufficientFunds => (StatusCode::CONFLICT, "insufficient_funds"),
            AppError::Validation(_) => (StatusCode::UNPROCESSABLE_ENTITY, "validation_error"),
            AppError::Upstream(_) => (StatusCode::BAD_GATEWAY, "upstream_error"),
            AppError::Storage(_) => (StatusCode::BAD_GATEWAY, "storage_error"),
            AppError::Config(_)
            | AppError::Database(_)
            | AppError::Migration(_)
            | AppError::Unexpected(_) => (StatusCode::INTERNAL_SERVER_ERROR, "internal_error"),
        }
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let (status, code) = self.parts();

        // Log the full detail server-side; never leak internals to clients.
        if status.is_server_error() {
            tracing::error!(error = %self, "request failed");
        } else {
            tracing::debug!(error = %self, "request rejected");
        }

        let message = match status {
            StatusCode::INTERNAL_SERVER_ERROR => "something went wrong".to_string(),
            _ => self.to_string(),
        };

        let mut body = json!({ "error": { "code": code, "message": message } });
        if let AppError::Validation(fields) = &self {
            body["error"]["fields"] = json!(fields);
        }

        (status, Json(body)).into_response()
    }
}

/// Ergonomic helper: `AppError::bad_request("...")`.
impl AppError {
    pub fn bad_request(msg: impl Into<String>) -> Self {
        AppError::BadRequest(msg.into())
    }
    pub fn conflict(msg: impl Into<String>) -> Self {
        AppError::Conflict(msg.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::to_bytes;

    async fn render(err: AppError) -> (StatusCode, serde_json::Value) {
        let res = err.into_response();
        let status = res.status();
        let bytes = to_bytes(res.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    #[tokio::test]
    async fn every_variant_maps_to_its_status_and_code() {
        let cases = [
            (AppError::bad_request("x"), 400, "bad_request"),
            (AppError::Unauthorized, 401, "unauthorized"),
            (AppError::Forbidden, 403, "forbidden"),
            (AppError::Denied("you are muted".into()), 403, "forbidden"),
            (AppError::NotFound("video"), 404, "not_found"),
            (AppError::conflict("taken"), 409, "conflict"),
            (
                AppError::TooManyRequests("slow down".into()),
                429,
                "rate_limited",
            ),
            (AppError::InsufficientFunds, 409, "insufficient_funds"),
            (AppError::Validation(vec![]), 422, "validation_error"),
            (AppError::Upstream("g".into()), 502, "upstream_error"),
            (AppError::Storage("s".into()), 502, "storage_error"),
            (AppError::Config("c".into()), 500, "internal_error"),
            (
                AppError::Database(sqlx::Error::RowNotFound),
                500,
                "internal_error",
            ),
            (
                AppError::Unexpected(anyhow::anyhow!("boom")),
                500,
                "internal_error",
            ),
        ];
        for (err, status, code) in cases {
            let (s, body) = render(err).await;
            assert_eq!(
                (s.as_u16(), body["error"]["code"].as_str().unwrap()),
                (status, code)
            );
        }
    }

    #[tokio::test]
    async fn client_errors_show_their_message_but_internals_never_leak() {
        let (_, body) = render(AppError::NotFound("video")).await;
        assert_eq!(body["error"]["message"], "video not found");
        let (_, body) = render(AppError::conflict("username taken")).await;
        assert_eq!(body["error"]["message"], "username taken");
        let (_, body) = render(AppError::Unexpected(anyhow::anyhow!("db password=hunter2"))).await;
        assert_eq!(body["error"]["message"], "something went wrong");
        let (_, body) = render(AppError::Config("JWT_SECRET".into())).await;
        assert_eq!(body["error"]["message"], "something went wrong");
    }

    #[tokio::test]
    async fn validation_errors_list_their_fields() {
        let (_, body) = render(AppError::Validation(vec![FieldError {
            field: "title".into(),
            message: "too long".into(),
        }]))
        .await;
        assert_eq!(body["error"]["fields"][0]["field"], "title");
        assert_eq!(body["error"]["fields"][0]["message"], "too long");
        let (_, body) = render(AppError::bad_request("x")).await;
        assert!(body["error"].get("fields").is_none());
    }
}
