use std::{
    borrow::Cow,
    fmt::{self, Display},
};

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
    /// Docker refused, with a reason that an admin can act on.
    Docker(String),
    /// Another server can't be used, with a reason that an admin can act on.
    Refused(String),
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

impl Display for ApiError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Invalid(message)
            | Self::Unauthorized(message)
            | Self::Forbidden(message)
            | Self::Conflict(message)
            | Self::TooMany(message)
            | Self::BadGateway(message)
            | Self::Unavailable(message)
            | Self::NotFound(message) => message,
            Self::Docker(message) | Self::Refused(message) => message,
            Self::Unconfirmed => "Confirm your email address first.",
            Self::Internal(_) => "Something went wrong in the backend. Check its logs.",
        })
    }
}

impl From<sqlx::Error> for ApiError {
    fn from(error: sqlx::Error) -> Self {
        Self::internal(error)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let (status, message): (_, Cow<str>) = match self {
            Self::Invalid(message) => (StatusCode::UNPROCESSABLE_ENTITY, message.into()),
            Self::Unauthorized(message) => (StatusCode::UNAUTHORIZED, message.into()),
            Self::Forbidden(message) => (StatusCode::FORBIDDEN, message.into()),
            Self::Conflict(message) => (StatusCode::CONFLICT, message.into()),
            Self::TooMany(message) => (StatusCode::TOO_MANY_REQUESTS, message.into()),
            Self::BadGateway(message) => (StatusCode::BAD_GATEWAY, message.into()),
            Self::Unavailable(message) => (StatusCode::SERVICE_UNAVAILABLE, message.into()),
            Self::Refused(message) => (StatusCode::UNPROCESSABLE_ENTITY, message.into()),
            Self::Docker(message) => (StatusCode::BAD_GATEWAY, message.into()),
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
            Self::NotFound(message) => (StatusCode::NOT_FOUND, message.into()),
            Self::Internal(error) => {
                tracing::error!(%error, "request failed");
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Something went wrong in the backend. Check its logs.".into(),
                )
            }
        };
        (status, Json(serde_json::json!({ "error": message }))).into_response()
    }
}
