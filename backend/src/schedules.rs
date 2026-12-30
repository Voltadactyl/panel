//! Starts, stops and restarts services, or sends them commands, at times that people choose.

use std::time::Duration;

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use serde::{Deserialize, Serialize};

use crate::{
    AppState, activity::Log, auth::CurrentUser, backups, error::ApiError, members, services,
};

/// How many schedules a service can have.
const MOST: i64 = 50;

/// When something runs, such as "30 4 * * 1" for every Monday at 4:30.
struct Cron {
    /// Each bit stands for a value on which it runs.
    minutes: u64,
    hours: u64,
    days: u64,
    months: u64,
    /// Sunday is 0.
    weekdays: u64,
    /// With both a day of the month and a weekday, either one is enough, like in other crons.
    either_day: bool,
}

/// A minute on the clock of some time zone.
#[derive(Clone, Copy, sqlx::FromRow)]
struct Moment {
    minute: i32,
    hour: i32,
    day: i32,
    month: i32,
    weekday: i32,
}

impl Cron {
    fn parse(text: &str) -> Option<Self> {
        let fields: Vec<&str> = text.split_ascii_whitespace().collect();
        let [minutes, hours, days, months, weekdays] = fields[..] else {
            return None;
        };
        let mut on = read_field(weekdays, 0, 7)?;
        // Sunday can also be written as 7.
        if on & 1 << 7 != 0 {
            on |= 1;
        }
        Some(Self {
            minutes: read_field(minutes, 0, 59)?,
            hours: read_field(hours, 0, 23)?,
            days: read_field(days, 1, 31)?,
            months: read_field(months, 1, 12)?,
            weekdays: on,
            either_day: !days.starts_with('*') && !weekdays.starts_with('*'),
        })
    }

    fn matches(&self, now: Moment) -> bool {
        let has = |field: u64, value: i32| field & 1 << value != 0;
        let day = has(self.days, now.day);
        let weekday = has(self.weekdays, now.weekday);
        let on_day = if self.either_day {
            day || weekday
        } else {
            day && weekday
        };
        on_day
            && has(self.minutes, now.minute)
            && has(self.hours, now.hour)
            && has(self.months, now.month)
    }
}

/// Reads a list such as "0,30", "9-17", "*/5" or "10-20/2".
fn read_field(text: &str, least: u32, most: u32) -> Option<u64> {
    let number = |text: &str| {
        let digits = !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
        let number: u32 = text.parse().ok()?;
        (digits && (least..=most).contains(&number)).then_some(number)
    };
    let mut field = 0;
    for part in text.split(',') {
        let (range, step) = match part.split_once('/') {
            Some((range, step)) => (range, Some(step.parse().ok().filter(|&step| step > 0)?)),
            None => (part, None),
        };
        let (from, to) = match range.split_once('-') {
            Some((from, to)) => (number(from)?, number(to)?),
            None if range == "*" => (least, most),
            // "5/10" means every tenth from 5 on.
            None if step.is_some() => (number(range)?, most),
            None => (number(range)?, number(range)?),
        };
        if from > to {
            return None;
        }
        for value in (from..=to).step_by(step.unwrap_or(1)) {
            field |= 1 << value;
        }
    }
    Some(field)
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Action {
    Start,
    Stop,
    Restart,
    Command,
    Backup,
}

impl Action {
    fn name(self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::Stop => "stop",
            Self::Restart => "restart",
            Self::Command => "command",
            Self::Backup => "backup",
        }
    }
}

/// Also works while the service's node is offline.
async fn service_name(state: &AppState, id: i64) -> Result<String, ApiError> {
    sqlx::query_scalar("SELECT name FROM services WHERE id = $1")
        .bind(id)
        .fetch_optional(&state.db)
        .await?
        .ok_or(ApiError::NotFound("This service no longer exists."))
}

#[derive(Serialize, sqlx::FromRow)]
pub struct Schedule {
    id: i64,
    cron: String,
    timezone: String,
    action: String,
    command: Option<String>,
    /// Unix timestamp in seconds.
    last_run_at: Option<i64>,
    /// Why the last run failed.
    last_error: Option<String>,
}

pub async fn list(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<Vec<Schedule>>, ApiError> {
    service_name(&state, id).await?;
    let schedules = sqlx::query_as(
        "SELECT id, cron, timezone, action, command,
                extract(epoch FROM last_run_at)::bigint AS last_run_at, last_error
         FROM schedules WHERE service_id = $1 ORDER BY id",
    )
    .bind(id)
    .fetch_all(&state.db)
    .await?;
    Ok(Json(schedules))
}

#[derive(Deserialize)]
pub struct NewSchedule {
    cron: String,
    /// Such as "Europe/Amsterdam".
    #[serde(default = "utc")]
    timezone: String,
    action: Action,
    command: Option<String>,
}

fn utc() -> String {
    "UTC".into()
}

pub async fn create(
    State(state): State<AppState>,
    log: Log,
    Path(id): Path<i64>,
    user: CurrentUser,
    Json(new): Json<NewSchedule>,
) -> Result<(StatusCode, Json<serde_json::Value>), ApiError> {
    // Otherwise a schedule could do what someone isn't allowed to do themselves.
    let need = match new.action {
        Action::Start | Action::Stop | Action::Restart => "power",
        Action::Command => "console",
        Action::Backup => "backups",
    };
    members::check(&state.db, &user, id, need).await?;
    let cron = new.cron.split_ascii_whitespace().collect::<Vec<_>>();
    let cron = cron.join(" ");
    if cron.len() > 200 || Cron::parse(&cron).is_none() {
        return Err(ApiError::Invalid(
            "Enter five cron fields, such as 30 4 * * 1 for every Monday at 4:30.",
        ));
    }
    let known: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_timezone_names WHERE name = $1)")
            .bind(&new.timezone)
            .fetch_one(&state.db)
            .await?;
    if !known {
        return Err(ApiError::Invalid("The panel doesn't know this time zone."));
    }
    let name = service_name(&state, id).await?;
    let command = match new.action {
        Action::Command => {
            let command = new.command.unwrap_or_default().trim().to_owned();
            services::takes_command(&state, id, &command).await?;
            Some(command)
        }
        _ => None,
    };
    let added: Option<i64> = sqlx::query_scalar(
        "INSERT INTO schedules (service_id, cron, timezone, action, command)
         SELECT $1, $2, $3, $4, $5
         WHERE (SELECT count(*) FROM schedules WHERE service_id = $1) < $6
         RETURNING id",
    )
    .bind(id)
    .bind(&cron)
    .bind(&new.timezone)
    .bind(new.action.name())
    .bind(command)
    .bind(MOST)
    .fetch_optional(&state.db)
    .await?;
    let added = added.ok_or(ApiError::Conflict("A service can have up to 50 schedules."))?;
    let target = format!("{} at {cron} for {name}", new.action.name());
    log.write("Added schedule", &target).await;
    Ok((
        StatusCode::CREATED,
        Json(serde_json::json!({ "id": added })),
    ))
}

pub async fn remove(
    State(state): State<AppState>,
    log: Log,
    Path((id, schedule)): Path<(i64, i64)>,
) -> Result<StatusCode, ApiError> {
    let name = service_name(&state, id).await?;
    let removed: Option<(String, String)> = sqlx::query_as(
        "DELETE FROM schedules WHERE id = $1 AND service_id = $2 RETURNING action, cron",
    )
    .bind(schedule)
    .bind(id)
    .fetch_optional(&state.db)
    .await?;
    let (action, cron) = removed.ok_or(ApiError::NotFound("This schedule no longer exists."))?;
    let target = format!("{action} at {cron} for {name}");
    log.write("Removed schedule", &target).await;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(sqlx::FromRow)]
struct Due {
    id: i64,
    service_id: i64,
    cron: String,
    action: String,
    command: Option<String>,
    /// The start of the current minute, as a Unix timestamp.
    now: i64,
    #[sqlx(flatten)]
    clock: Moment,
}

/// Runs what's due, forever. What was missed while the panel was off is skipped.
pub async fn keep_running(state: AppState) {
    loop {
        if let Err(error) = run_due(&state).await {
            tracing::error!(%error, "couldn't run the schedules");
        }
        tokio::time::sleep(Duration::from_secs(10)).await;
    }
}

async fn run_due(state: &AppState) -> Result<(), sqlx::Error> {
    let schedules: Vec<Due> = sqlx::query_as(
        "SELECT id, service_id, cron, action, command,
                extract(epoch FROM date_trunc('minute', now()))::bigint AS now,
                extract(minute FROM local)::int AS minute, extract(hour FROM local)::int AS hour,
                extract(day FROM local)::int AS day, extract(month FROM local)::int AS month,
                extract(dow FROM local)::int AS weekday
         FROM schedules, LATERAL (SELECT now() AT TIME ZONE timezone AS local) AS clock",
    )
    .fetch_all(&state.db)
    .await?;
    for due in schedules {
        if !Cron::parse(&due.cron).is_some_and(|cron| cron.matches(due.clock)) {
            continue;
        }
        let claimed = sqlx::query(
            "UPDATE schedules SET last_run_at = to_timestamp($2)
             WHERE id = $1 AND coalesce(last_run_at < to_timestamp($2), true)",
        )
        .bind(due.id)
        .bind(due.now)
        .execute(&state.db)
        .await?;
        if claimed.rows_affected() == 0 {
            continue;
        }
        let state = state.clone();
        tokio::spawn(async move {
            let error = run(&state, &due).await.err().map(|error| {
                tracing::warn!(%error, id = due.id, "a schedule failed");
                error.to_string()
            });
            let saved = sqlx::query("UPDATE schedules SET last_error = $2 WHERE id = $1")
                .bind(due.id)
                .bind(error)
                .execute(&state.db)
                .await;
            if let Err(error) = saved {
                tracing::error!(%error, "couldn't save how a schedule went");
            }
        });
    }
    Ok(())
}

async fn run(state: &AppState, due: &Due) -> Result<(), ApiError> {
    let (service, log) = (Path(due.service_id), Log::panel(state).on(due.service_id));
    let state = State(state.clone());
    match (due.action.as_str(), &due.command) {
        ("start", _) => services::start(state, log, service).await.map(drop),
        ("backup", _) => backups::run_scheduled(&state, due.service_id, log).await,
        ("stop", _) => services::stop(state, log, service).await.map(drop),
        ("restart", _) => {
            // Someone may have stopped it on purpose.
            if !services::is_up(&state, due.service_id).await? {
                return Err(ApiError::Conflict("It wasn't running."));
            }
            services::restart(state, log, service).await.map(drop)
        }
        (_, Some(command)) => {
            let command = Json(services::Command::new(command.clone()));
            let sent = services::command(state, log, service, command).await;
            sent.map(drop)
        }
        _ => Err(ApiError::internal("a schedule without a command")),
    }
}

#[cfg(test)]
mod tests {
    use super::{Cron, Moment};

    fn matches(cron: &str, [minute, hour, day, month, weekday]: [i32; 5]) -> bool {
        Cron::parse(cron).unwrap().matches(Moment {
            minute,
            hour,
            day,
            month,
            weekday,
        })
    }

    #[test]
    fn crons_match_the_right_minutes() {
        // 4:30 on Monday, June 15.
        let now = [30, 4, 15, 6, 1];
        for cron in [
            "* * * * *",
            "30 4 * * *",
            "*/15 4 * * *",
            "0,30 1-5 * * 1",
            "10/20 */2 * 6 *",
            "30 4 15 * 5",
            "30 4 1 * 1-5",
        ] {
            assert!(matches(cron, now), "{cron}");
        }
        for cron in [
            "31 4 * * *",
            "30 5 * * *",
            "*/20 4 * * *",
            "30 4 * * 2",
            "30 4 15 7 *",
            "30 4 1 * 5",
            "30 4 */2 * 2",
        ] {
            assert!(!matches(cron, now), "{cron}");
        }
        // Sunday is both 0 and 7.
        assert!(matches("0 0 * * 7", [0, 0, 1, 1, 0]));
        assert!(matches("0 0 * * 5-7", [0, 0, 1, 1, 0]));
    }

    #[test]
    fn wrong_crons_are_refused() {
        for cron in [
            "",
            "* * * *",
            "* * * * * *",
            "60 * * * *",
            "* 24 * * *",
            "* * 0 * *",
            "* * * 13 *",
            "* * * * 8",
            "*/0 * * * *",
            "5-1 * * * *",
            "a * * * *",
            "+5 * * * *",
            "1,,2 * * * *",
            "-1 * * * *",
        ] {
            assert!(Cron::parse(cron).is_none(), "{cron}");
        }
    }
}
