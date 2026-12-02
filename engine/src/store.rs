use crate::body::{self, Scenario};
use crate::challenge::{self, Action, Challenge};
use crate::commons;
use crate::ecology::{self, Ecology};
use crate::evolution::{self, RuleUpgrade};
use crate::gateway::{self, Provider, Registered, Tape};
use crate::regions::{self, RegionalWorld};
use crate::workshop;
use crate::world::{BUILD, Delta, RULES, Snapshot, State, genome, hash};
use anyhow::{Context, Result, bail, ensure};
use rusqlite::{Connection, OpenFlags, OptionalExtension, TransactionBehavior, params};
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    path::Path,
    time::{Duration, Instant},
};

const SCHEMA: &str = "
 CREATE TABLE head(singleton INTEGER PRIMARY KEY CHECK(singleton=1), state TEXT NOT NULL, rules TEXT NOT NULL);
 CREATE TABLE event(revision INTEGER PRIMARY KEY, before_hash TEXT NOT NULL, delta TEXT NOT NULL,
                    after_hash TEXT NOT NULL, build TEXT NOT NULL);
 CREATE TABLE request(id INTEGER PRIMARY KEY, mode TEXT NOT NULL, binding TEXT NOT NULL,
                    status TEXT NOT NULL, tape TEXT, audit TEXT);
 CREATE TABLE candidate(id TEXT PRIMARY KEY, request_id INTEGER NOT NULL REFERENCES request(id),
                    state TEXT NOT NULL, record TEXT NOT NULL, admitted_revision INTEGER);
 PRAGMA user_version=1;";

pub struct Store {
    db: Connection,
    origin: State,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct BranchOrigin {
    pub chapter: LabChapter,
    pub source_run: u64,
    pub turn: u8,
    pub hash: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LabChapter {
    Bay,
    Body,
}

impl LabChapter {
    pub fn limit(self) -> u64 {
        match self {
            Self::Bay => challenge::TURNS,
            Self::Body => u64::from(body::TURNS),
        }
    }

    fn for_state(state: &State) -> Result<Self> {
        match state {
            State::Challenge(_) => Ok(Self::Bay),
            State::Body(_) => Ok(Self::Body),
            _ => bail!("E_EXPERIMENT_CHAPTER"),
        }
    }
}

#[derive(Serialize)]
pub struct ExperimentPoint<S, E> {
    pub turn: u64,
    pub state: S,
    pub hash: String,
    pub event: Option<E>,
}

pub type BodyPoint = ExperimentPoint<Scenario, body::Turn>;
pub type BayPoint = ExperimentPoint<Challenge, challenge::Turn>;

struct SavedEvent {
    revision: u64,
    before: String,
    raw: String,
    after: String,
    build: String,
}

impl Store {
    pub fn create_evolution(path: &Path) -> Result<Self> {
        Self::initialize(path, State::Evolution(evolution::World::genesis()))
    }

    pub fn create_biosphere(path: &Path) -> Result<Self> {
        Self::initialize_with(
            path,
            State::Evolution(evolution::World::inhabited()),
            |tx| {
                tx.execute_batch(
                    "CREATE TABLE milestones(site INTEGER NOT NULL, kind TEXT NOT NULL,
                revision INTEGER NOT NULL REFERENCES event(revision), PRIMARY KEY(site,kind));
                CREATE TABLE milestone_frame(revision INTEGER PRIMARY KEY REFERENCES event(revision), state TEXT NOT NULL);",
                )?;
                Ok(())
            },
        )
    }

    pub fn create(path: &Path) -> Result<Self> {
        Self::initialize(path, State::Pool(Snapshot::genesis()))
    }

    pub fn create_ecology(path: &Path, seed: u64) -> Result<Self> {
        Self::initialize(path, State::Ecology(Ecology::genesis(seed)))
    }

    pub fn create_regions(path: &Path, seed: u64) -> Result<Self> {
        Self::initialize(path, State::Regions(RegionalWorld::genesis(seed)))
    }

    pub fn create_challenge(path: &Path) -> Result<Self> {
        Self::initialize(path, State::Challenge(Challenge::genesis()))
    }

    pub fn create_body(path: &Path) -> Result<Self> {
        Self::initialize(path, State::Body(Scenario::genesis()))
    }

    pub fn create_commons(path: &Path) -> Result<Self> {
        Self::initialize(path, State::Commons(commons::Scenario::genesis()))
    }

    pub fn create_workshop(path: &Path) -> Result<Self> {
        Self::initialize(path, State::Workshop(workshop::Scenario::genesis()))
    }

    fn initialize(path: &Path, origin: State) -> Result<Self> {
        Self::initialize_with(path, origin, |_| Ok(()))
    }

    fn initialize_with(
        path: &Path,
        origin: State,
        setup: impl FnOnce(&rusqlite::Transaction<'_>) -> Result<()>,
    ) -> Result<Self> {
        let mut db = Connection::open(path)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let version: i64 = tx.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        ensure!(version == 0, "save already initialized");
        let tables: i64 = tx.query_row(
            "SELECT count(*) FROM sqlite_master WHERE type='table'",
            [],
            |r| r.get(0),
        )?;
        ensure!(tables == 0, "target contains an existing database");
        tx.execute_batch(SCHEMA)?;
        let initial = serde_json::to_string(&origin)?;
        tx.execute(
            "INSERT INTO head VALUES(1,?1,?2)",
            params![initial, hash(origin.rules())],
        )?;
        if !matches!(origin, State::Pool(_)) {
            tx.execute_batch("CREATE TABLE origin(singleton INTEGER PRIMARY KEY CHECK(singleton=1), state TEXT NOT NULL);
                PRAGMA user_version=2;")?;
            tx.execute("INSERT INTO origin VALUES(1,?1)", [initial])?;
        }
        setup(&tx)?;
        tx.commit()?;
        Ok(Self { db, origin })
    }

    pub fn open(path: &Path, writable: bool) -> Result<Self> {
        let flags = if writable {
            OpenFlags::SQLITE_OPEN_READ_WRITE
        } else {
            OpenFlags::SQLITE_OPEN_READ_ONLY
        };
        let db = Connection::open_with_flags(path, flags)?;
        db.busy_timeout(Duration::from_secs(5))?;
        let version: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        let state = read_head(&db)?;
        let origin = match (version, &state) {
            (2, State::Evolution(w)) => State::Evolution(if w.traffic.is_some() {
                evolution::World::inhabited()
            } else {
                evolution::World::genesis()
            }),
            (1, State::Pool(_)) => State::Pool(Snapshot::genesis()),
            (2, State::Ecology(w)) => State::Ecology(Ecology::genesis(u64::try_from(w.seed)?)),
            (2, State::Regions(w)) => {
                State::Regions(RegionalWorld::genesis(u64::try_from(w.seed)?))
            }
            (2, State::Challenge(_)) => State::Challenge(Challenge::genesis()),
            (2, State::Body(_)) => State::Body(Scenario::genesis()),
            (2, State::Commons(_)) => State::Commons(commons::Scenario::genesis()),
            (2, State::Workshop(_)) => State::Workshop(workshop::Scenario::genesis()),
            _ => bail!("unsupported save version"),
        };
        if version == 2 {
            let original: String =
                db.query_row("SELECT state FROM origin WHERE singleton=1", [], |r| {
                    r.get(0)
                })?;
            ensure!(
                decode_state(&original, &hash(origin.rules()))? == origin,
                "invalid saved origin"
            );
        }
        Ok(Self { db, origin })
    }

    pub fn snapshot(&self) -> Result<Snapshot> {
        self.current()?.pool()
    }

    pub fn current(&self) -> Result<State> {
        read_head(&self.db)
    }

    // Never retain a database transaction across a provider call.
    pub fn propose(&mut self, provider: &dyn Provider) -> Result<Value> {
        let w = self.snapshot()?;
        let p = gateway::prompt(&w);
        self.db.execute(
            "INSERT INTO request(mode,binding,status) VALUES(?1,?2,'dispatched')",
            params![provider.mode(), w.digest()],
        )?;
        let request = self.db.last_insert_rowid();
        let started = Instant::now();
        let mut fetched = provider.fetch(&w, &p);
        let mut attempt = 1;
        let mut prior_attempt = None;
        if fetched
            .as_ref()
            .is_err_and(|e| e.to_string() == "E_TIMEOUT")
            && self.snapshot()? == w
        {
            prior_attempt = Some(json!({"attempt":1,"status":"timed_out",
                "latency_ms":started.elapsed().as_millis() as u64}));
            attempt = 2;
            fetched = provider.fetch(&w, &p);
        }
        let latency_ms = started.elapsed().as_millis() as u64;
        let mut audit = json!({"request_id":request,"attempt":attempt,"mode":provider.mode(),"prompt_hash":hash(&p),
            "build":BUILD,"snapshot":w.digest(),"latency_ms":latency_ms});
        if let Some(prior) = prior_attempt {
            audit["prior_attempt"] = prior;
        }
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut saved_tape = None;
        let mut request_state = "incomplete";
        let result = (|| -> Result<()> {
            let tape = fetched?;
            saved_tape = Some(serde_json::to_string(&tape)?);
            audit["provider"] = json!(tape.provider);
            audit["response_hash"] = json!(tape.response_hash);
            let reply = gateway::receive(&tape, &p)?;
            request_state = "completed";
            audit["model"] = json!(reply.model);
            audit["tokens_in"] = json!(reply.tokens_in);
            audit["tokens_out"] = json!(reply.tokens_out);
            if reply.content.trim() == "null" {
                return Ok(());
            }
            audit["candidate_state"] = json!("rejected");
            if read_head(&tx)?.pool()? != w {
                audit["candidate_state"] = json!("expired");
                bail!("E_EXPIRED");
            }
            let registered = gateway::evaluate(&w, &tape, &reply, true)?;
            let added = tx.execute(
                "INSERT INTO candidate(id,request_id,state,record) VALUES(?1,?2,'registered',?3)
                ON CONFLICT(id) DO NOTHING",
                params![registered.id, request, serde_json::to_string(&registered)?],
            )?;
            audit["candidate"] = json!(registered.id);
            audit["candidate_state"] = json!("registered");
            audit["duplicate"] = json!(added == 0);
            audit["experiment"] = json!(registered.experiment);
            Ok(())
        })();
        if let Err(e) = result {
            // Database failures must roll back the entire candidate registration.
            if e.downcast_ref::<rusqlite::Error>().is_some() {
                return Err(e);
            }
            let reason = e.to_string();
            if reason == "E_TIMEOUT" {
                request_state = "timed_out";
            }
            if reason == "E_REFUSED" {
                request_state = "refused";
            }
            audit["error"] = json!(reason);
        }
        audit["request_state"] = json!(request_state);
        tx.execute(
            "UPDATE request SET status=?1,tape=?2,audit=?3 WHERE id=?4",
            params![request_state, saved_tape, audit.to_string(), request],
        )?;
        tx.commit()?;
        Ok(audit)
    }

    pub fn tape(&self, request: i64) -> Result<Tape> {
        let text: Option<String> =
            self.db
                .query_row("SELECT tape FROM request WHERE id=?1", [request], |r| {
                    r.get(0)
                })?;
        Ok(serde_json::from_str(
            &text.context("request has no response")?,
        )?)
    }

    pub fn audit(&self, id: i64) -> Result<Value> {
        let (status, data): (String, Option<String>) =
            self.db
                .query_row("SELECT status,audit FROM request WHERE id=?1", [id], |r| {
                    Ok((r.get(0)?, r.get(1)?))
                })?;
        match data {
            Some(s) => Ok(serde_json::from_str(&s)?),
            None => Ok(json!({"request_id":id,"request_state":status})),
        }
    }

    pub fn candidate(&self, id: &str) -> Result<Value> {
        let (state, record): (String, String) = self.db.query_row(
            "SELECT state,record FROM candidate WHERE id=?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        Ok(json!({"state":state,"record":serde_json::from_str::<Value>(&record)?}))
    }

    pub fn event(&self, revision: u64) -> Result<Value> {
        let (before, after, delta, build): (String, String, String, String) = self.db.query_row(
            "SELECT before_hash,after_hash,delta,build FROM event WHERE revision=?1",
            [revision],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )?;
        Ok(
            json!({"revision":revision,"before":before,"after":after,"build":build,
            "delta":serde_json::from_str::<Value>(&delta)?}),
        )
    }

    pub fn step(&mut self) -> Result<Snapshot> {
        ensure!(
            matches!(self.origin, State::Pool(_)),
            "E_POOL_MODE_REQUIRED"
        );
        self.advance()?.pool()
    }

    pub fn advance(&mut self) -> Result<State> {
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let before = read_head(&tx)?;
        let next = commit(&tx, &before, &before.tick()?)?;
        tx.commit()?;
        Ok(next)
    }

    pub fn evolve(&mut self, proposal: Option<evolution::Proposal>) -> Result<State> {
        self.evolve_to(proposal, RuleUpgrade::Hold)
    }

    pub fn evolve_with_industry(
        &mut self,
        proposal: Option<evolution::Proposal>,
        upgrade: bool,
    ) -> Result<State> {
        self.evolve_to(
            proposal,
            if upgrade {
                RuleUpgrade::Industry
            } else {
                RuleUpgrade::Hold
            },
        )
    }

    pub fn evolve_latest(&mut self, proposal: Option<evolution::Proposal>) -> Result<State> {
        self.evolve_to(proposal, RuleUpgrade::Latest)
    }

    fn evolve_to(
        &mut self,
        proposal: Option<evolution::Proposal>,
        upgrade: RuleUpgrade,
    ) -> Result<State> {
        let origin_hash = self.origin.digest();
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let before = read_head(&tx)?;
        let State::Evolution(w) = &before else {
            bail!("E_EVOLUTION_REQUIRED")
        };
        let proposal = if let Some(proposal) = proposal {
            let tick = proposal.context.observed_tick;
            let observed = if tick == 0 {
                Some(origin_hash)
            } else if tick <= w.tick {
                tx.query_row(
                    "SELECT after_hash FROM event WHERE revision=?1",
                    [tick],
                    |row| row.get(0),
                )
                .optional()?
            } else {
                None
            };
            (Some(&proposal.context.snapshot) == observed.as_ref()).then_some(proposal)
        } else {
            None
        };
        let next = commit(
            &tx,
            &before,
            &Delta::Evolution {
                turn: w.plan_with_upgrade(proposal, upgrade)?,
            },
        )?;
        tx.commit()?;
        Ok(next)
    }

    pub fn evolution_timeline(&self, through: u64) -> Result<Vec<Value>> {
        let mut statement = self.db.prepare(
            "SELECT revision,delta FROM event WHERE revision BETWEEN ?1 AND ?2 ORDER BY revision DESC",
        )?;
        let rows = statement.query_map(params![through.saturating_sub(127), through], |row| {
            Ok((row.get::<_, u64>(0)?, row.get::<_, String>(1)?))
        })?;
        let mut timeline = Vec::new();
        for row in rows {
            let (tick, raw) = row?;
            let Delta::Evolution { turn } = serde_json::from_str(&raw)? else {
                bail!("unexpected event in evolution timeline");
            };
            for effect in turn.effects.into_iter().rev() {
                if tick < through.saturating_sub(8)
                    && matches!(
                        effect,
                        evolution::Effect::Birth {
                            model_assisted: false,
                            ..
                        } | evolution::Effect::Death { .. }
                            | evolution::Effect::SeasonChanged { .. }
                            | evolution::Effect::BodyRepaired { .. }
                            | evolution::Effect::BodyWeathered { .. }
                            | evolution::Effect::PartMade {
                                technique: None,
                                ..
                            }
                            | evolution::Effect::PolicyChanged { .. }
                    )
                {
                    continue;
                }
                timeline.push(json!({"tick":tick,"effect":effect}));
            }
        }
        Ok(timeline)
    }

    pub fn novel_evidence(&self, first: u64, last: u64) -> Result<Value> {
        ensure!(
            first > 0 && first <= last && last - first < 4096,
            "E_NOVEL_RANGE"
        );
        let state = self.current()?;
        ensure!(
            matches!(state, State::Evolution(_)) && last <= state.revision(),
            "E_NOVEL_RANGE"
        );
        let checkpoint = if self.origin.rules() == evolution::SURFACE_RULES {
            self.db.query_row(
                "SELECT revision FROM milestone_frame WHERE revision < ?1 ORDER BY revision DESC LIMIT 1",
                [first], |row|row.get::<_,u64>(0),
            ).optional()?
        } else {
            None
        };
        let mut verified = match checkpoint {
            Some(tick) => self.evolution_frame(tick)?.context("E_NOVEL_CHAIN")?,
            None => self.origin.clone(),
        };
        let mut counts = std::collections::BTreeMap::new();
        let mut before = String::new();
        let mut after = verified.digest();
        let mut anchors = std::collections::BTreeMap::new();
        let mut stmt = self.db.prepare(
            "SELECT revision,before_hash,delta,after_hash FROM event WHERE revision BETWEEN ?1 AND ?2 ORDER BY revision",
        )?;
        let mut opening = Value::Null;
        while verified.revision() < last {
            // End the SQLite read before simulation work so the game clock can commit.
            let page_start = verified.revision() + 1;
            let page_end = (page_start + 31).min(last);
            let page = stmt
                .query_map(params![page_start, page_end], |row| {
                    Ok((
                        row.get::<_, u64>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, String>(3)?,
                    ))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            ensure!(
                page.len() as u64 == page_end - page_start + 1,
                "E_NOVEL_CHAIN"
            );
            for (tick, parent, raw, expected) in page {
                ensure!(
                    tick == verified.revision() + 1 && parent == after,
                    "E_NOVEL_CHAIN"
                );
                if tick == first {
                    before = parent;
                    if let State::Evolution(w) = &verified {
                        opening = json!({"tick":w.tick,"scale":w.scale(),"sites":w.planets.iter().enumerate()
                            .map(|(id,p)|json!({"id":id,"star":p.star,"galaxy":p.galaxy,"cells":p.cells.len(),
                                "organisms":p.surface.as_ref().map_or(0,|s|s.bodies.len()),
                                "settled":p.surface.as_ref().is_some_and(|s|s.settlement.is_some()),
                                "launch_facility":p.organization.as_ref().is_some_and(|org|org.facility),
                                "equipment_operational":p.operational(),
                                "relief":p.council.as_ref().map(|c|json!({"waiting":c.pending,
                                    "repair_stock":c.material(),"received":c.received,"spent":c.spent})),
                                "recovery":p.recovery.as_ref().map(|r|json!({"batch":r.batch,
                                    "parts_produced":r.produced,"launchpads_dismantled":r.dismantled})),
                                "ore_received":w.logistics.as_ref().map(|freight|freight.stations[id].received),
                                "ore_returned":w.logistics.as_ref().map(|freight|freight.stations[id].returned),
                                "workshop_research":p.lab,
                                "supply_plan":w.logistics.as_ref().filter(|freight|freight.supply_enabled).map(|freight|&freight.stations[id].supply)})).collect::<Vec<_>>()});
                    }
                }
                let delta: Delta = serde_json::from_str(&raw)?;
                verified = verified.apply(&delta)?;
                after = verified.digest();
                ensure!(
                    tick == verified.revision() && after == expected,
                    "E_NOVEL_CHAIN"
                );
                if tick < first {
                    continue;
                }
                let Delta::Evolution { turn } = delta else {
                    bail!("E_EVOLUTION_REQUIRED");
                };
                for effect in turn.effects {
                    let event = serde_json::to_value(&effect)?;
                    let kind = event["kind"].as_str().context("E_NOVEL_EFFECT")?;
                    *counts.entry(kind.to_owned()).or_insert(0_u64) += 1;
                    let site = milestone_key(&effect);
                    if let Some((site, summary)) = site {
                        let pair = anchors.entry((site, summary)).or_insert_with(|| {
                            let point = json!({"tick":tick,"effect":event});
                            (point.clone(), point)
                        });
                        pair.1 = json!({"tick":tick,"effect":event});
                    }
                }
            }
        }
        let mut points = anchors
            .into_values()
            .flat_map(|(first, last)| {
                if first == last {
                    vec![first]
                } else {
                    vec![first, last]
                }
            })
            .collect::<Vec<_>>();
        points.sort_by_key(|point| point["tick"].as_u64());
        if points.len() > 36 {
            let len = points.len();
            points = (0..36)
                .map(|i| points[i * (len - 1) / 35].clone())
                .collect();
        }
        let prior = self
            .evolution_milestones(first - 1)?
            .into_iter()
            .take(18)
            .collect::<Vec<_>>();
        Ok(
            json!({"first":first,"last":last,"before":before,"after":after,"opening":opening,
            "counts":counts,"points":points,"prior":prior}),
        )
    }

    pub fn evolution_milestones(&self, through: u64) -> Result<Vec<Value>> {
        if self.origin.rules() != evolution::SURFACE_RULES {
            return Ok(Vec::new());
        }
        let mut statement = self.db.prepare(
            "SELECT revision, site, kind, event.delta FROM milestones JOIN event USING(revision)
                WHERE revision <= ?1 ORDER BY revision DESC, site,kind",
        )?;
        let rows = statement.query_map([through], |row| {
            Ok((
                row.get::<_, u64>(0)?,
                row.get::<_, u8>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
            ))
        })?;
        rows.map(|row| {
            let (tick, site, kind, raw) = row?;
            let Delta::Evolution { turn } = serde_json::from_str(&raw)? else {
                bail!("invalid milestone event")
            };
            let effect = turn
                .effects
                .iter()
                .find(|effect| milestone_key(effect) == Some((site, kind.as_str())))
                .context("milestone missing from canonical event")?;
            Ok(json!({"tick":tick,"effect":effect}))
        })
        .collect()
    }

    pub fn evolution_frame(&self, revision: u64) -> Result<Option<State>> {
        ensure!(
            self.origin.rules() == evolution::SURFACE_RULES,
            "E_BIOSPHERE_REQUIRED"
        );
        if revision == 0 {
            return Ok(Some(self.origin.clone()));
        }
        let found: Option<(String,String)> = self.db.query_row(
            "SELECT milestone_frame.state, event.after_hash FROM milestone_frame JOIN event USING(revision) WHERE revision=?1",
            [revision], |row| Ok((row.get(0)?,row.get(1)?)),
        ).optional()?;
        let Some((raw, expected)) = found else {
            return Ok(None);
        };
        let world: evolution::World = serde_json::from_str(&raw)?;
        world.validate()?;
        let state = State::Evolution(world);
        ensure!(
            state.revision() == revision && state.digest() == expected,
            "milestone snapshot differs from event"
        );
        Ok(Some(state))
    }

    pub fn play_turn(&mut self, expected: &str, action: Action) -> Result<State> {
        self.play_choice(expected, |before| {
            let State::Challenge(challenge) = before else {
                bail!("E_CHALLENGE_REQUIRED")
            };
            let (_, turn) = challenge.preview(action)?;
            Ok(Delta::Challenge { turn })
        })
    }

    pub fn play_body_turn(&mut self, expected: &str, action: body::Action) -> Result<State> {
        self.play_choice(expected, |before| {
            let State::Body(scenario) = before else {
                bail!("E_CHALLENGE_REQUIRED")
            };
            let (_, turn) = scenario.preview(action)?;
            Ok(Delta::Body { turn })
        })
    }

    fn play_choice(
        &mut self,
        expected: &str,
        plan: impl FnOnce(&State) -> Result<Delta>,
    ) -> Result<State> {
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let before = read_head(&tx)?;
        ensure!(before.digest() == expected, "E_STALE_TURN");
        let delta = plan(&before)?;
        let after = commit(&tx, &before, &delta)?;
        tx.commit()?;
        Ok(after)
    }

    pub fn play_commons_turn(&mut self, expected: &str, action: commons::Action) -> Result<State> {
        self.play_choice(expected, |before| {
            let State::Commons(scenario) = before else {
                bail!("E_CHALLENGE_REQUIRED")
            };
            let (_, turn) = scenario.preview(action)?;
            Ok(Delta::Commons { turn })
        })
    }

    pub fn play_workshop_turn(
        &mut self,
        expected: &str,
        action: workshop::Action,
    ) -> Result<State> {
        self.play_choice(expected, |before| {
            let State::Workshop(scenario) = before else {
                bail!("E_CHALLENGE_REQUIRED")
            };
            let (_, turn) = scenario.preview(action)?;
            Ok(Delta::Workshop { turn })
        })
    }

    pub fn admit(&mut self, id: &str, player_authorized: bool) -> Result<u64> {
        ensure!(player_authorized, "E_AUTHORIZATION");
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let row: Option<(String, String, Option<u64>)> = tx
            .query_row(
                "SELECT record,state,admitted_revision FROM candidate WHERE id=?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        let (record, state, previous) = row.context("E_UNKNOWN_CANDIDATE")?;
        if let Some(revision) = previous {
            return Ok(revision);
        }
        let entry: Registered = serde_json::from_str(&record)?;
        let before = read_head(&tx)?.pool()?;
        if state != "registered" || entry.experiment.snapshot != before.digest() {
            tx.execute("UPDATE candidate SET state='expired' WHERE id=?1", [id])?;
            tx.commit()?;
            bail!("E_EXPIRED");
        }
        ensure!(entry.experiment.build == BUILD, "E_BUILD_MISMATCH");
        let delta = Delta::Edit {
            amount: 2,
            parent: genome(before.uptake_rate),
            child: genome(entry.rate),
            rate: entry.rate,
            candidate: id.into(),
            grant: "local-player.engineer.v1".into(),
        };
        let after = commit(&tx, &State::Pool(before), &delta)?;
        tx.execute(
            "UPDATE candidate SET state='admitted', admitted_revision=?1 WHERE id=?2",
            params![after.revision(), id],
        )?;
        tx.commit()?;
        Ok(after.revision())
    }

    pub fn replay(&mut self) -> Result<Snapshot> {
        self.recover()?.pool()
    }

    // One SQLite read transaction fixes both the event range and the head
    // while another connection may be committing the next tick.
    pub fn recover(&mut self) -> Result<State> {
        self.recover_with(|_, _| Ok(()))
    }

    pub fn body_history(&mut self) -> Result<Vec<BodyPoint>> {
        self.experiment_history(
            |state| match state {
                State::Body(value) => Some(value),
                _ => None,
            },
            |delta| match delta {
                Delta::Body { turn } => Some(turn),
                _ => None,
            },
        )
    }

    pub fn bay_history(&mut self) -> Result<Vec<BayPoint>> {
        self.experiment_history(
            |state| match state {
                State::Challenge(value) => Some(value),
                _ => None,
            },
            |delta| match delta {
                Delta::Challenge { turn } => Some(turn),
                _ => None,
            },
        )
    }

    fn experiment_history<S: Clone, E: Clone>(
        &mut self,
        state_value: impl Fn(&State) -> Option<&S>,
        event_value: impl Fn(&Delta) -> Option<&E>,
    ) -> Result<Vec<ExperimentPoint<S, E>>> {
        let mut points = Vec::new();
        self.recover_with(|state, event| {
            let value = state_value(state).context("E_EXPERIMENT_CHAPTER")?;
            let event = event
                .map(|(_, delta)| {
                    event_value(delta)
                        .cloned()
                        .context("invalid experiment event")
                })
                .transpose()?;
            points.push(ExperimentPoint {
                turn: state.revision(),
                state: value.clone(),
                hash: state.digest(),
                event,
            });
            Ok(())
        })?;
        Ok(points)
    }

    pub fn branch_origin(&self) -> Result<BranchOrigin> {
        let chapter = LabChapter::for_state(&self.origin)?;
        Ok(self.db.query_row(
            "SELECT source_run, turn, hash FROM lab_origin WHERE singleton=1",
            [],
            |r| {
                Ok(BranchOrigin {
                    chapter,
                    source_run: r.get(0)?,
                    turn: r.get(1)?,
                    hash: r.get(2)?,
                })
            },
        )?)
    }

    pub fn fork_body(
        &mut self,
        destination: &Path,
        source_run: u64,
        turn: u8,
        expected: &str,
    ) -> Result<Self> {
        self.fork_experiment(destination, LabChapter::Body, source_run, turn, expected)
    }

    pub fn fork_experiment(
        &mut self,
        destination: &Path,
        chapter: LabChapter,
        source_run: u64,
        turn: u8,
        expected: &str,
    ) -> Result<Self> {
        ensure!(
            chapter == LabChapter::for_state(&self.origin)?,
            "E_EXPERIMENT_CHAPTER"
        );
        ensure!(
            source_run > 0 && u64::from(turn) < chapter.limit(),
            "E_INVALID_FORK_TURN"
        );
        let mut prefix = Vec::new();
        let mut checkpoint = None;
        self.recover_with(|state, event| {
            if state.revision() == u64::from(turn) {
                ensure!(state.digest() == expected, "E_STALE_CHECKPOINT");
                checkpoint = Some(serde_json::to_string(state)?);
            }
            if let Some((entry, _)) = event
                && entry.revision <= u64::from(turn)
            {
                prefix.push((
                    entry.revision,
                    entry.before.clone(),
                    entry.raw.clone(),
                    entry.after.clone(),
                    entry.build.clone(),
                ));
            }
            Ok(())
        })?;
        let checkpoint = checkpoint.context("E_INVALID_FORK_TURN")?;
        Self::initialize_with(destination, self.origin.clone(), |tx| {
            tx.execute_batch(
                "CREATE TABLE lab_origin(singleton INTEGER PRIMARY KEY CHECK(singleton=1),
                 source_run INTEGER NOT NULL, turn INTEGER NOT NULL, hash TEXT NOT NULL);",
            )?;
            tx.execute(
                "INSERT INTO lab_origin VALUES(1,?1,?2,?3)",
                params![source_run, turn, expected],
            )?;
            for (revision, before, raw, after, build) in prefix {
                tx.execute(
                    "INSERT INTO event VALUES(?1,?2,?3,?4,?5)",
                    params![revision, before, raw, after, build],
                )?;
            }
            tx.execute("UPDATE head SET state=?1 WHERE singleton=1", [checkpoint])?;
            Ok(())
        })
    }

    fn recover_with(
        &mut self,
        mut visit: impl FnMut(&State, Option<(&SavedEvent, &Delta)>) -> Result<()>,
    ) -> Result<State> {
        let tx = self.db.transaction()?;
        let mut w = self.origin.clone();
        visit(&w, None)?;
        {
            let mut statement = tx.prepare(
                "SELECT revision,before_hash,delta,after_hash,build FROM event ORDER BY revision",
            )?;
            let mut rows = statement.query([])?;
            while let Some(r) = rows.next()? {
                let event = SavedEvent {
                    revision: r.get(0)?,
                    before: r.get(1)?,
                    raw: r.get(2)?,
                    after: r.get(3)?,
                    build: r.get(4)?,
                };
                let rev = event.revision;
                ensure!(w.digest() == event.before, "broken event parent at {rev}");
                let d: Delta = serde_json::from_str(&event.raw)?;
                if let Delta::Evolution {
                    turn:
                        evolution::Turn {
                            proposal: Some(proposal),
                            ..
                        },
                } = &d
                {
                    let observed_tick = proposal.context.observed_tick;
                    let bound_hash = if observed_tick == 0 {
                        self.origin.digest()
                    } else {
                        ensure!(
                            observed_tick <= w.revision(),
                            "model observation is from the future"
                        );
                        tx.query_row(
                            "SELECT after_hash FROM event WHERE revision=?1",
                            [observed_tick],
                            |row| row.get(0),
                        )?
                    };
                    ensure!(
                        bound_hash == proposal.context.snapshot,
                        "model observation hash mismatch"
                    );
                }
                w = w.apply(&d)?;
                ensure!(
                    w.revision() == rev && w.digest() == event.after,
                    "broken event at {rev}"
                );
                visit(&w, Some((&event, &d)))?;
            }
        }
        ensure!(w == read_head(&tx)?, "replay disagrees with saved head");
        Ok(w)
    }
}

fn read_head(db: &Connection) -> Result<State> {
    let (text, rules): (String, String) =
        db.query_row("SELECT state,rules FROM head WHERE singleton=1", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?;
    decode_state(&text, &rules)
}

fn decode_state(text: &str, rules: &str) -> Result<State> {
    if [
        evolution::RULES,
        evolution::SURFACE_RULES,
        evolution::INDUSTRY_RULES,
        evolution::RELIEF_RULES,
        evolution::RECOVERY_RULES,
        evolution::LOGISTICS_RULES,
        evolution::RETURN_RULES,
        evolution::SUPPLY_RULES,
        evolution::LEARNING_RULES,
    ]
    .iter()
    .any(|known| rules == hash(known))
    {
        let w: evolution::World = serde_json::from_str(text)?;
        ensure!(rules == hash(w.rules()), "rules mismatch");
        w.validate()?;
        Ok(State::Evolution(w))
    } else if rules == hash(RULES) {
        Ok(State::Pool(serde_json::from_str(text)?))
    } else if rules == hash(ecology::RULES) {
        Ok(State::Ecology(serde_json::from_str(text)?))
    } else if rules == hash(regions::RULES) {
        Ok(State::Regions(serde_json::from_str(text)?))
    } else if rules == hash(challenge::rules()) {
        let game: Challenge = serde_json::from_str(text)?;
        game.validate()?;
        Ok(State::Challenge(game))
    } else if rules == hash(body::RULES) {
        let scenario: Scenario = serde_json::from_str(text)?;
        scenario.validate()?;
        Ok(State::Body(scenario))
    } else if rules == hash(commons::RULES) {
        let scenario: commons::Scenario = serde_json::from_str(text)?;
        scenario.validate()?;
        Ok(State::Commons(scenario))
    } else if rules == hash(workshop::RULES) {
        let scenario: workshop::Scenario = serde_json::from_str(text)?;
        scenario.validate()?;
        Ok(State::Workshop(scenario))
    } else {
        bail!("rules mismatch")
    }
}
fn commit(tx: &rusqlite::Transaction<'_>, before: &State, delta: &Delta) -> Result<State> {
    let after = before.apply(delta)?;
    let snapshot = serde_json::to_string(&after)?;
    tx.execute(
        "INSERT INTO event VALUES(?1,?2,?3,?4,?5)",
        params![
            after.revision(),
            before.digest(),
            serde_json::to_string(delta)?,
            after.digest(),
            BUILD
        ],
    )?;
    tx.execute(
        "UPDATE head SET state=?1, rules=?2 WHERE singleton=1",
        params![snapshot, hash(after.rules())],
    )?;
    if matches!(
        after.rules(),
        evolution::SURFACE_RULES
            | evolution::INDUSTRY_RULES
            | evolution::RELIEF_RULES
            | evolution::RECOVERY_RULES
            | evolution::LOGISTICS_RULES
            | evolution::RETURN_RULES
            | evolution::SUPPLY_RULES
            | evolution::LEARNING_RULES
    ) {
        let Delta::Evolution { turn } = delta else {
            bail!("unexpected biosphere event")
        };
        let mut new_milestone = false;
        for effect in &turn.effects {
            let Some((site, kind)) = milestone_key(effect) else {
                continue;
            };
            new_milestone |= tx.execute(
                "INSERT OR IGNORE INTO milestones VALUES(?1,?2,?3)",
                params![site, kind, after.revision()],
            )? != 0;
        }
        if new_milestone
            || (matches!(
                after.rules(),
                evolution::INDUSTRY_RULES
                    | evolution::RELIEF_RULES
                    | evolution::RECOVERY_RULES
                    | evolution::LOGISTICS_RULES
                    | evolution::RETURN_RULES
                    | evolution::SUPPLY_RULES
                    | evolution::LEARNING_RULES
            ) && after.revision().is_multiple_of(256))
        {
            tx.execute(
                "INSERT INTO milestone_frame VALUES(?1,?2)",
                params![after.revision(), snapshot],
            )?;
        }
    }
    Ok(after)
}

fn milestone_key(effect: &evolution::Effect) -> Option<(u8, &'static str)> {
    use crate::planetary::Freight;
    use crate::recovery::RecoverySource;
    use evolution::Effect::*;
    Some(match effect {
        IndustryLearningIntroduced => (0, "industry_learning"),
        IndustryTrialStarted { planet, .. } => (*planet, "industry_trial_started"),
        IndustryTrialStopped { planet, .. } => (*planet, "industry_trial_stopped"),
        IndustryBenchmark {
            planet, technique, ..
        } => (
            *planet,
            match technique {
                crate::industry::Technique::Precision => "precision_benchmark",
                crate::industry::Technique::Durability => "durability_benchmark",
            },
        ),
        IndustryAdopted {
            planet, technique, ..
        } => (
            *planet,
            match technique {
                crate::industry::Technique::Precision => "precision_adopted",
                crate::industry::Technique::Durability => "durability_adopted",
            },
        ),
        IndustryDesignSent { signal, .. } => (signal.from, "industry_design_sent"),
        IndustryDesignReceived { signal } => (signal.to, "industry_design_received"),
        SupplyPlanningIntroduced => (0, "supply_planning"),
        SupplyPlanChanged { planet, mode, .. } => (
            *planet,
            match mode {
                crate::supply::SupplyMode::Routine => "supply_recovered",
                crate::supply::SupplyMode::Reserve => "supply_reserved",
                crate::supply::SupplyMode::Reroute => "supply_rerouted",
            },
        ),
        SupplyOreExtracted { planet, .. } => (*planet, "supply_ore_extracted"),
        SupplyRouteChanged { planet, .. } => (*planet, "supply_route_changed"),
        SupplyReturnReported { buyer, .. } => (*buyer, "supply_return_reported"),
        FreightReturnsIntroduced => (0, "freight_returns"),
        OreReturnStarted { at, .. } => (*at, "ore_return_started"),
        OreReturned { supplier, .. } => (*supplier, "ore_returned"),
        LogisticsIntroduced => (0, "logistics_charter"),
        OreRequested { route, .. } => (*route.first()?, "ore_requested"),
        OrePacked { supplier, .. } => (*supplier, "ore_packed"),
        LogisticsArrived {
            to,
            phase: crate::logistics::FreightPhase::Cargo,
            ..
        } => (*to, "ore_handoff"),
        OreDelivered {
            buyer,
            cross_galaxy,
            ..
        } => (
            *buyer,
            if *cross_galaxy {
                "intergalactic_ore_delivered"
            } else {
                "ore_delivered"
            },
        ),
        OreRequestClosed { buyer, .. } => (*buyer, "ore_request_closed"),
        RecoveryIntroduced => (0, "recovery_charter"),
        RecoveryStarted { planet, source, .. } => (
            *planet,
            match source {
                RecoverySource::Launchpad => "launchpad_dismantled",
                RecoverySource::WornParts => "worn_parts_reserved",
            },
        ),
        RecoveryCompleted { planet, source, .. } => (
            *planet,
            match source {
                RecoverySource::Launchpad => "launchpad_parts_yield",
                RecoverySource::WornParts => "worn_parts_yield",
            },
        ),
        LaunchpadRebuilt { planet } => (*planet, "launchpad_rebuilt"),
        ReliefIntroduced => (0, "relief_charter"),
        ReliefDecided {
            planet, decision, ..
        } => (
            *planet,
            if *decision == crate::relief::ReliefDecision::Approve {
                "relief_approved"
            } else {
                "relief_declined"
            },
        ),
        ReliefUsed { planet, .. } => (*planet, "relief_used"),
        MaintenanceIntroduced => (0, "maintenance"),
        DistrictOffline { planet } => (*planet, "equipment_offline"),
        EquipmentServiced {
            planet,
            technique: Some(_),
            ..
        } => (*planet, "durability_used"),
        EquipmentServiced { planet, .. } => (*planet, "equipment_serviced"),
        PartMade {
            planet,
            technique: Some(_),
            ..
        } => (*planet, "precision_used"),
        ScrapRecycled { planet } => (*planet, "scrap_recycled"),
        Organized { planet, .. } => (*planet, "organization"),
        BodyFormed { planet, .. } => (*planet, "body"),
        BodyBudded { planet, .. } => (*planet, "offspring"),
        SettlementFounded { planet, .. } => (*planet, "settlement"),
        WorkshopBuilt { planet, .. } => (*planet, "workshop"),
        Facility { planet, .. } => (*planet, "facility"),
        RelayBuilt { planet, .. } => (*planet, "relay"),
        BlueprintTrial { planet, pass: 2 } => (*planet, "blueprint_verified"),
        Survey { to, .. } => (*to, "survey"),
        Arrival { to, .. } => (*to, "arrival"),
        TransferArrived { transfer } => (
            transfer.to,
            match transfer.freight {
                Freight::Blueprint => "blueprint",
                Freight::Parts => "parts",
                Freight::ReliefParts => "relief_arrived",
                Freight::ReliefPetition => "relief_petition",
                _ => return None,
            },
        ),
        Birth {
            planet,
            model_assisted: true,
            ..
        } => (*planet, "model_birth"),
        _ => return None,
    })
}
