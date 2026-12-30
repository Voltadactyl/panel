use std::{
    collections::HashMap,
    sync::Mutex,
    time::{Duration, Instant},
};

use axum::{
    Json,
    extract::{
        Path, State,
        ws::{Message, WebSocket, WebSocketUpgrade},
    },
    response::Response,
};
use bollard::{
    Docker,
    exec::{StartExecOptions, StartExecResults},
    models::ExecConfig,
    query_parameters::ResizeExecOptionsBuilder,
};
use futures_util::{
    SinkExt, StreamExt,
    stream::{self, SplitSink},
};
use serde::{Deserialize, Serialize};
use tokio::{io::AsyncWriteExt, time};

use crate::{
    AppState,
    activity::Log,
    auth::{Token, random_hex, token_hash},
    docker,
    error::ApiError,
    members,
    nodes::Host,
    services,
    wings::{Wings, next_event},
};

/// Lets the browser open one terminal without ever holding the session token.
struct Ticket {
    service_id: i64,
    session: Vec<u8>,
    expires: Instant,
}

impl Ticket {
    /// Whether the session it was made for still has access.
    async fn is_valid(&self, state: &AppState) -> bool {
        members::session_may(&state.db, &self.session, self.service_id, "console").await
    }
}

#[derive(Default)]
pub struct Tickets(Mutex<HashMap<String, Ticket>>);

impl Tickets {
    fn issue(&self, service_id: i64, session: Vec<u8>) -> Result<String, ApiError> {
        let key = random_hex(32)?;
        let now = Instant::now();
        let ticket = Ticket {
            service_id,
            session,
            expires: now + Duration::from_secs(30),
        };
        let mut tickets = self.0.lock().map_err(ApiError::internal)?;
        tickets.retain(|_, ticket| ticket.expires > now);
        tickets.insert(key.clone(), ticket);
        Ok(key)
    }

    /// Each ticket only works once.
    fn redeem(&self, key: &str) -> Option<Ticket> {
        let ticket = self.0.lock().ok()?.remove(key)?;
        (ticket.expires > Instant::now()).then_some(ticket)
    }
}

#[derive(Serialize)]
pub struct NewTicket {
    ticket: String,
}

pub async fn ticket(
    State(state): State<AppState>,
    log: Log,
    Path(id): Path<i64>,
    Token(token): Token,
) -> Result<Json<NewTicket>, ApiError> {
    let name = services::name(&state, id).await?;
    let ticket = state.tickets.issue(id, token_hash(&token))?;
    log.write("Opened the terminal of", &name).await;
    Ok(Json(NewTicket { ticket }))
}

#[derive(Deserialize)]
struct Size {
    cols: u16,
    rows: u16,
}

/// The first message a browser sends.
#[derive(Deserialize)]
struct Hello {
    ticket: String,
    /// One of the containers of a Compose file, instead of the main one.
    part: Option<String>,
    /// The size of the terminal, or nothing to only follow the output of the service itself.
    #[serde(flatten)]
    size: Option<Size>,
}

/// After the hello, binary messages are the terminal's input and output, and text messages
/// from the browser are its new size.
pub async fn open(State(state): State<AppState>, upgrade: WebSocketUpgrade) -> Response {
    upgrade
        .max_message_size(1 << 20)
        .on_upgrade(move |socket| async move {
            if let Err(reason) = run(&state, socket).await {
                tracing::warn!(reason, "terminal closed");
            }
        })
}

async fn run(state: &AppState, mut socket: WebSocket) -> Result<(), String> {
    let hello = time::timeout(Duration::from_secs(10), socket.recv()).await;
    let Ok(Some(Ok(Message::Text(hello)))) = hello else {
        return Err("no hello".into());
    };
    let hello: Hello = serde_json::from_str(&hello).map_err(|error| error.to_string())?;
    let ticket = state.tickets.redeem(&hello.ticket).ok_or("bad ticket")?;
    let (host, mut container) = services::locate(state, ticket.service_id)
        .await
        .map_err(|_| "the service can't be reached")?;
    let docker = match &host {
        Host::Docker(docker) => docker,
        Host::Wings(wings) => {
            follow_wings(state, wings, &container, &ticket, socket).await;
            return Ok(());
        }
    };
    if let Some(name) = hello.part {
        // Only looks at containers that belong to this service.
        let parts = docker::parts(docker, &container)
            .await
            .map_err(|error| docker::explain(&error))?;
        let part = parts.into_iter().find(|part| part.name == name);
        container = part.ok_or("no such container")?.container;
    }
    let Some(size) = hello.size else {
        return follow(state, docker, &container, &ticket, socket).await;
    };

    // Marks the shell and everything started from it, to find them again afterwards.
    let mark = format!(
        "VOLTADACTYL_TERMINAL={}",
        random_hex(8).map_err(|_| "no randomness")?
    );
    let result = attach(state, docker, &container, &mark, &ticket, size, socket).await;
    hang_up(docker, &container, &mark).await;
    result
}

/// Shows what a service writes, also after it stops and starts again.
async fn follow(
    state: &AppState,
    docker: &Docker,
    container: &str,
    ticket: &Ticket,
    socket: WebSocket,
) -> Result<(), String> {
    let (mut to_browser, mut from_browser) = socket.split();
    let show = async {
        let mut check = time::interval(Duration::from_secs(15));
        let mut shown = None;
        let mut output = stream::empty().boxed();
        let mut is_open = false;
        loop {
            let message = tokio::select! {
                chunk = output.next(), if is_open => match chunk {
                    Some(Ok(chunk)) => Message::Binary(chunk),
                    _ => {
                        is_open = false;
                        continue;
                    }
                },
                () = time::sleep(Duration::from_secs(1)), if !is_open => {
                    let Ok(Some((started, runs))) = docker::last_start(docker, container).await else {
                        continue;
                    };
                    // The first time also shows the last lines of a service that's stopped.
                    if shown.is_none() || (runs && shown != Some(started)) {
                        let since = shown.map(|_| started);
                        output = docker::follow(docker, container, since).boxed();
                        shown = Some(started);
                        is_open = true;
                    }
                    continue;
                }
                // Also keeps proxies from closing a quiet connection.
                _ = check.tick() => {
                    if !ticket.is_valid(state).await {
                        say(&mut to_browser, "You no longer have access.").await;
                        break;
                    }
                    Message::Ping(Default::default())
                }
            };
            if to_browser.send(message).await.is_err() {
                break;
            }
        }
        let _ = to_browser.close().await;
    };
    let wait_for_close = async {
        while let Some(Ok(message)) = from_browser.next().await {
            if matches!(message, Message::Close(_)) {
                break;
            }
        }
    };
    tokio::select! {
        () = show => {}
        () = wait_for_close => {}
    }
    Ok(())
}

/// Like [`follow`], for a server on Wings. That also shows what Wings itself says.
async fn follow_wings(
    state: &AppState,
    wings: &Wings,
    server: &str,
    ticket: &Ticket,
    socket: WebSocket,
) {
    let (mut to_browser, mut from_browser) = socket.split();
    let show = async {
        let mut check = time::interval(Duration::from_secs(15));
        let mut console = None;
        let mut has_shown = false;
        loop {
            let message = tokio::select! {
                event = next_event(&mut console), if console.is_some() => {
                    let Some(event) = event else {
                        console = None;
                        continue;
                    };
                    let text = match event.name.as_str() {
                        "console output" | "install output" | "daemon message" | "daemon error" => {
                            event.args.iter().map(|line| format!("{}\r\n", line.trim_end())).collect()
                        }
                        _ => String::new(),
                    };
                    if text.is_empty() {
                        continue;
                    }
                    Message::Binary(text.into_bytes().into())
                }
                () = time::sleep(Duration::from_secs(1)), if console.is_none() => {
                    // Fails until it's installed, for example.
                    let Ok(mut opened) = wings.console(server).await else { continue };
                    // The last lines from before, but only the first time.
                    if has_shown || opened.say("send logs", &[]).await.is_ok() {
                        has_shown = true;
                        console = Some(opened);
                    }
                    continue;
                }
                // Also keeps proxies from closing a quiet connection.
                _ = check.tick() => {
                    if !ticket.is_valid(state).await {
                        say(&mut to_browser, "You no longer have access.").await;
                        break;
                    }
                    Message::Ping(Default::default())
                }
            };
            if to_browser.send(message).await.is_err() {
                break;
            }
        }
        let _ = to_browser.close().await;
    };
    let wait_for_close = async {
        while let Some(Ok(message)) = from_browser.next().await {
            if matches!(message, Message::Close(_)) {
                break;
            }
        }
    };
    tokio::select! {
        () = show => {}
        () = wait_for_close => {}
    }
}

async fn attach(
    state: &AppState,
    docker: &Docker,
    container: &str,
    mark: &str,
    ticket: &Ticket,
    size: Size,
    socket: WebSocket,
) -> Result<(), String> {
    let (mut to_browser, mut from_browser) = socket.split();
    let shell = "if command -v bash >/dev/null 2>&1; then exec bash; else exec sh; fi";
    let config = ExecConfig {
        attach_stdin: Some(true),
        attach_stdout: Some(true),
        attach_stderr: Some(true),
        tty: Some(true),
        console_size: Some(vec![size.rows.into(), size.cols.into()]),
        env: Some(vec!["TERM=xterm-256color".into(), mark.into()]),
        cmd: Some(["/bin/sh", "-c", shell].map(String::from).into()),
        ..Default::default()
    };
    let started = async {
        let id = docker.create_exec(container, config).await?.id;
        let options = StartExecOptions {
            tty: true,
            ..Default::default()
        };
        Ok((id.clone(), docker.start_exec(&id, Some(options)).await?))
    };
    let (exec, mut output, mut input) = match started.await {
        Ok((id, StartExecResults::Attached { output, input })) => (id, output, input),
        Ok(_) => return Err("the shell started without a terminal".into()),
        Err(error) => {
            let message = docker::explain(&error);
            say(&mut to_browser, &message).await;
            return Err(message);
        }
    };

    let show_output = async {
        let mut check = time::interval(Duration::from_secs(15));
        loop {
            let message = tokio::select! {
                chunk = output.next() => match chunk {
                    Some(Ok(chunk)) => Message::Binary(chunk.into_bytes()),
                    _ => break,
                },
                // Also keeps proxies from closing a quiet connection.
                _ = check.tick() => {
                    if !ticket.is_valid(state).await {
                        say(&mut to_browser, "You no longer have access.").await;
                        break;
                    }
                    Message::Ping(Default::default())
                }
            };
            if to_browser.send(message).await.is_err() {
                break;
            }
        }
        let _ = to_browser.close().await;
    };
    let send_input = async {
        while let Some(Ok(message)) = from_browser.next().await {
            match message {
                Message::Binary(bytes) => {
                    if input.write_all(&bytes).await.is_err() || input.flush().await.is_err() {
                        break;
                    }
                }
                Message::Text(text) => {
                    if let Ok(Size { cols, rows }) = serde_json::from_str(&text) {
                        let options = ResizeExecOptionsBuilder::new()
                            .w(cols.into())
                            .h(rows.into())
                            .build();
                        let _ = docker.resize_exec(&exec, options).await;
                    }
                }
                Message::Close(_) => break,
                _ => {}
            }
        }
    };
    tokio::select! {
        () = show_output => {}
        () = send_input => {}
    }
    Ok(())
}

async fn say(to_browser: &mut SplitSink<WebSocket, Message>, text: &str) {
    let text = format!("\r\n{text}\r\n");
    let _ = to_browser
        .send(Message::Binary(text.into_bytes().into()))
        .await;
}

/// Docker leaves a shell running when its terminal disconnects, so this ends it.
async fn hang_up(docker: &Docker, container: &str, mark: &str) {
    let script = format!(
        "for p in /proc/[0-9]*; do grep -qs {mark} $p/environ && kill -HUP ${{p#/proc/}}; done"
    );
    let config = ExecConfig {
        cmd: Some(["/bin/sh", "-c", &script].map(String::from).into()),
        ..Default::default()
    };
    if let Ok(exec) = docker.create_exec(container, config).await {
        let options = StartExecOptions {
            detach: true,
            ..Default::default()
        };
        let _ = docker.start_exec(&exec.id, Some(options)).await;
    }
}
