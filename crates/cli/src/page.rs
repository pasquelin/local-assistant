//! A service for one web page: a browser cannot start a program.
//! Each connection has its own program, with the same protocol as any application.
use std::{process::Stdio, sync::Arc, time::Duration};

use anyhow::{Context, bail};
use futures_util::{SinkExt, StreamExt};
use local_assistant_models::digest;
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
    process::Command,
    sync::Semaphore,
    time::timeout,
};
use tokio_tungstenite::{
    WebSocketStream, accept_hdr_async_with_config,
    tungstenite::{
        self, Message,
        handshake::server::{ErrorResponse, Request, Response},
        http::{HeaderValue, StatusCode, header},
        protocol::WebSocketConfig,
    },
};
use url::{Host, Url};

use crate::{config::Config, menu, online, terminal};

/// Name of the protocol. The token comes after it: a page can give no other header.
const PROTOCOL: &str = "local-assistant";
/// Several tabs, not a flood.
const MOST_LINKS: usize = 4;
const MOST_BYTES: usize = 16 * 1024 * 1024;
const WELCOME_TIME: Duration = Duration::from_secs(5);
/// For the action in progress, when the page closes.
const CLOSE_TIME: Duration = Duration::from_secs(3);

/// Who can come in.
struct Guard {
    /// Scheme, name and port of the page.
    origin: String,
    hosts: [String; 2],
    token: String,
}

/// An `http` page of another computer can be changed on its way.
fn origin(page: &Url) -> anyhow::Result<String> {
    let is_own = match page.host() {
        Some(Host::Domain(name)) => name == "localhost",
        Some(Host::Ipv4(address)) => address.is_loopback(),
        Some(Host::Ipv6(address)) => address.is_loopback(),
        None => false,
    };
    if page.scheme() != "https" && !(page.scheme() == "http" && is_own) {
        bail!("give the address of an https page, or of a page of this computer");
    }
    Ok(page.origin().ascii_serialization())
}

pub async fn serve(
    config: Config,
    page: &str,
    port: u16,
    options: Vec<String>,
) -> anyhow::Result<()> {
    let mut page = Url::parse(page).context("the address of the page is wrong")?;
    let origin = origin(&page)?;
    let is_chosen = online::is_chosen(&config);
    if is_chosen || (online::is_allowed(&config) && menu::is_possible()) {
        // The page cannot accept it: each request can cost money to the person.
        let own = origin.clone();
        let agreed = tokio::task::spawn_blocking(move || terminal::agreed(&config, &own)).await??;
        if is_chosen && !agreed {
            return Ok(());
        }
    }
    let listener = TcpListener::bind(("127.0.0.1", port)).await?;
    let port = listener.local_addr()?.port();
    let guard = Arc::new(Guard {
        origin,
        hosts: ["127.0.0.1", "localhost"].map(|host| format!("{host}:{port}")),
        token: uuid::Uuid::new_v4().to_string(),
    });
    // The part after `#` never leaves the browser.
    page.set_fragment(Some(&format!("{PROTOCOL}={port}.{}", guard.token)));
    println!("Open this link, and keep this window open:\n\n{page}\n\nCtrl+C stops the assistant.");
    let options: Arc<[String]> = options.into();
    let places = Arc::new(Semaphore::new(MOST_LINKS));
    loop {
        tokio::select! {
            link = listener.accept() => {
                let Ok((link, _)) = link else {
                    // Too many files open, for example: the next try can succeed.
                    tokio::time::sleep(Duration::from_millis(50)).await;
                    continue;
                };
                // Without a place, the link closes.
                let Ok(place) = places.clone().try_acquire_owned() else {
                    continue;
                };
                let (guard, options) = (guard.clone(), options.clone());
                tokio::spawn(async move {
                    if let Err(error) = talk(link, &guard, &options).await {
                        eprintln!("{error:#}");
                    }
                    drop(place);
                });
            }
            _ = tokio::signal::ctrl_c() => return Ok(()),
        }
    }
}

impl Guard {
    fn check(&self, request: &Request) -> Result<(), &'static str> {
        let own = |name| {
            request
                .headers()
                .get(name)
                .and_then(|own| own.to_str().ok())
        };
        // Another name for this computer: the trick of a page that is not in the list.
        if !own(header::HOST).is_some_and(|host| self.hosts.iter().any(|own| own == host)) {
            return Err("wrong host");
        }
        if own(header::ORIGIN) != Some(&self.origin) {
            return Err("this page is not allowed");
        }
        let given = own(header::SEC_WEBSOCKET_PROTOCOL).unwrap_or_default();
        let mut given = given.split(',').map(str::trim);
        // Compared by their digests: the time of the answer tells nothing of the token.
        let is_known = given.next() == Some(PROTOCOL)
            && given
                .next()
                .is_some_and(|token| digest(token) == digest(&self.token));
        if is_known { Ok(()) } else { Err("wrong token") }
    }
}

fn welcome(
    guard: &Guard,
    request: &Request,
    mut response: Response,
) -> Result<Response, ErrorResponse> {
    if let Err(reason) = guard.check(request) {
        let mut refused = ErrorResponse::new(Some(reason.into()));
        *refused.status_mut() = StatusCode::FORBIDDEN;
        return Err(refused);
    }
    let protocol = HeaderValue::from_static(PROTOCOL);
    response
        .headers_mut()
        .insert(header::SEC_WEBSOCKET_PROTOCOL, protocol);
    Ok(response)
}

async fn talk(link: TcpStream, guard: &Guard, options: &[String]) -> anyhow::Result<()> {
    let limits = WebSocketConfig::default()
        .max_message_size(Some(MOST_BYTES))
        .max_frame_size(Some(MOST_BYTES));
    let welcomed = accept_hdr_async_with_config(
        link,
        |request: &Request, response| welcome(guard, request, response),
        Some(limits),
    );
    let mut page = timeout(WELCOME_TIME, welcomed)
        .await?
        .context("a connection is refused")?;
    let mut program = Command::new(std::env::current_exe()?)
        .args(options)
        .args(["acp", "--page", &guard.origin])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()?;
    let (Some(input), Some(output)) = (program.stdin.take(), program.stdout.take()) else {
        bail!("the program has no input");
    };
    let done = exchange(&mut page, input, output).await;
    // Its input is closed: it ends by itself.
    let _ = timeout(CLOSE_TIME, program.wait()).await;
    let _ = page.close(None).await;
    done
}

/// One message on a line for the program, one message in a frame for the page.
async fn exchange(
    page: &mut WebSocketStream<TcpStream>,
    mut input: tokio::process::ChildStdin,
    output: tokio::process::ChildStdout,
) -> anyhow::Result<()> {
    let mut lines = BufReader::new(output).lines();
    loop {
        tokio::select! {
            message = page.next() => match message {
                Some(Ok(Message::Text(text))) => {
                    // In JSON, an end of line is only a space.
                    let line = text.replace(['\n', '\r'], " ") + "\n";
                    input.write_all(line.as_bytes()).await?;
                }
                Some(Err(tungstenite::Error::Capacity(error))) => {
                    return Err(error).context("the page sent too much at once");
                }
                // A tab that closes often says nothing.
                Some(Ok(Message::Close(_)) | Err(_)) | None => return Ok(()),
                Some(Ok(_)) => {}
            },
            line = lines.next_line() => match line? {
                Some(line) => page.send(Message::text(line)).await?,
                None => return Ok(()),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_safe_page_is_served() {
        let own = |page: &str| origin(&Url::parse(page).unwrap()).ok();
        assert_eq!(own("https://a.test/b?c").as_deref(), Some("https://a.test"));
        assert_eq!(
            own("http://localhost:8080/").as_deref(),
            Some("http://localhost:8080")
        );
        assert!(own("http://127.0.0.1:1").is_some() && own("http://[::1]:1").is_some());
        for wrong in [
            "http://a.test",
            "http://localhost.a.test",
            "file:///a",
            "data:,a",
        ] {
            assert_eq!(own(wrong), None, "{wrong}");
        }
    }
}
