//! Starts, stops, restarts and backs up services, or sends them commands, at times that people
//! choose. A schedule can do several of these after each other, with waits in between.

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

/// The longest that one step can wait, in seconds.
const LONGEST_WAIT: u32 = 24 * 60 * 60;

/// How many steps a schedule can have.
const MOST_STEPS: usize = 20;

#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "lowercase")]
enum Step {
    Start,
    Stop,
    Restart,
    Backup,
    Command { command: String },
    Wait { seconds: u32 },
}

impl Step {
    fn name(&self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::Stop => "stop",
            Self::Restart => "restart",
            Self::Backup => "backup",
            Self::Command { .. } => "command",
            Self::Wait { .. } => "wait",
        }
    }

    /// What someone has to be allowed to do for this.
    fn need(&self) -> Option<&'static str> {
        match self {
            Self::Start | Self::Stop | Self::Restart => Some("power"),
            Self::Command { .. } => Some("console"),
            Self::Backup => Some("backups"),
            Self::Wait { .. } => None,
        }
    }
}

/// Such as "command, wait, restart".
fn summary(steps: &[Step]) -> String {
    let names: Vec<_> = steps.iter().map(Step::name).collect();
    names.join(", ")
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
    steps: Steps,
    /// Whether it goes on after a step that failed.
    keep_going: bool,
    /// The step it's at, counted from 0. Nothing while it isn't running.
    step: Option<i32>,
    /// Unix timestamp in seconds.
    last_run_at: Option<i64>,
    /// Why the last run failed.
    last_error: Option<String>,
}

type Steps = sqlx::types::Json<Vec<Step>>;

pub async fn list(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<Vec<Schedule>>, ApiError> {
    service_name(&state, id).await?;
    let schedules = sqlx::query_as(
        "SELECT id, cron, timezone, steps, keep_going, step,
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
    #[serde(default)]
    steps: Vec<Step>,
    /// The only step, instead of a list.
    #[serde(flatten)]
    only: Option<Step>,
    #[serde(default)]
    keep_going: bool,
}

fn utc() -> String {
    "UTC".into()
}

impl NewSchedule {
    /// Checks everything about it, and that this account may do each step itself.
    async fn check(
        mut self,
        state: &AppState,
        user: &CurrentUser,
        id: i64,
    ) -> Result<Self, ApiError> {
        if self.steps.is_empty() {
            self.steps.extend(self.only.take());
        }
        if self.steps.is_empty() {
            return Err(ApiError::Invalid("Add at least one step."));
        }
        if self.steps.len() > MOST_STEPS {
            return Err(ApiError::Invalid("A schedule can have up to 20 steps."));
        }
        // Otherwise a schedule could do what someone isn't allowed to do themselves.
        for need in self.steps.iter().filter_map(Step::need) {
            members::check(&state.db, user, id, need).await?;
        }
        let cron = self.cron.split_ascii_whitespace().collect::<Vec<_>>();
        self.cron = cron.join(" ");
        if self.cron.len() > 200 || Cron::parse(&self.cron).is_none() {
            return Err(ApiError::Invalid(
                "Enter five cron fields, such as 30 4 * * 1 for every Monday at 4:30.",
            ));
        }
        let known: bool =
            sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_timezone_names WHERE name = $1)")
                .bind(&self.timezone)
                .fetch_one(&state.db)
                .await?;
        if !known {
            return Err(ApiError::Invalid("The panel doesn't know this time zone."));
        }
        if let Some(Step::Wait { .. }) = self.steps.last() {
            return Err(ApiError::Invalid(
                "Add something to do after the last wait.",
            ));
        }
        for step in &mut self.steps {
            match step {
                Step::Wait { seconds } if !(1..=LONGEST_WAIT).contains(seconds) => {
                    return Err(ApiError::Invalid("A step can wait up to 24 hours."));
                }
                Step::Command { command } => {
                    *command = command.trim().to_owned();
                    services::takes_command(state, id, command).await?;
                }
                _ => {}
            }
        }
        Ok(self)
    }

    fn describe(&self, service: &str) -> String {
        format!("{} at {} for {service}", summary(&self.steps), self.cron)
    }
}

pub async fn create(
    State(state): State<AppState>,
    log: Log,
    Path(id): Path<i64>,
    user: CurrentUser,
    Json(new): Json<NewSchedule>,
) -> Result<(StatusCode, Json<serde_json::Value>), ApiError> {
    let new = new.check(&state, &user, id).await?;
    let name = service_name(&state, id).await?;
    let added: Option<i64> = sqlx::query_scalar(
        "INSERT INTO schedules (service_id, cron, timezone, steps, keep_going)
         SELECT $1, $2, $3, $4, $5
         WHERE (SELECT count(*) FROM schedules WHERE service_id = $1) < $6
         RETURNING id",
    )
    .bind(id)
    .bind(&new.cron)
    .bind(&new.timezone)
    .bind(sqlx::types::Json(&new.steps))
    .bind(new.keep_going)
    .bind(MOST)
    .fetch_optional(&state.db)
    .await?;
    let added = added.ok_or(ApiError::Conflict("A service can have up to 50 schedules."))?;
    log.write("Added schedule", &new.describe(&name)).await;
    Ok((
        StatusCode::CREATED,
        Json(serde_json::json!({ "id": added })),
    ))
}

/// Replaces everything about a schedule. If it's running, it stops after the current step.
pub async fn update(
    State(state): State<AppState>,
    log: Log,
    Path((id, schedule)): Path<(i64, i64)>,
    user: CurrentUser,
    Json(new): Json<NewSchedule>,
) -> Result<StatusCode, ApiError> {
    let new = new.check(&state, &user, id).await?;
    let name = service_name(&state, id).await?;
    let changed = sqlx::query(
        "UPDATE schedules SET cron = $3, timezone = $4, steps = $5, keep_going = $6,
                              step = NULL, step_at = NULL, last_error = NULL
         WHERE id = $1 AND service_id = $2",
    )
    .bind(schedule)
    .bind(id)
    .bind(&new.cron)
    .bind(&new.timezone)
    .bind(sqlx::types::Json(&new.steps))
    .bind(new.keep_going)
    .execute(&state.db)
    .await?;
    if changed.rows_affected() == 0 {
        return Err(GONE);
    }
    log.write("Changed schedule", &new.describe(&name)).await;
    Ok(StatusCode::NO_CONTENT)
}

const GONE: ApiError = ApiError::NotFound("This schedule no longer exists.");

pub async fn remove(
    State(state): State<AppState>,
    log: Log,
    Path((id, schedule)): Path<(i64, i64)>,
) -> Result<StatusCode, ApiError> {
    let name = service_name(&state, id).await?;
    let removed: Option<(Steps, String)> = sqlx::query_as(
        "DELETE FROM schedules WHERE id = $1 AND service_id = $2 RETURNING steps, cron",
    )
    .bind(schedule)
    .bind(id)
    .fetch_optional(&state.db)
    .await?;
    let (steps, cron) = removed.ok_or(GONE)?;
    let target = format!("{} at {cron} for {name}", summary(&steps));
    log.write("Removed schedule", &target).await;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(sqlx::FromRow)]
struct Due {
    cron: String,
    #[sqlx(flatten)]
    clock: Moment,
    #[sqlx(flatten)]
    run: Run,
}

/// One time that a schedule does its steps.
#[derive(sqlx::FromRow)]
struct Run {
    id: i64,
    service_id: i64,
    steps: Steps,
    keep_going: bool,
    /// The minute it began, as a Unix timestamp. Tells it apart from later runs.
    began: i64,
    /// What went wrong so far.
    #[sqlx(default)]
    errors: Option<String>,
}

/// Runs what's due, forever. What was missed while the panel was off is skipped.
pub async fn keep_running(state: AppState) {
    if let Err(error) = go_on(&state).await {
        tracing::error!(%error, "couldn't go on with the schedules");
    }
    loop {
        if let Err(error) = run_due(&state).await {
            tracing::error!(%error, "couldn't run the schedules");
        }
        tokio::time::sleep(Duration::from_secs(10)).await;
    }
}

async fn run_due(state: &AppState) -> Result<(), sqlx::Error> {
    let schedules: Vec<Due> = sqlx::query_as(
        "SELECT id, service_id, cron, steps, keep_going,
                extract(epoch FROM date_trunc('minute', now()))::bigint AS began,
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
        // Skips this time if it's still busy with the last one.
        let claimed = sqlx::query(
            "UPDATE schedules
             SET last_run_at = to_timestamp($2), step = 0, step_at = now(), last_error = NULL
             WHERE id = $1 AND step IS NULL AND coalesce(last_run_at < to_timestamp($2), true)",
        )
        .bind(due.run.id)
        .bind(due.run.began)
        .execute(&state.db)
        .await?;
        if claimed.rows_affected() == 1 {
            tokio::spawn(due.run.finish(state.clone(), 0));
        }
    }
    Ok(())
}

/// Goes on with what was running when the panel stopped. Otherwise a service that a schedule
/// stopped for a moment would stay off.
async fn go_on(state: &AppState) -> Result<(), sqlx::Error> {
    #[derive(sqlx::FromRow)]
    struct Cut {
        step: i32,
        /// How many seconds from now the step begins, or ends if it's a wait.
        due_in: f64,
        #[sqlx(flatten)]
        run: Run,
    }
    let cut: Vec<Cut> = sqlx::query_as(
        "SELECT id, service_id, steps, keep_going, step, last_error AS errors,
                extract(epoch FROM last_run_at)::bigint AS began,
                extract(epoch FROM step_at - now())::float8 AS due_in
         FROM schedules WHERE step IS NOT NULL",
    )
    .fetch_all(&state.db)
    .await?;
    for Cut { step, due_in, run } in cut {
        let state = state.clone();
        let step = usize::try_from(step).unwrap_or_default();
        tokio::spawn(async move {
            // Nobody expects a restart in the evening that belongs to the night.
            if due_in < -3600.0 {
                let error = "The panel was off for too long while it ran.";
                return run.end(&state, Some(error.into())).await;
            }
            tokio::time::sleep(Duration::from_secs_f64(due_in.max(0.0))).await;
            // The node may not be connected yet.
            for _ in 0..60 {
                if services::is_up(&state, run.service_id).await.is_ok() {
                    break;
                }
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
            let has_waited = matches!(run.steps.get(step), Some(Step::Wait { .. }));
            run.finish(state, step + usize::from(has_waited)).await;
        });
    }
    Ok(())
}

impl Run {
    /// Does the steps from this one on.
    async fn finish(self, state: AppState, first: usize) {
        let mut errors = self.errors.clone();
        for (index, step) in self.steps.iter().enumerate().skip(first) {
            match self.enter(&state, index, step, errors.as_deref()).await {
                Ok(true) => {}
                // It was changed or removed in the meantime.
                Ok(false) => return,
                Err(error) => {
                    tracing::error!(%error, id = self.id, "couldn't go on with a schedule");
                    return self
                        .end(&state, Some(ApiError::from(error).to_string()))
                        .await;
                }
            }
            let Err(error) = self.take(&state, step).await else {
                continue;
            };
            tracing::warn!(error, id = self.id, step = index, "a schedule failed");
            let error = match self.steps.len() {
                1 => error,
                _ => format!("Step {}: {error}", index + 1),
            };
            errors = Some(match errors {
                Some(before) => format!("{before} {error}"),
                None => error,
            });
            if !self.keep_going {
                break;
            }
        }
        self.end(&state, errors).await;
    }

    /// Saves which step it's at. Returns whether it should still go on.
    async fn enter(
        &self,
        state: &AppState,
        index: usize,
        step: &Step,
        errors: Option<&str>,
    ) -> Result<bool, sqlx::Error> {
        let seconds = match step {
            Step::Wait { seconds } => f64::from(*seconds),
            _ => 0.0,
        };
        let saved = sqlx::query(
            "UPDATE schedules
             SET step = $3, step_at = now() + make_interval(secs => $4), last_error = $5
             WHERE id = $1 AND last_run_at = to_timestamp($2) AND step IS NOT NULL",
        )
        .bind(self.id)
        .bind(self.began)
        .bind(i32::try_from(index).unwrap_or(i32::MAX))
        .bind(seconds)
        .bind(errors)
        .execute(&state.db)
        .await?;
        Ok(saved.rows_affected() == 1)
    }

    async fn end(&self, state: &AppState, errors: Option<String>) {
        let saved = sqlx::query(
            "UPDATE schedules SET step = NULL, step_at = NULL, last_error = $3
             WHERE id = $1 AND last_run_at = to_timestamp($2) AND step IS NOT NULL",
        )
        .bind(self.id)
        .bind(self.began)
        .bind(errors)
        .execute(&state.db)
        .await;
        if let Err(error) = saved {
            tracing::error!(%error, "couldn't save how a schedule went");
        }
    }

    /// Does one step, and returns when it's done.
    async fn take(&self, state: &AppState, step: &Step) -> Result<(), String> {
        let id = self.service_id;
        match step {
            Step::Wait { seconds } => {
                tokio::time::sleep(Duration::from_secs((*seconds).into())).await;
                return Ok(());
            }
            // Commands can go in between other things.
            Step::Command { .. } => {}
            // Such as a backup that someone just began.
            _ => state.runtime.wait_until_free(id).await,
        }
        do_now(state, id, step)
            .await
            .map_err(|error| error.to_string())?;
        if let Step::Start | Step::Restart = step {
            state.runtime.wait_until_free(id).await;
            if let Some(reason) = state.runtime.failure(id) {
                return Err(reason);
            }
        }
        Ok(())
    }
}

/// Some of these go on in the background.
async fn do_now(state: &AppState, id: i64, step: &Step) -> Result<(), ApiError> {
    let (service, log) = (Path(id), Log::panel(state).on(id));
    let state = State(state.clone());
    match step {
        Step::Start => services::start(state, log, service).await.map(drop),
        Step::Backup => backups::run_scheduled(&state, id, log).await,
        Step::Stop => services::stop(state, log, service).await.map(drop),
        Step::Restart => {
            // Someone may have stopped it on purpose.
            if !services::is_up(&state, id).await? {
                return Err(ApiError::Conflict("It wasn't running."));
            }
            services::restart(state, log, service).await.map(drop)
        }
        Step::Command { command } => {
            let command = Json(services::Command::new(command.clone()));
            let sent = services::command(state, log, service, command).await;
            sent.map(drop)
        }
        Step::Wait { .. } => Ok(()),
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
