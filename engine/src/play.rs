use crate::evolution_run::RunningWorld;
use anyhow::{Context, Result, anyhow, ensure};
use endless_evolution::{
    body::{self, Scenario},
    challenge::{Action, Challenge, TURNS},
    commons,
    store::{LabChapter, Store},
    workshop,
    world::State,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    borrow::Cow,
    fs,
    io::ErrorKind,
    net::TcpListener,
    path::{Path, PathBuf},
};
use tiny_http::{Header, Method, Request, Response, Server};

const EVOLUTION_INDEX: &str = include_str!("../web/evolution.html");
const EVOLUTION_STYLE: &str = include_str!("../web/evolution.css");
const EVOLUTION_SCRIPT: &str = include_str!("../web/evolution.js");
const OBSERVATORY_SCRIPT: &str = include_str!("../web/observatory.js");
const NETWORK_SCRIPT: &str = include_str!("../web/network.js");
const NOVEL_INDEX: &str = include_str!("../web/novel.html");
const NOVEL_STYLE: &str = include_str!("../web/novel.css");
const NOVEL_SCRIPT: &str = include_str!("../web/novel.js");
const NOVEL_PROLOGUE: &str = include_str!("../web/novel-prologue.txt");
const EARTH_TEXTURE: &[u8] = include_bytes!("../web/earth-blue-marble.jpg");
const INDEX: &str = include_str!("../web/index.html");
const STYLE: &str = include_str!("../web/style.css");
const SCRIPT: &str = include_str!("../web/app.js");
const BODY_INDEX: &str = include_str!("../web/body.html");
const BODY_STYLE: &str = include_str!("../web/body.css");
const BODY_SCRIPT: &str = include_str!("../web/body.js");
const LAB_INDEX: &str = include_str!("../web/lab.html");
const LAB_STYLE: &str = include_str!("../web/lab.css");
const LAB_SCRIPT: &str = include_str!("../web/lab.js");
const COMMONS_INDEX: &str = include_str!("../web/commons.html");
const COMMONS_STYLE: &str = include_str!("../web/commons.css");
const COMMONS_SCRIPT: &str = include_str!("../web/commons.js");
const WORKSHOP_INDEX: &str = include_str!("../web/workshop.html");
const WORKSHOP_STYLE: &str = include_str!("../web/workshop.css");
const WORKSHOP_SCRIPT: &str = include_str!("../web/workshop.js");

pub fn serve(directory: &Path, port: u16) -> Result<()> {
    run(directory, listen(port, false)?, |_| {})
}

pub fn launch(directory: &Path, ready: impl FnOnce(&str)) -> Result<()> {
    run(directory, listen(7878, true)?, ready)
}

fn listen(port: u16, fallback: bool) -> Result<TcpListener> {
    match TcpListener::bind(("127.0.0.1", port)) {
        Ok(listener) => Ok(listener),
        Err(error) if fallback && error.kind() == ErrorKind::AddrInUse => {
            TcpListener::bind(("127.0.0.1", 0)).context("无法选择空闲的本机端口")
        }
        Err(error) => Err(error).with_context(|| format!("无法监听本机端口 {port}")),
    }
}

fn run(directory: &Path, listener: TcpListener, ready: impl FnOnce(&str)) -> Result<()> {
    let address = listener.local_addr()?.to_string();
    let server = Server::from_listener(listener, None).map_err(|e| anyhow!("{e}"))?;
    let mut session = Session::open(directory, Chapter::Bay)?;
    let mut body = Session::open(directory, Chapter::Body)?;
    let mut commons = Session::open(directory, Chapter::Commons)?;
    let mut workshop = Session::open(directory, Chapter::Workshop)?;
    let evolution = RunningWorld::open(directory)?;
    let url = format!("http://{address}/");
    println!("无尽演化 · 打开 {url}");
    println!("存档目录 {}", directory.display());
    println!("游玩时请保持此窗口开启。");
    ready(&url);
    for mut request in server.incoming_requests() {
        let selected = if request.url().starts_with("/api/workshop/") {
            &mut workshop
        } else if request.url().starts_with("/api/commons/") {
            &mut commons
        } else if request.url().starts_with("/api/body/")
            || (request.url().starts_with("/api/lab") && !request.url().starts_with("/api/lab/bay"))
        {
            &mut body
        } else {
            &mut session
        };
        let texture = request.method() == &Method::Get
            && request.url() == "/earth-blue-marble.jpg"
            && matches_host(&request, &address);
        let (status, mime, body) = if texture {
            (200, "image/jpeg", Cow::Borrowed(EARTH_TEXTURE))
        } else {
            let (status, mime, body) = selected.handle(&mut request, &address, &evolution);
            (status, mime, Cow::Owned(body.into_bytes()))
        };
        let mut response = Response::from_data(body.into_owned()).with_status_code(status);
        for (name, value) in [
            ("Content-Type", mime),
            (
                "Cache-Control",
                if texture {
                    "public, max-age=86400"
                } else {
                    "no-store"
                },
            ),
            ("X-Content-Type-Options", "nosniff"),
            (
                "Content-Security-Policy",
                "default-src 'self'; base-uri 'none'; frame-ancestors 'none'; form-action 'none'",
            ),
        ] {
            response.add_header(Header::from_bytes(name, value).unwrap());
        }
        let _ = request.respond(response);
    }
    Ok(())
}

fn matches_host(request: &Request, address: &str) -> bool {
    request
        .headers()
        .iter()
        .find(|h| h.field.equiv("Host"))
        .is_some_and(|h| {
            let host = h.value.as_str();
            host == address || host == address.replace("127.0.0.1", "localhost")
        })
}

struct Session {
    directory: PathBuf,
    id: u64,
    chapter: Chapter,
}

#[derive(Clone, Copy)]
enum Chapter {
    Bay,
    Body,
    Commons,
    Workshop,
}

impl Chapter {
    fn prefix(self) -> &'static str {
        match self {
            Self::Bay => "bay-",
            Self::Body => "body-",
            Self::Commons => "commons-",
            Self::Workshop => "workshop-",
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Choice<A> {
    id: u64,
    expected: String,
    action: A,
}

impl Session {
    fn open(directory: &Path, chapter: Chapter) -> Result<Self> {
        fs::create_dir_all(directory)?;
        let mut latest = 0;
        for entry in fs::read_dir(directory)? {
            let entry = entry?;
            if !entry.file_type()?.is_file() {
                continue;
            }
            let name = entry.file_name();
            if let Some(number) = name
                .to_str()
                .and_then(|s| s.strip_prefix(chapter.prefix()))
                .and_then(|s| s.strip_suffix(".db"))
                .and_then(|s| s.parse::<u64>().ok())
            {
                if name == format!("{}{number}.db", chapter.prefix()).as_str() {
                    latest = latest.max(number);
                }
            }
        }
        let mut session = Self {
            directory: directory.into(),
            id: latest,
            chapter,
        };
        if latest == 0 && matches!(chapter, Chapter::Bay) {
            session.new_run()?;
        }
        Ok(session)
    }

    fn path(&self, id: u64) -> PathBuf {
        self.directory
            .join(format!("{}{id}.db", self.chapter.prefix()))
    }

    fn new_run(&mut self) -> Result<()> {
        let next = self.id.checked_add(1).context("save number exhausted")?;
        match self.chapter {
            Chapter::Bay => Store::create_challenge(&self.path(next))?,
            Chapter::Body => Store::create_body(&self.path(next))?,
            Chapter::Commons => Store::create_commons(&self.path(next))?,
            Chapter::Workshop => Store::create_workshop(&self.path(next))?,
        };
        self.id = next;
        Ok(())
    }

    fn summary(&self, store: &Store) -> Result<Value> {
        let state = store.current()?;
        let history = (1..=state.revision())
            .map(|turn| store.event(turn))
            .collect::<Result<Vec<_>>>()?;
        let mut result = json!({"id":self.id,"expected":state.digest(),"history":history});
        match self.chapter {
            Chapter::Bay => {
                let challenge = challenge(&state)?;
                result["state"] = json!(challenge);
                result["goals"] = json!(challenge.goals());
                result["outcome"] = json!(challenge.outcome());
                result["limit"] = json!(TURNS);
            }
            Chapter::Body => {
                let chapter = body_chapter(&state)?;
                result["state"] = json!(chapter);
                result["goals"] = json!(chapter.goals());
                result["outcome"] = json!(chapter.outcome());
                result["limit"] = json!(body::TURNS);
                result["unavailable"] = json!({
                    "shelter":disabled(chapter,body::Action::Shelter),
                    "repair":disabled(chapter,body::Action::Repair),
                    "release":disabled(chapter,body::Action::Release)
                });
            }
            Chapter::Commons => {
                let chapter = commons_chapter(&state)?;
                result["state"] = json!(chapter);
                result["goals"] = json!(chapter.goals());
                result["outcome"] = json!(chapter.outcome());
                result["limit"] = json!(commons::DAYS);
            }
            Chapter::Workshop => {
                let chapter = workshop_chapter(&state)?;
                result["state"] = json!(chapter);
                result["goals"] = json!(chapter.goals());
                result["outcome"] = json!(chapter.outcome());
                result["limit"] = json!(workshop::LIMIT);
                result["available"] = json!(
                    workshop::Action::ALL
                        .into_iter()
                        .filter(|choice| chapter.preview(*choice).is_ok())
                        .collect::<Vec<_>>()
                );
            }
        }
        Ok(result)
    }

    fn handle(
        &mut self,
        r: &mut Request,
        address: &str,
        evolution: &RunningWorld,
    ) -> (u16, &'static str, String) {
        const JSON: &str = "application/json; charset=utf-8";
        let header = |name: &'static str| {
            r.headers()
                .iter()
                .find(|h| h.field.equiv(name))
                .map(|h| h.value.as_str())
        };
        if !matches_host(r, address) {
            return (403, JSON, json!({"error":"E_HOST"}).to_string());
        }
        if r.method() == &Method::Post {
            let origin = format!("http://{}", header("Host").unwrap());
            if header("Origin") != Some(origin.as_str())
                || header("Content-Type") != Some("application/json")
            {
                return (403, JSON, json!({"error":"E_ORIGIN"}).to_string());
            }
        }
        let path = r.url();
        if let Some(route) = path.strip_prefix("/api/novel") {
            let Some(novel) = evolution.novel.as_ref() else {
                return (503, JSON, json!({"error":"E_NOVEL_ARCHIVE"}).to_string());
            };
            let route = route.to_owned();
            let result = match (r.method(), route.as_str()) {
                (&Method::Get, "") => novel.index(None).map(Some),
                (&Method::Get, route) if route.starts_with("/before/") => route[8..]
                    .parse()
                    .map_err(anyhow::Error::from)
                    .and_then(|id| novel.index(Some(id)))
                    .map(Some),
                (&Method::Get, route) if route.starts_with("/chapter/") => route[9..]
                    .parse()
                    .map_err(anyhow::Error::from)
                    .and_then(|id| novel.chapter(id)),
                (&Method::Post, "/jobs") => {
                    novel_body(r).and_then(|body| novel.enqueue(body)).map(Some)
                }
                (&Method::Post, "/schedule") => novel_body(r)
                    .and_then(|body| novel.schedule(body))
                    .map(Some),
                _ => Ok(None),
            };
            return match result {
                Ok(Some(value)) => (200, JSON, value.to_string()),
                Ok(None) => (404, JSON, json!({"error":"E_NOT_FOUND"}).to_string()),
                Err(error) => (400, JSON, json!({"error":error.to_string()}).to_string()),
            };
        }
        if r.method() == &Method::Get {
            if let Some(site) = path.strip_prefix("/api/evolution/orbit/") {
                let site = if site == "earth" {
                    None
                } else {
                    let Ok(site) = site.parse::<usize>() else {
                        return (400, JSON, json!({"error":"E_SITE"}).to_string());
                    };
                    Some(site)
                };
                return match evolution.orbit_curve(site) {
                    Ok(Some(value)) => (200, JSON, value.to_string()),
                    Ok(None) => (404, JSON, json!({"error":"E_NOT_FOUND"}).to_string()),
                    Err(error) => (500, JSON, json!({"error":error.to_string()}).to_string()),
                };
            }
            if let Some(series) = path.strip_prefix("/api/evolution/series/") {
                if let Some((site, tick)) = series.split_once('/')
                    && let (Ok(site), Ok(tick)) = (site.parse::<usize>(), tick.parse::<u64>())
                {
                    return (200, JSON, evolution.series(site, tick).to_string());
                }
                return (400, JSON, json!({"error":"E_SERIES"}).to_string());
            }
        }
        if let Some(revision) = path.strip_prefix("/api/evolution/frame/")
            && r.method() == &Method::Get
        {
            let Ok(revision) = revision.parse::<u64>() else {
                return (400, JSON, json!({"error":"E_REVISION"}).to_string());
            };
            return match evolution.frame(revision) {
                Ok(Some(frame)) => (200, JSON, frame.to_string()),
                Ok(None) => (404, JSON, json!({"error":"E_NOT_FOUND"}).to_string()),
                Err(error) => (500, JSON, json!({"error":error.to_string()}).to_string()),
            };
        }
        if path == "/api/lab" || path.starts_with("/api/lab/") {
            let chapter = match self.chapter {
                Chapter::Bay => LabChapter::Bay,
                Chapter::Body => LabChapter::Body,
                Chapter::Commons | Chapter::Workshop => {
                    return (404, JSON, json!({"error":"E_NOT_FOUND"}).to_string());
                }
            };
            return match crate::lab::handle(&self.directory, chapter, self.id, r) {
                Some(Ok(value)) => (200, JSON, value.to_string()),
                Some(Err(error)) => (400, JSON, json!({"error":error.to_string()}).to_string()),
                None => (404, JSON, json!({"error":"E_NOT_FOUND"}).to_string()),
            };
        }
        let api = path
            .strip_prefix("/api/body/")
            .or_else(|| path.strip_prefix("/api/commons/"))
            .or_else(|| path.strip_prefix("/api/workshop/"))
            .or_else(|| path.strip_prefix("/api/"));
        match (r.method(), path, api) {
            (&Method::Get, "/" | "/evolution", _) => {
                return (200, "text/html; charset=utf-8", EVOLUTION_INDEX.into());
            }
            (&Method::Get, "/evolution.css", _) => {
                return (200, "text/css; charset=utf-8", EVOLUTION_STYLE.into());
            }
            (&Method::Get, "/evolution.js", _) => {
                return (
                    200,
                    "text/javascript; charset=utf-8",
                    EVOLUTION_SCRIPT.into(),
                );
            }
            (&Method::Get, "/observatory.js", _) => {
                return (
                    200,
                    "text/javascript; charset=utf-8",
                    OBSERVATORY_SCRIPT.into(),
                );
            }
            (&Method::Get, "/network.js", _) => {
                return (200, "text/javascript; charset=utf-8", NETWORK_SCRIPT.into());
            }
            (&Method::Get, "/novel", _) => {
                return (200, "text/html; charset=utf-8", NOVEL_INDEX.into());
            }
            (&Method::Get, "/novel.css", _) => {
                return (200, "text/css; charset=utf-8", NOVEL_STYLE.into());
            }
            (&Method::Get, "/novel.js", _) => {
                return (200, "text/javascript; charset=utf-8", NOVEL_SCRIPT.into());
            }
            (&Method::Get, "/novel-prologue.txt", _) => {
                return (200, "text/plain; charset=utf-8", NOVEL_PROLOGUE.into());
            }
            (&Method::Get, "/api/evolution", _) => {
                return match evolution.view() {
                    Ok(view) => (200, JSON, view.to_string()),
                    Err(error) => (500, JSON, json!({"error":error.to_string()}).to_string()),
                };
            }
            (&Method::Get, "/bay", _) => return (200, "text/html; charset=utf-8", INDEX.into()),
            (&Method::Get, "/body", _) => {
                return (200, "text/html; charset=utf-8", BODY_INDEX.into());
            }
            (&Method::Get, "/commons", _) => {
                return (200, "text/html; charset=utf-8", COMMONS_INDEX.into());
            }
            (&Method::Get, "/commons.css", _) => {
                return (200, "text/css; charset=utf-8", COMMONS_STYLE.into());
            }
            (&Method::Get, "/commons.js", _) => {
                return (200, "text/javascript; charset=utf-8", COMMONS_SCRIPT.into());
            }
            (&Method::Get, "/workshop", _) => {
                return (200, "text/html; charset=utf-8", WORKSHOP_INDEX.into());
            }
            (&Method::Get, "/workshop.css", _) => {
                return (200, "text/css; charset=utf-8", WORKSHOP_STYLE.into());
            }
            (&Method::Get, "/workshop.js", _) => {
                return (
                    200,
                    "text/javascript; charset=utf-8",
                    WORKSHOP_SCRIPT.into(),
                );
            }
            (&Method::Get, "/lab" | "/lab/bay", _) => {
                return (200, "text/html; charset=utf-8", LAB_INDEX.into());
            }
            (&Method::Get, "/lab.css", _) => {
                return (200, "text/css; charset=utf-8", LAB_STYLE.into());
            }
            (&Method::Get, "/lab.js", _) => {
                return (200, "text/javascript; charset=utf-8", LAB_SCRIPT.into());
            }
            (&Method::Get, "/style.css", _) => {
                return (200, "text/css; charset=utf-8", STYLE.into());
            }
            (&Method::Get, "/body.css", _) => {
                return (200, "text/css; charset=utf-8", BODY_STYLE.into());
            }
            (&Method::Get, "/body.js", _) => {
                return (200, "text/javascript; charset=utf-8", BODY_SCRIPT.into());
            }
            (&Method::Get, "/app.js", _) => {
                return (200, "text/javascript; charset=utf-8", SCRIPT.into());
            }
            (&Method::Get, _, Some("session" | "replay"))
            | (&Method::Post, _, Some("preview" | "turn" | "new")) => {}
            _ => return (404, JSON, json!({"error":"E_NOT_FOUND"}).to_string()),
        }
        let route = api.unwrap().to_owned();
        match self.api(r, &route) {
            Ok(value) => (200, JSON, value.to_string()),
            Err(error) => (400, JSON, json!({"error":error.to_string()}).to_string()),
        }
    }

    fn api(&mut self, r: &mut Request, route: &str) -> Result<Value> {
        if route == "new" || (route == "session" && self.id == 0) {
            self.new_run()?;
        }
        let mut store = Store::open(&self.path(self.id), route == "turn")?;
        match route {
            "session" | "new" => self.summary(&store),
            "replay" => Ok(json!({"verified":true,"hash":store.recover()?.digest()})),
            "preview" | "turn" => {
                let len = r.body_length().context("E_REQUEST_LENGTH")?;
                ensure!(len <= 512, "E_REQUEST_LENGTH");
                let mut body = vec![0; len];
                r.as_reader().read_exact(&mut body)?;
                let state = store.current()?;
                match self.chapter {
                    Chapter::Bay => {
                        let choice: Choice<Action> = self.action(&body, &state)?;
                        if route == "turn" {
                            store.play_turn(&choice.expected, choice.action)?;
                            return self.summary(&store);
                        }
                        let chapter = challenge(&state)?;
                        let (natural, natural_turn) = chapter.preview(Action::Observe)?;
                        let (selected, selected_turn) = chapter.preview(choice.action)?;
                        Ok(
                            json!({"natural":natural,"selected":selected,"natural_turn":natural_turn,
                            "selected_turn":selected_turn}),
                        )
                    }
                    Chapter::Body => {
                        let choice: Choice<body::Action> = self.action(&body, &state)?;
                        if route == "turn" {
                            store.play_body_turn(&choice.expected, choice.action)?;
                            return self.summary(&store);
                        }
                        let chapter = body_chapter(&state)?;
                        let (natural, natural_turn) = chapter.preview(body::Action::Observe)?;
                        let (selected, selected_turn) = chapter.preview(choice.action)?;
                        Ok(
                            json!({"natural":natural,"selected":selected,"natural_turn":natural_turn,
                            "selected_turn":selected_turn}),
                        )
                    }
                    Chapter::Commons => {
                        let choice: Choice<commons::Action> = self.action(&body, &state)?;
                        if route == "turn" {
                            store.play_commons_turn(&choice.expected, choice.action)?;
                            return self.summary(&store);
                        }
                        let chapter = commons_chapter(&state)?;
                        let (natural, natural_turn) = chapter.preview(commons::Action::Observe)?;
                        let (selected, selected_turn) = chapter.preview(choice.action)?;
                        Ok(
                            json!({"natural":natural,"selected":selected,"natural_turn":natural_turn,
                                 "selected_turn":selected_turn}),
                        )
                    }
                    Chapter::Workshop => {
                        let choice: Choice<workshop::Action> = self.action(&body, &state)?;
                        if route == "turn" {
                            store.play_workshop_turn(&choice.expected, choice.action)?;
                            return self.summary(&store);
                        }
                        let (selected, selected_turn) =
                            workshop_chapter(&state)?.preview(choice.action)?;
                        Ok(json!({"selected":selected,"selected_turn":selected_turn}))
                    }
                }
            }
            _ => unreachable!(),
        }
    }

    fn action<A: serde::de::DeserializeOwned>(
        &self,
        raw: &[u8],
        state: &State,
    ) -> Result<Choice<A>> {
        let choice: Choice<A> = serde_json::from_slice(raw)?;
        ensure!(
            choice.id == self.id && choice.expected == state.digest(),
            "E_STALE_TURN"
        );
        Ok(choice)
    }
}

fn novel_body<T: serde::de::DeserializeOwned>(request: &mut Request) -> Result<T> {
    let len = request.body_length().context("E_REQUEST_LENGTH")?;
    ensure!(len <= 512, "E_REQUEST_LENGTH");
    let mut bytes = vec![0; len];
    request.as_reader().read_exact(&mut bytes)?;
    Ok(serde_json::from_slice(&bytes)?)
}

fn disabled(scenario: &Scenario, action: body::Action) -> Option<String> {
    scenario.preview(action).err().map(|e| e.to_string())
}

fn body_chapter(state: &State) -> Result<&Scenario> {
    match state {
        State::Body(w) => Ok(w),
        _ => Err(anyhow!("E_CHALLENGE_REQUIRED")),
    }
}

fn challenge(state: &State) -> Result<&Challenge> {
    match state {
        State::Challenge(w) => Ok(w),
        _ => Err(anyhow!("E_CHALLENGE_REQUIRED")),
    }
}

fn commons_chapter(state: &State) -> Result<&commons::Scenario> {
    match state {
        State::Commons(scenario) => Ok(scenario),
        _ => Err(anyhow!("E_CHALLENGE_REQUIRED")),
    }
}

fn workshop_chapter(state: &State) -> Result<&workshop::Scenario> {
    match state {
        State::Workshop(chapter) => Ok(chapter),
        _ => Err(anyhow!("E_CHALLENGE_REQUIRED")),
    }
}
