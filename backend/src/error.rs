use std::fmt::Display;

use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};

#[derive(Debug)]
pub enum ApiError {
    Invalid(&'static str),
    Unauthorized(&'static str),
    Forbidden(&'static str),
    Conflict(&'static str),
    TooMany(&'static str),
    /// Another server, such as the mail server, let us down.
    BadGateway(&'static str),
    /// Something the panel depends on, such as Docker, isn't available.
    Unavailable(&'static str),
    /// The account has to confirm its email address first.
    Unconfirmed,
    NotFound(&'static str),
    /// Holds details for the log only. The response doesn't include them.
    Internal(String),
}

impl ApiError {
    pub fn internal(error: impl Display) -> Self {
        Self::Internal(error.to_string())
    }

    /// Turns a duplicate value into a conflict with this message.
    pub fn unique(error: sqlx::Error, message: &'static str) -> Self {
        match error.as_database_error() {
            Some(db) if db.is_unique_violation() => Self::Conflict(message),
            _ => error.into(),
        }
    }
}

impl From<sqlx::Error> for ApiError {
    fn from(error: sqlx::Error) -> Self {
        Self::internal(error)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let (status, message) = match self {
            Self::Invalid(message) => (StatusCode::UNPROCESSABLE_ENTITY, message),
            Self::Unauthorized(message) => (StatusCode::UNAUTHORIZED, message),
            Self::Forbidden(message) => (StatusCode::FORBIDDEN, message),
            Self::Conflict(message) => (StatusCode::CONFLICT, message),
            Self::TooMany(message) => (StatusCode::TOO_MANY_REQUESTS, message),
            Self::BadGateway(message) => (StatusCode::BAD_GATEWAY, message),
            Self::Unavailable(message) => (StatusCode::SERVICE_UNAVAILABLE, message),
            Self::Unconfirmed => {
                return (
                    StatusCode::FORBIDDEN,
                    Json(serde_json::json!({
                        "error": "Confirm your email address first.",
                        "code": "confirm_email",
                    })),
                )
                    .into_response();
            }
            Self::NotFound(message) => (StatusCode::NOT_FOUND, message),
            Self::Internal(error) => {
                tracing::error!(%error, "request failed");
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Something went wrong in the backend. Check its logs.",
                )
            }
        };
        (status, Json(serde_json::json!({ "error": message }))).into_response()
    }
}
