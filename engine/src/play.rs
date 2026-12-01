use anyhow::{Context, Result, anyhow, ensure};
use endless_evolution::{
    challenge::{Action, Challenge, TURNS},
    store::Store,
    world::State,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
};
use tiny_http::{Header, Method, Request, Response, Server};

const INDEX: &str = include_str!("../web/index.html");
const STYLE: &str = include_str!("../web/style.css");
const SCRIPT: &str = include_str!("../web/app.js");

pub fn serve(directory: &Path, port: u16) -> Result<()> {
    let server = Server::http(("127.0.0.1", port)).map_err(|e| anyhow!("{e}"))?;
    let mut session = Session::open(directory)?;
    let address = format!("127.0.0.1:{}", server.server_addr().to_ip().unwrap().port());
    println!("无尽演化 · 打开 http://{address}/");
    println!("存档目录 {}", directory.display());
    for mut request in server.incoming_requests() {
        let (status, mime, body) = session.handle(&mut request, &address);
        let mut response = Response::from_string(body).with_status_code(status);
        for (name, value) in [
            ("Content-Type", mime),
            ("Cache-Control", "no-store"),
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

struct Session {
    directory: PathBuf,
    id: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Choice {
    id: u64,
    expected: String,
    action: Action,
}

impl Session {
    fn open(directory: &Path) -> Result<Self> {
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
                .and_then(|s| s.strip_prefix("bay-"))
                .and_then(|s| s.strip_suffix(".db"))
                .and_then(|s| s.parse::<u64>().ok())
            {
                if name == format!("bay-{number}.db").as_str() {
                    latest = latest.max(number);
                }
            }
        }
        let mut session = Self {
            directory: directory.into(),
            id: latest,
        };
        if latest == 0 {
            session.new_run()?;
        }
        Ok(session)
    }

    fn path(&self, id: u64) -> PathBuf {
        self.directory.join(format!("bay-{id}.db"))
    }

    fn new_run(&mut self) -> Result<()> {
        let next = self.id.checked_add(1).context("save number exhausted")?;
        Store::create_challenge(&self.path(next))?;
        self.id = next;
        Ok(())
    }

    fn summary(&self, store: &Store) -> Result<Value> {
        let state = store.current()?;
        let challenge = challenge(&state)?;
        let history = (1..=state.revision())
            .map(|turn| store.event(turn))
            .collect::<Result<Vec<_>>>()?;
        Ok(
            json!({"id":self.id,"expected":state.digest(),"state":challenge,"goals":challenge.goals(),
            "outcome":challenge.outcome(),"limit":TURNS,"history":history}),
        )
    }

    fn handle(&mut self, r: &mut Request, address: &str) -> (u16, &'static str, String) {
        const JSON: &str = "application/json; charset=utf-8";
        let header = |name: &'static str| {
            r.headers()
                .iter()
                .find(|h| h.field.equiv(name))
                .map(|h| h.value.as_str())
        };
        if header("Host") != Some(address)
            && header("Host") != Some(&address.replace("127.0.0.1", "localhost"))
        {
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
        match (r.method(), r.url()) {
            (&Method::Get, "/") => return (200, "text/html; charset=utf-8", INDEX.into()),
            (&Method::Get, "/style.css") => return (200, "text/css; charset=utf-8", STYLE.into()),
            (&Method::Get, "/app.js") => {
                return (200, "text/javascript; charset=utf-8", SCRIPT.into());
            }
            (&Method::Get, "/api/session" | "/api/replay")
            | (&Method::Post, "/api/preview" | "/api/turn" | "/api/new") => {}
            _ => return (404, JSON, json!({"error":"E_NOT_FOUND"}).to_string()),
        }
        match self.api(r) {
            Ok(value) => (200, JSON, value.to_string()),
            Err(error) => (400, JSON, json!({"error":error.to_string()}).to_string()),
        }
    }

    fn api(&mut self, r: &mut Request) -> Result<Value> {
        let route = r.url().to_string();
        if route == "/api/new" {
            self.new_run()?;
        }
        let mut store = Store::open(&self.path(self.id), route == "/api/turn")?;
        match route.as_str() {
            "/api/session" | "/api/new" => self.summary(&store),
            "/api/replay" => Ok(json!({"verified":true,"hash":store.recover()?.digest()})),
            "/api/preview" | "/api/turn" => {
                let len = r.body_length().context("E_REQUEST_LENGTH")?;
                ensure!(len <= 512, "E_REQUEST_LENGTH");
                let mut body = vec![0; len];
                r.as_reader().read_exact(&mut body)?;
                let choice: Choice = serde_json::from_slice(&body)?;
                let state = store.current()?;
                ensure!(
                    choice.id == self.id && choice.expected == state.digest(),
                    "E_STALE_TURN"
                );
                if route == "/api/turn" {
                    store.play_turn(&choice.expected, choice.action)?;
                    self.summary(&store)
                } else {
                    let challenge = challenge(&state)?;
                    let (natural, natural_turn) = challenge.preview(Action::Observe)?;
                    let (selected, selected_turn) = challenge.preview(choice.action)?;
                    Ok(
                        json!({"natural":natural,"selected":selected,"natural_turn":natural_turn,
                        "selected_turn":selected_turn}),
                    )
                }
            }
            _ => unreachable!(),
        }
    }
}

fn challenge(state: &State) -> Result<&Challenge> {
    match state {
        State::Challenge(w) => Ok(w),
        _ => Err(anyhow!("E_CHALLENGE_REQUIRED")),
    }
}
