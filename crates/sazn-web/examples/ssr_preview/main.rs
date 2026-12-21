//! SSR preview harness for the browser end-to-end tests.
//!
//! This example is HARNESS GLUE, not product code: no production server
//! parses the `?lang=`, `?theme=`, `?servings=` or `?q=` query parameters.
//! The UI links advertise them (the locale and theme switchers, the servings
//! stepper and the library search form), so this std-only server implements
//! that contract over static fixtures. A real browser can then exercise the
//! real server-rendered screens without a database, OIDC or the secret
//! crates.
//!
//! Routes:
//!
//! - `/` -> library (`?q=` filters, `?state=` selects a UI state)
//! - `/recipe/{id}` -> recipe detail (`?servings=`)
//! - `/recipe/{id}/review` -> review screen
//! - `/recipe/{id}/cook` -> Cook Mode
//! - `/plans` -> plans screen
//! - `/style/tokens.css`, `/style/app.css` -> the real stylesheets
//!
//! Every route accepts `?lang=` and `?theme=`. `?state=` and `?eligible=0`
//! are harness-only extras: they expose screen states and the "cannot
//! review" server gate that no link reaches on its own.
//!
//! Run with `cargo run -p sazn-web --example ssr_preview -- --port 4173`;
//! the port defaults to 4173.

#[cfg(not(feature = "ssr"))]
compile_error!("ssr_preview needs the default `ssr` feature of sazn-web");

mod fixtures;

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};

use sazn_web::app::PageData;
use sazn_web::i18n::Locale;
use sazn_web::ssr::render_page;
use sazn_web::state::ScreenState;
use sazn_web::theme::Theme;

/// Port used when `--port` is absent.
const DEFAULT_PORT: u16 = 4173;
/// Servings shown when `?servings=` is absent or invalid.
const DEFAULT_SERVINGS: u32 = 4;
/// Upper bound of the servings stepper.
const MAX_SERVINGS: u32 = 24;
/// The real design tokens, served as-is.
const TOKENS_CSS: &str = include_str!("../../style/tokens.css");
/// The real app styles, served as-is.
const APP_CSS: &str = include_str!("../../style/app.css");

fn main() -> std::io::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let port = parse_port(&args);
    let listener = TcpListener::bind(("127.0.0.1", port))?;
    let mut output = std::io::stdout();
    writeln!(output, "ssr_preview: listening on http://127.0.0.1:{port}")?;
    for connection in listener.incoming() {
        let Ok(stream) = connection else {
            continue;
        };
        // One thread per connection: a browser preconnect that never sends a
        // request must not block everyone else. The handle detaches.
        let _handle = std::thread::spawn(move || serve(stream));
    }
    Ok(())
}

/// Port from `--port <n>`, falling back to [`DEFAULT_PORT`].
fn parse_port(args: &[String]) -> u16 {
    let mut index = 0_usize;
    while let Some(argument) = args.get(index) {
        index += 1;
        if argument != "--port" {
            continue;
        }
        let Some(value) = args.get(index) else {
            break;
        };
        if let Ok(port) = value.parse() {
            return port;
        }
    }
    DEFAULT_PORT
}

/// Reads one request, writes one response and closes the connection.
fn serve(mut stream: TcpStream) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut request_line = String::new();
    if reader.read_line(&mut request_line)? == 0 {
        return Ok(());
    }
    loop {
        let mut header = String::new();
        if reader.read_line(&mut header)? == 0 || header.trim_end().is_empty() {
            break;
        }
    }
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or_default();
    let target = parts.next().unwrap_or("/");
    let include_body = match method {
        "GET" => true,
        "HEAD" => false,
        _ => return write_response(&mut stream, &Response::method_not_allowed(), false),
    };
    write_response(&mut stream, &route(target), include_body)
}

/// One HTTP response.
struct Response {
    status: &'static str,
    content_type: &'static str,
    body: String,
}

impl Response {
    /// 200 with a body.
    fn ok(content_type: &'static str, body: String) -> Self {
        Self {
            status: "200 OK",
            content_type,
            body,
        }
    }

    /// 200 with a fully rendered HTML document.
    fn page(page: PageData, state: ScreenState, locale: Locale, theme: Theme) -> Self {
        Self::ok(
            "text/html; charset=utf-8",
            render_page(page, state, locale, theme),
        )
    }

    /// 204: the browser's automatic favicon request gets no content.
    fn no_content() -> Self {
        Self {
            status: "204 No Content",
            content_type: "",
            body: String::new(),
        }
    }

    /// 404 for every unknown path.
    fn not_found() -> Self {
        Self {
            status: "404 Not Found",
            content_type: "text/plain; charset=utf-8",
            body: "not found".to_string(),
        }
    }

    /// 405 for methods other than GET and HEAD.
    fn method_not_allowed() -> Self {
        Self {
            status: "405 Method Not Allowed",
            content_type: "text/plain; charset=utf-8",
            body: "method not allowed".to_string(),
        }
    }
}

/// Writes the status line, headers and, unless `include_body` is false, the body.
fn write_response(
    stream: &mut TcpStream,
    response: &Response,
    include_body: bool,
) -> std::io::Result<()> {
    let status = response.status;
    write!(stream, "HTTP/1.1 {status}\r\n")?;
    if !response.content_type.is_empty() {
        let content_type = response.content_type;
        let length = response.body.len();
        write!(
            stream,
            "Content-Type: {content_type}\r\nContent-Length: {length}\r\n"
        )?;
    }
    stream.write_all(b"Cache-Control: no-store\r\nConnection: close\r\n\r\n")?;
    if include_body {
        stream.write_all(response.body.as_bytes())?;
    }
    stream.flush()
}

/// Routes one request target (`/path?query`) to a response.
fn route(target: &str) -> Response {
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let params = Params::parse(query);
    let locale = params.get("lang").map_or(Locale::Es, Locale::from_code);
    let theme = params.get("theme").map_or(Theme::Light, Theme::from_attr);
    match path {
        "/style/tokens.css" => Response::ok("text/css; charset=utf-8", TOKENS_CSS.to_string()),
        "/style/app.css" => Response::ok("text/css; charset=utf-8", APP_CSS.to_string()),
        "/favicon.ico" => Response::no_content(),
        "/" => Response::page(
            fixtures::library_page(params.get("q").unwrap_or_default()),
            params.state(),
            locale,
            theme,
        ),
        "/plans" => Response::page(PageData::Plans, ScreenState::Content, locale, theme),
        _ => route_recipe(path, &params, locale, theme),
    }
}

/// Routes `/recipe/{id}`, `/recipe/{id}/review` and `/recipe/{id}/cook`.
fn route_recipe(path: &str, params: &Params, locale: Locale, theme: Theme) -> Response {
    let Some(rest) = path.strip_prefix("/recipe/") else {
        return Response::not_found();
    };
    let mut segments = rest.split('/');
    let id_text = segments.next().unwrap_or_default();
    let section = segments.next();
    if segments.next().is_some() {
        return Response::not_found();
    }
    let Ok(id) = id_text.parse::<u64>() else {
        return Response::not_found();
    };
    let eligible = params.get("eligible") != Some("0");
    let state = params.state();
    match section {
        None => {
            let page = PageData::Detail {
                detail: Some(fixtures::detail(id, eligible)),
                servings: params.servings(),
            };
            Response::page(page, state, locale, theme)
        }
        Some("review") => Response::page(fixtures::review_page(id, eligible), state, locale, theme),
        Some("cook") => Response::page(fixtures::cook_page(id), state, locale, theme),
        Some(_) => Response::not_found(),
    }
}

/// Parsed query parameters, first value wins.
struct Params(Vec<(String, String)>);

impl Params {
    /// Parses an `a=1&b=2` query string, percent-decoding keys and values.
    fn parse(query: &str) -> Self {
        let pairs = query
            .split('&')
            .filter(|pair| !pair.is_empty())
            .map(|pair| {
                let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
                (percent_decode(key), percent_decode(value))
            })
            .collect();
        Self(pairs)
    }

    /// First value of `key`.
    fn get(&self, key: &str) -> Option<&str> {
        self.0
            .iter()
            .find(|(candidate, _)| candidate == key)
            .map(|(_, value)| value.as_str())
    }

    /// `?servings=`, clamped to the stepper bounds.
    fn servings(&self) -> u32 {
        self.get("servings")
            .and_then(|value| value.parse::<u32>().ok())
            .map_or(DEFAULT_SERVINGS, |servings| servings.clamp(1, MAX_SERVINGS))
    }

    /// `?state=` selects one of the six UI states; content by default.
    fn state(&self) -> ScreenState {
        match self.get("state") {
            Some("loading") => ScreenState::Loading,
            Some("empty") => ScreenState::Empty,
            Some("error") => ScreenState::Error,
            Some("offline") => ScreenState::Offline,
            Some("restricted") => ScreenState::Restricted {
                reset_hint: Some("en 2 horas".to_string()),
            },
            _ => ScreenState::Content,
        }
    }
}

/// Decodes `%XX` escapes and `+` as a space; malformed escapes stay literal.
fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0_usize;
    while let Some(&byte) = bytes.get(index) {
        match byte {
            b'+' => {
                decoded.push(b' ');
                index += 1;
            }
            b'%' => {
                let hex = bytes
                    .get(index + 1..index + 3)
                    .and_then(|hex| std::str::from_utf8(hex).ok())
                    .and_then(|hex| u8::from_str_radix(hex, 16).ok());
                let Some(value) = hex else {
                    decoded.push(b'%');
                    index += 1;
                    continue;
                };
                decoded.push(value);
                index += 3;
            }
            other => {
                decoded.push(other);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&decoded).into_owned()
}
