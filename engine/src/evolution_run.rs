use crate::novel::Novel;
use anyhow::{Context as _, Result, bail};
use endless_evolution::{
    evolution::{Context, Proposal, World},
    gateway::{self, Ollama, OpenAi},
    observatory::{Observatory, Orbit, Sample},
    store::Store,
    world::State,
};
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    env, fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, mpsc},
    thread,
    time::Duration,
};

const TICK: Duration = Duration::from_millis(400);
const RESEARCH: Duration = Duration::from_secs(6);

#[derive(Clone, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
enum ModelStatus {
    Discovering,
    Disabled,
    Unavailable,
    NoPopulation,
    AwaitingBirth,
    Thinking { model: String, tick: u64 },
    Submitted { model: String, tick: u64 },
    Failed { model: String },
}

pub struct RunningWorld {
    path: PathBuf,
    active: Arc<Mutex<Option<String>>>,
    model: Arc<Mutex<ModelStatus>>,
    samples: Arc<Mutex<VecDeque<Sample>>>,
    pub novel: Option<Novel>,
}

impl RunningWorld {
    pub fn open(directory: &Path) -> Result<Self> {
        fs::create_dir_all(directory)?;
        let path = directory.join("biosphere.db");
        let lock = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(directory.join("biosphere.lock"))?;
        lock.try_lock()
            .context("同一存档的演化世界已在运行或无法加锁")?;
        let mut store = if path.try_exists()? {
            Store::open(&path, true)?
        } else {
            Store::create_biosphere(&path)?
        };
        let initial = current(&store)?;
        let novel = match Novel::open(directory, path.clone()) {
            Ok(novel) => Some(novel),
            Err(error) => {
                eprintln!("小说档案暂不可用：{error}");
                None
            }
        };
        let samples = Arc::new(Mutex::new(VecDeque::from([Sample::from_world(&initial)])));
        let history = samples.clone();
        let (send, receive) = mpsc::sync_channel(1);
        let active = Arc::new(Mutex::new(None));
        let error = active.clone();
        let cadence = env::var("EE_TICK_MS")
            .ok()
            .and_then(|v| v.parse::<u64>().ok())
            .map_or(TICK, |ms| Duration::from_millis(ms.clamp(20, 10_000)));
        thread::Builder::new()
            .name("world-clock".into())
            .spawn(move || {
                let _lock = lock;
                loop {
                    thread::sleep(cadence);
                    match store.evolve_latest(receive.try_recv().ok()) {
                        Ok(State::Evolution(w)) if w.tick.is_multiple_of(4) => {
                            let mut history = history.lock().unwrap();
                            history.push_back(Sample::from_world(&w));
                            if history.len() > 96 {
                                history.pop_front();
                            }
                        }
                        Ok(_) => {}
                        Err(e) => {
                            eprintln!("演化时钟已暂停：{e:#}");
                            *error.lock().unwrap() = Some(e.to_string());
                            break;
                        }
                    }
                }
            })?;
        let model = Arc::new(Mutex::new(ModelStatus::Discovering));
        if env::var("EE_NO_MODEL").as_deref() == Ok("1") {
            *model.lock().unwrap() = ModelStatus::Disabled;
        } else {
            let path = path.clone();
            let status = model.clone();
            thread::Builder::new()
                .name("model-research".into())
                .spawn(move || research_loop(&path, &status, send, cadence))?;
        }
        Ok(Self {
            path,
            active,
            model,
            samples,
            novel,
        })
    }

    pub fn view(&self) -> Result<Value> {
        let store = Store::open(&self.path, false)?;
        let w = current(&store)?;
        let model = self.model.lock().unwrap().clone();
        let paused = self.active.lock().unwrap().is_some();
        Ok(
            json!({"scale":w.scale(),"state":w,"hash":w.digest(),"model":model,"paused":paused,
            "observatory":Observatory::from_world(&w),"ledger":w.ledger(),
            "freight":w.logistics.as_ref().map(|l|l.summary()),
            "timeline":store.evolution_timeline(w.tick)?,"milestones":store.evolution_milestones(w.tick)?}),
        )
    }

    pub fn frame(&self, revision: u64) -> Result<Option<Value>> {
        let store = Store::open(&self.path, false)?;
        let Some(State::Evolution(w)) = store.evolution_frame(revision)? else {
            return Ok(None);
        };
        Ok(Some(
            json!({"scale":w.scale(),"state":w,"hash":w.digest(),"historical":true,
            "observatory":Observatory::from_world(&w),"ledger":w.ledger(),
            "freight":w.logistics.as_ref().map(|l|l.summary()),
            "timeline":store.evolution_timeline(w.tick)?,"milestones":store.evolution_milestones(w.tick)?}),
        ))
    }

    pub fn orbit_curve(&self, site: Option<usize>) -> Result<Option<Value>> {
        let orbit = match site {
            None => Some(Orbit::EARTH),
            Some(site) => {
                let store = Store::open(&self.path, false)?;
                Orbit::for_site(&current(&store)?, site)
            }
        };
        Ok(orbit.map(|o| json!({"points":o.curve()})))
    }

    pub fn series(&self, site: usize, through: u64) -> Value {
        let samples = self.samples.lock().unwrap();
        let points = samples
            .iter()
            .filter(|sample| sample.tick <= through)
            .filter_map(|sample| Some(json!({"tick":sample.tick,"site":sample.sites.get(site)?})))
            .collect::<Vec<_>>();
        json!({"through":through,"points":points})
    }
}

fn current(store: &Store) -> Result<World> {
    let State::Evolution(w) = store.current()? else {
        bail!("E_EVOLUTION_REQUIRED")
    };
    Ok(w)
}

fn research_loop(
    path: &Path,
    status: &Mutex<ModelStatus>,
    send: mpsc::SyncSender<Proposal>,
    cadence: Duration,
) {
    let cloud = (env::var("EE_OPENAI_GAME").as_deref() == Ok("1"))
        .then(|| OpenAi::configured("EE_GAME_MODEL", gateway::GAME_MODEL))
        .flatten();
    let cloud_timeout = (cadence * 120).min(Duration::from_secs(90));
    let llama = env::var_os("EE_LLAMA_PORT").is_some();
    let (port_var, model_var) = if llama {
        ("EE_LLAMA_PORT", "EE_LLAMA_MODEL")
    } else {
        ("EE_OLLAMA_PORT", "EE_OLLAMA_MODEL")
    };
    let port = env::var(port_var)
        .ok()
        .map(|p| p.parse::<u16>())
        .transpose();
    let Ok(port) = port.or_else(|e| if cloud.is_some() { Ok(None) } else { Err(e) }) else {
        *status.lock().unwrap() = ModelStatus::Unavailable;
        return;
    };
    let port = port.unwrap_or(11434);
    let configured = env::var(model_var).ok().filter(|s| !s.trim().is_empty());
    loop {
        let result = Store::open(path, false).and_then(|store| current(&store));
        if let Ok(world) = result {
            let outcome = match world.research() {
                None if world.awaiting_birth() => ModelStatus::AwaitingBirth,
                None => ModelStatus::NoPopulation,
                Some(context) => match cloud
                    .as_ref()
                    .map(|remote| remote.model.clone())
                    .or_else(|| configured.clone())
                    .or_else(|| discover(port, llama))
                {
                    None => ModelStatus::Unavailable,
                    Some(model) => {
                        let tick = context.observed_tick;
                        *status.lock().unwrap() = ModelStatus::Thinking {
                            model: model.clone(),
                            tick,
                        };
                        match propose(
                            &model,
                            port,
                            llama,
                            context,
                            cloud.as_ref().map(|remote| (remote, cloud_timeout)),
                        ) {
                            Ok((proposal, model)) => match send.try_send(proposal) {
                                Ok(()) => ModelStatus::Submitted { model, tick },
                                Err(mpsc::TrySendError::Disconnected(_)) => break,
                                Err(mpsc::TrySendError::Full(_)) => ModelStatus::Failed { model },
                            },
                            Err(_) => ModelStatus::Failed { model },
                        }
                    }
                },
            };
            *status.lock().unwrap() = outcome;
        }
        thread::sleep(if cloud.is_some() {
            Duration::from_secs(120)
        } else {
            RESEARCH
        });
    }
}

fn propose(
    model: &str,
    port: u16,
    llama: bool,
    context: Context,
    cloud: Option<(&OpenAi, Duration)>,
) -> Result<(Proposal, String)> {
    let timeout = Duration::from_secs(60);
    let prompt = context.prompt();
    let tape = if let Some((remote, budget)) = cloud {
        remote.respond(
            &context.openai_prompt(),
            context.openai_schema(),
            1024,
            if model == gateway::GAME_MODEL {
                "none"
            } else {
                "low"
            },
            budget,
        )?
    } else if llama {
        gateway::llama_chat(port, model, &prompt, context.schema(), timeout)?
    } else {
        Ollama {
            model: model.into(),
            port,
            timeout,
        }
        .complete(&prompt, context.schema())?
    };
    let proposal = Proposal { context, tape };
    let (model, _) = proposal.read()?;
    Ok((proposal, model))
}

fn discover(port: u16, llama: bool) -> Option<String> {
    #[derive(serde::Deserialize)]
    struct Tags {
        models: Vec<Tag>,
    }
    #[derive(serde::Deserialize)]
    struct Tag {
        #[serde(alias = "id")]
        name: String,
    }
    #[derive(serde::Deserialize)]
    struct LlamaModels {
        data: Vec<Tag>,
    }
    let endpoint = if llama { "/v1/models" } else { "/api/tags" };
    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(2)))
        .proxy(None)
        .max_redirects(0)
        .build()
        .new_agent();
    let mut response = agent
        .get(format!("http://127.0.0.1:{port}{endpoint}"))
        .call()
        .ok()?;
    let bytes = response
        .body_mut()
        .with_config()
        .limit(65_536)
        .read_to_vec()
        .ok()?;
    let tags = if llama {
        serde_json::from_slice::<LlamaModels>(&bytes).ok()?.data
    } else {
        serde_json::from_slice::<Tags>(&bytes).ok()?.models
    };
    tags.into_iter()
        .map(|tag| tag.name)
        .filter(|name| !name.trim().is_empty() && name.len() <= 128)
        .min()
}
