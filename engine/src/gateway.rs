use crate::world::{self, BRANCH, RULES, Snapshot, WORLD, genome, hash};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    path::PathBuf,
    sync::LazyLock,
    time::{Duration, Instant},
};

const LIMIT: u64 = 64 * 1024;
const TOKENS: u64 = 512;
pub const GAME_MODEL: &str = "gpt-6-luna";
pub const NOVEL_MODEL: &str = "gpt-6.2-sol";
const SCHEMA: &str = include_str!("../../design/specs/llm_proposal.schema.json");
static ENVELOPE: LazyLock<jsonschema::Validator> = LazyLock::new(|| {
    jsonschema::validator_for(&serde_json::from_str(SCHEMA).unwrap()).expect("bundled schema")
});

pub fn validate_envelope(value: &Value) -> Result<()> {
    ENVELOPE
        .validate(value)
        .map_err(|err| anyhow::anyhow!("E_SCHEMA at {}", err.instance_path))
}

fn task_schema() -> Value {
    let full: Value = serde_json::from_str(SCHEMA).unwrap();
    json!({"type":"object", "additionalProperties":false,
        "properties":{"kind":{"const":"mutation_candidate"},"science_tier":full["properties"]["science_tier"],
            "source_refs":full["properties"]["provenance"]["properties"]["source_refs"],
            "body":full["allOf"][0]["then"]["properties"]["body"]},
        "required":["kind","science_tier","source_refs","body"]})
}

pub fn prompt(w: &Snapshot) -> String {
    json!({"task":"Propose one edit for an abstract game token. Choose a different uptake_rate in 1..4. Cite snapshot.pool. Return just the candidate JSON.",
        "world":WORLD, "branch":BRANCH, "rules":hash(RULES),"snapshot":w.digest(),
        "source_refs":["snapshot.pool"],"known_operator":"adjust_uptake.v1","op":"set_parameter",
        "target":"uptake_rate","parent_genome_hash":genome(w.uptake_rate),
        "rate":w.uptake_rate,"pool":w.pool.to_string(),"schema":task_schema()}).to_string()
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tape {
    pub provider: String,
    pub input_hash: String,
    pub response_hash: String,
    pub raw: String,
}

// The tape contains the exact UTF-8 provider reply, including its transport
// envelope. Parsing the model-generated message is a separate trust boundary.
impl Tape {
    pub fn new(provider: &str, prompt: &str, raw: String) -> Self {
        Self {
            provider: provider.into(),
            input_hash: hash(prompt),
            response_hash: hash(&raw),
            raw,
        }
    }
    fn check(&self, prompt: &str) -> Result<()> {
        ensure!(self.raw.len() as u64 <= LIMIT, "E_BUDGET");
        ensure!(self.input_hash == hash(prompt), "E_EXPIRED");
        ensure!(self.response_hash == hash(&self.raw), "E_TAPE_HASH");
        Ok(())
    }
}

pub trait Provider {
    fn mode(&self) -> &'static str;
    fn fetch(&self, w: &Snapshot, prompt: &str) -> Result<Tape>;
}

pub struct OpenAi {
    pub model: String,
    key: String,
}

impl OpenAi {
    pub fn configured(model_variable: &str, default: &str) -> Option<Self> {
        let key = std::env::var("OPENAI_API_KEY").ok()?;
        let key = key.trim();
        if key.is_empty() {
            return None;
        }
        Some(Self {
            model: std::env::var(model_variable)
                .ok()
                .filter(|v| !v.trim().is_empty())
                .unwrap_or_else(|| default.into()),
            key: key.into(),
        })
    }

    pub fn respond(
        &self,
        prompt: &str,
        schema: Value,
        max_tokens: u64,
        effort: &str,
        timeout: Duration,
    ) -> Result<Tape> {
        let payload = json!({"model":self.model,"input":prompt,"store":false,
            "max_output_tokens":max_tokens,"reasoning":{"effort":effort},
            "text":{"format":{"type":"json_schema","name":"endless_evolution","strict":true,"schema":schema}}});
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(timeout))
            .proxy(None)
            .max_redirects(0)
            .build()
            .new_agent();
        let mut response = agent
            .post("https://api.openai.com/v1/responses")
            .header("Authorization", &format!("Bearer {}", self.key))
            .header("Content-Type", "application/json")
            .send(payload.to_string())
            .map_err(|error| match error {
                ureq::Error::StatusCode(401 | 403) => anyhow::anyhow!("E_OPENAI_AUTH"),
                ureq::Error::StatusCode(429) => anyhow::anyhow!("E_OPENAI_LIMIT"),
                ureq::Error::StatusCode(code) => anyhow::anyhow!("E_OPENAI_HTTP_{code}"),
                ureq::Error::Timeout(_) => anyhow::anyhow!("E_TIMEOUT"),
                _ => anyhow::anyhow!("E_OPENAI_CONNECTION"),
            })?;
        let bytes = response
            .body_mut()
            .with_config()
            .limit(LIMIT)
            .read_to_vec()
            .map_err(|_| anyhow::anyhow!("E_OPENAI_BODY"))?;
        Ok(Tape::new("openai", prompt, String::from_utf8(bytes)?))
    }
}

pub fn receive_openai(tape: &Tape, prompt: &str, max_tokens: u64) -> Result<Received> {
    tape.check(prompt)?;
    ensure!(tape.provider == "openai", "E_PROVIDER_FORMAT");
    let reply: Value = serde_json::from_str(&tape.raw).context("E_PROVIDER_FORMAT")?;
    ensure!(reply["status"] == "completed", "E_INCOMPLETE");
    let model = reply["model"]
        .as_str()
        .filter(|m| !m.is_empty() && m.len() <= 128)
        .context("E_PROVIDER_MODEL")?;
    let tokens = reply["usage"]["output_tokens"]
        .as_u64()
        .context("E_PROVIDER_USAGE")?;
    ensure!(tokens <= max_tokens, "E_BUDGET");
    let mut content = String::new();
    for message in reply["output"].as_array().context("E_PROVIDER_FORMAT")? {
        if message["type"] != "message" || message["role"] != "assistant" {
            continue;
        }
        for part in message["content"].as_array().context("E_PROVIDER_FORMAT")? {
            match part["type"].as_str() {
                Some("output_text") => {
                    content.push_str(part["text"].as_str().context("E_PROVIDER_FORMAT")?)
                }
                Some("refusal") => bail!("E_REFUSED"),
                _ => {}
            }
        }
    }
    ensure!(!content.is_empty(), "E_PROVIDER_FORMAT");
    Ok(Received {
        model: model.into(),
        tokens_in: reply["usage"]["input_tokens"].as_u64(),
        tokens_out: Some(tokens),
        content,
    })
}

pub struct Fixed;
impl Provider for Fixed {
    fn mode(&self) -> &'static str {
        "offline_fixture"
    }
    fn fetch(&self, w: &Snapshot, p: &str) -> Result<Tape> {
        let rate = if w.uptake_rate == 3 { 2 } else { 3 };
        let content = json!({"kind":"mutation_candidate","science_tier":"fictional","source_refs":["snapshot.pool"],
            "body":{"parent_genome_hash":genome(w.uptake_rate),"operator_id":"adjust_uptake.v1",
            "edits":[{"op":"set_parameter","target":"uptake_rate","value":rate}]}}).to_string();
        Ok(Tape::new(
            "fixture",
            p,
            json!({"model":"fixture.pool","done":true,"done_reason":"stop",
            "message":{"content":content},"eval_count":0,"prompt_eval_count":0})
            .to_string(),
        ))
    }
}

pub struct Recording(pub PathBuf);
impl Provider for Recording {
    fn mode(&self) -> &'static str {
        "recorded_response"
    }
    fn fetch(&self, _: &Snapshot, p: &str) -> Result<Tape> {
        use std::io::Read;
        let mut bytes = Vec::new();
        std::fs::File::open(&self.0)?
            .take(4 * LIMIT + 1)
            .read_to_end(&mut bytes)?;
        ensure!(bytes.len() as u64 <= 4 * LIMIT, "E_BUDGET");
        let tape: Tape = serde_json::from_slice(&bytes)?;
        tape.check(p)?;
        Ok(tape)
    }
}

pub struct Ollama {
    pub model: String,
    pub port: u16,
    pub timeout: Duration,
}
impl Provider for Ollama {
    fn mode(&self) -> &'static str {
        "live_model"
    }
    fn fetch(&self, _: &Snapshot, p: &str) -> Result<Tape> {
        self.complete(p, task_schema())
    }
}

impl Ollama {
    pub fn complete(&self, p: &str, schema: Value) -> Result<Tape> {
        let payload = json!({"model":self.model,"stream":false,"format":schema,
            "options":{"num_predict":TOKENS,"temperature":0},
            "messages":[{"role":"user","content":p}]});
        let raw = local_chat(self.port, "/api/chat", payload, self.timeout)?;
        Ok(Tape::new("ollama", p, raw))
    }
}

pub fn llama_chat(
    port: u16,
    model: &str,
    p: &str,
    schema: Value,
    timeout: Duration,
) -> Result<Tape> {
    let payload = json!({"model":model,"stream":false,"max_tokens":TOKENS,"temperature":0,
        "response_format":{"type":"json_schema","schema":schema},
        "messages":[{"role":"user","content":p}]});
    let raw = local_chat(port, "/v1/chat/completions", payload, timeout)?;
    Ok(Tape::new("llama.cpp", p, raw))
}

fn local_chat(port: u16, endpoint: &str, payload: Value, timeout: Duration) -> Result<String> {
    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(timeout))
        .proxy(None)
        .max_redirects(0)
        .build()
        .new_agent();
    let started = Instant::now();
    let raw = (|| -> std::result::Result<Vec<u8>, ureq::Error> {
        agent
            .post(format!("http://127.0.0.1:{port}{endpoint}"))
            .header("Content-Type", "application/json")
            .send(payload.to_string())?
            .body_mut()
            .with_config()
            .limit(LIMIT)
            .read_to_vec()
    })()
    .map_err(|e| match e {
        ureq::Error::Timeout(_) => anyhow::anyhow!("E_TIMEOUT"),
        ureq::Error::BodyExceedsLimit(_) => anyhow::anyhow!("E_BUDGET"),
        _ => anyhow::anyhow!("E_PROVIDER: {e}"),
    })?;
    ensure!(started.elapsed() <= timeout, "E_TIMEOUT");
    Ok(String::from_utf8(raw)?)
}

pub fn receive_llama(tape: &Tape, p: &str) -> Result<Received> {
    #[derive(Deserialize)]
    struct Completion {
        model: String,
        choices: Vec<Choice>,
        usage: Usage,
    }
    #[derive(Deserialize)]
    struct Choice {
        finish_reason: String,
        message: Message,
    }
    #[derive(Deserialize)]
    struct Usage {
        prompt_tokens: u64,
        completion_tokens: u64,
    }
    tape.check(p)?;
    let r: Completion = serde_json::from_str(&tape.raw).context("E_PROVIDER_FORMAT")?;
    ensure!(r.choices.len() == 1, "E_PROVIDER_FORMAT");
    ensure!(!r.model.trim().is_empty(), "E_PROVIDER_MODEL");
    ensure!(r.usage.completion_tokens <= TOKENS, "E_BUDGET");
    let choice = r.choices.into_iter().next().unwrap();
    ensure!(choice.finish_reason == "stop", "E_INCOMPLETE");
    Ok(Received {
        model: r.model,
        tokens_in: Some(r.usage.prompt_tokens),
        tokens_out: Some(r.usage.completion_tokens),
        content: choice.message.content,
    })
}

#[derive(Deserialize)]
struct Reply {
    model: String,
    done: bool,
    done_reason: Option<String>,
    message: Message,
    eval_count: Option<u64>,
    prompt_eval_count: Option<u64>,
}
#[derive(Deserialize)]
struct Message {
    content: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Candidate {
    kind: String,
    science_tier: String,
    source_refs: Vec<String>,
    body: Body,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Body {
    parent_genome_hash: String,
    operator_id: String,
    edits: Vec<Edit>,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Edit {
    op: String,
    target: String,
    value: i64,
}

pub struct Received {
    pub model: String,
    pub tokens_in: Option<u64>,
    pub tokens_out: Option<u64>,
    pub content: String,
}
pub fn receive(tape: &Tape, p: &str) -> Result<Received> {
    tape.check(p)?;
    let r: Reply = serde_json::from_str(&tape.raw).context("E_PROVIDER_FORMAT")?;
    ensure!(r.eval_count.unwrap_or_default() <= TOKENS, "E_BUDGET");
    ensure!(
        r.done && r.done_reason.as_deref() != Some("length"),
        "E_INCOMPLETE"
    );
    if r.done_reason.as_deref() == Some("refused") {
        bail!("E_REFUSED");
    }
    ensure!(!r.model.trim().is_empty(), "E_PROVIDER_MODEL");
    Ok(Received {
        model: r.model,
        tokens_in: r.prompt_eval_count,
        tokens_out: r.eval_count,
        content: r.message.content,
    })
}

#[derive(Serialize, Deserialize)]
pub struct Registered {
    pub id: String,
    pub rate: u8,
    pub envelope: Value,
    pub experiment: world::Experiment,
}

pub fn evaluate(w: &Snapshot, tape: &Tape, reply: &Received, known: bool) -> Result<Registered> {
    let c: Candidate = serde_json::from_str(&reply.content).context("E_SCHEMA")?;
    let id = format!(
        "proposal.{}",
        hash(serde_json::to_vec(&(
            w.digest(),
            &c.body,
            "two_ticks.v1",
            world::BUILD
        ))?)
    );
    let model = if reply.model.len() <= 96
        && reply.model.starts_with(|c: char| c.is_ascii_alphabetic())
        && reply
            .model
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_.:-".contains(&b))
    {
        reply.model.clone()
    } else {
        format!("model.{}", hash(&reply.model))
    };
    let envelope = json!({"schema_version":"ee.v4.contracts.1","proposal_id":id,"kind":c.kind,
        "world_id":WORLD,"branch_id":BRANCH,"ruleset_hash":hash(RULES),"snapshot_revision":w.revision,
        "snapshot_hash":w.digest(),"science_tier":c.science_tier,"provenance":{"origin":"llm","model_id":model,
        "prompt_hash":tape.input_hash,"response_hash":tape.response_hash,"source_refs":c.source_refs},"body":c.body});
    let context = json!({"world_id":WORLD,"branch_id":BRANCH,"ruleset_hash":hash(RULES),
        "snapshot_revision":w.revision,"snapshot_hash":w.digest(),"source_refs":["snapshot.pool"],
        "genome_hashes":[genome(w.uptake_rate)],
        "operators":{"adjust_uptake.v1":{"parameter_bounds":{"uptake_rate":[1,4]}}}});
    crate::validation::proposal(&envelope, &context)?;
    ensure!(c.kind == "mutation_candidate", "E_KIND");
    ensure!(known, "E_KNOWLEDGE");
    // Only one parameter is registered. The context check rejects extra
    // targets and duplicate edits; the envelope schema requires at least one.
    let e = &c.body.edits[0];
    let rate = e.value as u8;
    let experiment = world::experiment(w, rate)?;
    Ok(Registered {
        id,
        rate,
        envelope,
        experiment,
    })
}
