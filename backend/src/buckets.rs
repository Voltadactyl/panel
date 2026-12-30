//! Storage for backups outside the nodes, on Amazon S3 or something that works like it.

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use serde::{Deserialize, Serialize, Serializer};
use sqlx::PgPool;

use crate::{AppState, activity::Log, docker, error::ApiError, nodes, secrets::Sealed};

#[derive(sqlx::FromRow)]
pub struct Bucket {
    endpoint: String,
    region: String,
    bucket: String,
    access_key: Sealed,
    secret_key: Sealed,
}

impl Bucket {
    pub async fn find(db: &PgPool, id: i64) -> Result<Self, sqlx::Error> {
        sqlx::query_as(
            "SELECT endpoint, region, bucket, access_key, secret_key FROM buckets WHERE id = $1",
        )
        .bind(id)
        .fetch_one(db)
        .await
    }

    /// Tells rclone about this bucket, as the remote "s3".
    pub fn env(&self) -> Vec<String> {
        [
            ("TYPE", "s3"),
            ("PROVIDER", "Other"),
            ("ENDPOINT", &self.endpoint),
            ("REGION", &self.region),
            ("ACCESS_KEY_ID", &self.access_key),
            ("SECRET_ACCESS_KEY", &self.secret_key),
        ]
        .map(|(name, value)| format!("RCLONE_CONFIG_S3_{name}={value}"))
        .into()
    }

    /// Where a file is, for rclone.
    pub fn path(&self, file: &str) -> String {
        format!("s3:{}/voltadactyl/{file}", self.bucket)
    }
}

/// A bucket without its secret key, which never leaves the backend.
#[derive(Serialize, sqlx::FromRow)]
pub struct View {
    id: i64,
    endpoint: String,
    region: String,
    bucket: String,
    #[serde(serialize_with = "plain")]
    access_key: Sealed,
    backups: i64,
}

fn plain<S: Serializer>(secret: &Sealed, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(secret)
}

pub async fn list(State(state): State<AppState>) -> Result<Json<Vec<View>>, ApiError> {
    let buckets = sqlx::query_as(
        "SELECT id, endpoint, region, bucket, access_key,
                (SELECT count(*) FROM backups WHERE bucket_id = buckets.id) AS backups
         FROM buckets ORDER BY bucket, id",
    )
    .fetch_all(&state.db)
    .await?;
    Ok(Json(buckets))
}

#[derive(Deserialize)]
pub struct NewBucket {
    endpoint: String,
    #[serde(default)]
    region: String,
    bucket: String,
    access_key: String,
    secret_key: String,
}

impl NewBucket {
    fn check(self) -> Result<Bucket, ApiError> {
        let is_word = |text: &str, most: usize| {
            (1..=most).contains(&text.len()) && text.bytes().all(|byte| byte.is_ascii_graphic())
        };
        let mut endpoint = self.endpoint.trim().trim_end_matches('/').to_lowercase();
        if !endpoint.contains("://") {
            endpoint = format!("https://{endpoint}");
        }
        let has_scheme = endpoint.starts_with("https://") || endpoint.starts_with("http://");
        if !has_scheme || !is_word(&endpoint, 300) || endpoint.ends_with("://") {
            return Err(ApiError::Invalid(
                "Enter the endpoint, such as https://s3.eu-central-1.amazonaws.com.",
            ));
        }
        let bucket = self.bucket.trim();
        let bucket_ok = (3..=63).contains(&bucket.len())
            && bucket.starts_with(|first: char| first.is_ascii_alphanumeric())
            && bucket
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b".-_".contains(&b));
        if !bucket_ok {
            return Err(ApiError::Invalid("Enter the name of an existing bucket."));
        }
        let region = match self.region.trim() {
            "" => "us-east-1",
            region => region,
        };
        let (access_key, secret_key) = (self.access_key.trim(), self.secret_key.trim());
        if !is_word(region, 60) || !is_word(access_key, 200) || !is_word(secret_key, 500) {
            return Err(ApiError::Invalid(
                "Check the region, access key and secret key.",
            ));
        }
        Ok(Bucket {
            region: region.into(),
            bucket: bucket.into(),
            access_key: Sealed(access_key.into()),
            secret_key: Sealed(secret_key.into()),
            endpoint,
        })
    }
}

/// Adds a bucket once it works, or gives one that's already there new keys.
pub async fn create(
    State(state): State<AppState>,
    log: Log,
    Json(new): Json<NewBucket>,
) -> Result<StatusCode, ApiError> {
    let bucket = new.check()?;
    let docker = state.nodes.docker(state.nodes.local).await?;
    let test = bucket.path("test");
    let work = async {
        // Someone is waiting for this one.
        let command = ["touch", &test, "--retries=1", "--low-level-retries=1"];
        docker::run_rclone(&docker, None, &command, bucket.env()).await?;
        docker::run_rclone(&docker, None, &["deletefile", &test], bucket.env()).await
    };
    work.await
        .map_err(|reason| ApiError::Refused(format!("The bucket doesn't work: {reason}")))?;
    sqlx::query(
        "INSERT INTO buckets (endpoint, region, bucket, access_key, secret_key)
         VALUES ($1, $2, $3, $4, $5)
         ON CONFLICT ON CONSTRAINT buckets_place_key DO UPDATE
         SET region = $2, access_key = $4, secret_key = $5",
    )
    .bind(bucket.endpoint)
    .bind(bucket.region)
    .bind(&bucket.bucket)
    .bind(bucket.access_key)
    .bind(bucket.secret_key)
    .execute(&state.db)
    .await?;
    log.write("Added bucket", &bucket.bucket).await;
    Ok(StatusCode::CREATED)
}

/// Forgets a bucket. Nothing in it changes.
pub async fn remove(
    State(state): State<AppState>,
    log: Log,
    Path(id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    let removed = sqlx::query_scalar("DELETE FROM buckets WHERE id = $1 RETURNING bucket")
        .bind(id)
        .fetch_optional(&state.db)
        .await
        .map_err(|error| match error.as_database_error() {
            Some(db) if db.is_foreign_key_violation() => ApiError::Conflict(
                "This bucket still has backups or a node that uses it. Change those first.",
            ),
            _ => error.into(),
        })?;
    let name: String = removed.ok_or(ApiError::NotFound("This bucket no longer exists."))?;
    log.write("Removed bucket", &name).await;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct Choice {
    /// Nothing keeps backups on the node itself.
    bucket_id: Option<i64>,
}

/// Chooses where new backups of a node's services go.
pub async fn choose(
    State(state): State<AppState>,
    log: Log,
    Path(node): Path<i64>,
    Json(choice): Json<Choice>,
) -> Result<StatusCode, ApiError> {
    if nodes::has_wings(&state.db, node).await? {
        return Err(ApiError::Conflict(
            "Wings keeps backups on the node itself for now.",
        ));
    }
    let saved = sqlx::query("UPDATE nodes SET bucket_id = $2 WHERE id = $1")
        .bind(node)
        .bind(choice.bucket_id)
        .execute(&state.db)
        .await
        .map_err(|error| match error.as_database_error() {
            Some(db) if db.is_foreign_key_violation() => {
                ApiError::NotFound("This bucket no longer exists.")
            }
            _ => error.into(),
        })?;
    if saved.rows_affected() == 0 {
        return Err(ApiError::NotFound("This node no longer exists."));
    }
    let name = nodes::name(&state.db, node).await?;
    log.write("Changed where backups go for node", &name).await;
    Ok(StatusCode::NO_CONTENT)
}
