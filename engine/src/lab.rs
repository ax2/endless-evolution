use anyhow::{Context, Result, ensure};
use endless_evolution::{
    body::{Action, Effect},
    challenge,
    regions::RegionId,
    store::{BodyPoint, BranchOrigin, ExperimentPoint, LabChapter, Store},
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
};
use tiny_http::{Method, Request};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Fork {
    source_run: u64,
    turn: u8,
    expected: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Choice {
    id: u64,
    expected: String,
    action: Value,
}

#[derive(Serialize)]
struct Branch<P, A> {
    id: u64,
    origin: BranchOrigin,
    points: Vec<P>,
    available: Vec<A>,
    outcome: &'static str,
}

#[derive(Clone, Default, Serialize)]
struct Metrics {
    work: u16,
    work_turn: Option<u8>,
    damage: u8,
    damage_turn: Option<u8>,
    repairs: u8,
    repair_turn: Option<u8>,
    independent_turn: Option<u8>,
}

#[derive(Serialize)]
struct MeasuredPoint<S, E, M> {
    #[serde(flatten)]
    point: ExperimentPoint<S, E>,
    metrics: M,
}

#[derive(Clone, Default, Serialize)]
struct BayMetrics {
    west_cells: usize,
    east_cells: usize,
    east_substrate: u16,
    first_migration: Option<u64>,
    transfer_turn: Option<u64>,
    transferred: u16,
}

pub fn handle(
    directory: &Path,
    chapter: LabChapter,
    source_run: u64,
    request: &mut Request,
) -> Option<Result<Value>> {
    let prefix = match chapter {
        LabChapter::Bay => "/api/lab/bay",
        LabChapter::Body => "/api/lab",
    };
    let route = request.url().strip_prefix(prefix)?;
    match (request.method(), route) {
        (&Method::Get, "") => Some(index(directory, chapter, source_run)),
        (&Method::Post, "/fork") => Some(fork(directory, chapter, source_run, request)),
        (&Method::Post, "/turn") => Some(advance(directory, chapter, request)),
        (&Method::Get, path) => {
            let id = path.strip_prefix("/branch/")?.parse::<u64>().ok()?;
            Some(report(directory, chapter, id))
        }
        _ => None,
    }
}

fn branch_path(directory: &Path, id: u64) -> PathBuf {
    directory.join(format!("lab-{id}.db"))
}

fn branch_ids(directory: &Path) -> Result<Vec<u64>> {
    let mut ids = Vec::new();
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        if !entry.file_type()?.is_file() || entry.metadata()?.len() == 0 {
            continue;
        }
        let name = entry.file_name();
        if let Some(id) = name
            .to_str()
            .and_then(|s| s.strip_prefix("lab-"))
            .and_then(|s| s.strip_suffix(".db"))
            .and_then(|s| s.parse::<u64>().ok())
            && entry.path() == branch_path(directory, id)
        {
            ids.push(id);
        }
    }
    ids.sort_unstable();
    Ok(ids)
}

fn open_branch(directory: &Path, id: u64, writable: bool) -> Result<Store> {
    let path = branch_path(directory, id);
    ensure!(
        id > 0 && fs::symlink_metadata(&path).is_ok_and(|meta| meta.is_file()),
        "E_UNKNOWN_BRANCH"
    );
    Store::open(&path, writable)
}

fn source_path(directory: &Path, chapter: LabChapter, source_run: u64) -> PathBuf {
    let prefix = match chapter {
        LabChapter::Bay => "bay",
        LabChapter::Body => "body",
    };
    directory.join(format!("{prefix}-{source_run}.db"))
}

fn index(directory: &Path, chapter: LabChapter, source_run: u64) -> Result<Value> {
    let points = if source_run == 0 {
        json!([])
    } else {
        let mut store = Store::open(&source_path(directory, chapter, source_run), false)?;
        match chapter {
            LabChapter::Body => serde_json::to_value(store.body_history()?)?,
            LabChapter::Bay => serde_json::to_value(store.bay_history()?)?,
        }
    };
    let branches = branch_ids(directory)?
        .into_iter()
        .map(|id| -> Result<Option<Value>> {
            let origin = open_branch(directory, id, false)?.branch_origin()?;
            Ok((origin.chapter == chapter).then(|| json!({"id":id,"origin":origin})))
        })
        .collect::<Result<Vec<_>>>()?
        .into_iter()
        .flatten()
        .collect::<Vec<_>>();
    Ok(
        json!({"chapter":chapter,"limit":chapter.limit(),"source_run":source_run,"points":points,"branches":branches}),
    )
}

fn fork(
    directory: &Path,
    chapter: LabChapter,
    source_run: u64,
    request: &mut Request,
) -> Result<Value> {
    let fork: Fork = read(request)?;
    ensure!(
        source_run != 0 && fork.source_run == source_run,
        "E_STALE_CHECKPOINT"
    );
    let mut source = Store::open(&source_path(directory, chapter, source_run), false)?;
    let id = branch_ids(directory)?
        .last()
        .copied()
        .unwrap_or(0)
        .checked_add(1)
        .context("branch number exhausted")?;
    source.fork_experiment(
        &branch_path(directory, id),
        chapter,
        source_run,
        fork.turn,
        &fork.expected,
    )?;
    Ok(json!({"id":id}))
}

fn advance(directory: &Path, chapter: LabChapter, request: &mut Request) -> Result<Value> {
    let choice: Choice = read(request)?;
    let mut store = open_branch(directory, choice.id, true)?;
    let origin = checked_chapter(&store, chapter)?;
    match chapter {
        LabChapter::Body => {
            verify_origin(&origin, &store.body_history()?)?;
            store.play_body_turn(&choice.expected, serde_json::from_value(choice.action)?)?;
        }
        LabChapter::Bay => {
            verify_origin(&origin, &store.bay_history()?)?;
            store.play_turn(&choice.expected, serde_json::from_value(choice.action)?)?;
        }
    }
    report(directory, chapter, choice.id)
}

fn verify_origin<S, E>(origin: &BranchOrigin, points: &[ExperimentPoint<S, E>]) -> Result<()> {
    ensure!(
        origin.source_run > 0
            && u64::from(origin.turn) < origin.chapter.limit()
            && points
                .get(usize::from(origin.turn))
                .is_some_and(|point| point.hash == origin.hash),
        "E_INVALID_BRANCH_ORIGIN"
    );
    Ok(())
}

fn checked_chapter(store: &Store, chapter: LabChapter) -> Result<BranchOrigin> {
    let origin = store.branch_origin()?;
    ensure!(origin.chapter == chapter, "E_EXPERIMENT_CHAPTER");
    Ok(origin)
}

fn report(directory: &Path, chapter: LabChapter, id: u64) -> Result<Value> {
    let mut store = open_branch(directory, id, false)?;
    let origin = checked_chapter(&store, chapter)?;
    match chapter {
        LabChapter::Body => body_report(id, origin, &mut store),
        LabChapter::Bay => bay_report(id, origin, &mut store),
    }
}

fn body_report(id: u64, origin: BranchOrigin, store: &mut Store) -> Result<Value> {
    let snapshots = store.body_history()?;
    verify_origin(&origin, &snapshots)?;
    let head = &snapshots.last().unwrap().state;
    let available = [
        Action::Observe,
        Action::Shelter,
        Action::Repair,
        Action::Release,
    ]
    .into_iter()
    .filter(|action| head.preview(*action).is_ok())
    .collect();
    let outcome = head.outcome();
    let mut metrics = Metrics::default();
    let remaining = |p: &BodyPoint| {
        p.state
            .patches
            .iter()
            .map(|patch| u16::from(patch.work))
            .sum::<u16>()
    };
    let initial = remaining(&snapshots[usize::from(origin.turn)]);
    let mut points = Vec::new();
    for point in snapshots {
        let turn = point.state.turn;
        if point.state.goals().offspring && metrics.independent_turn.is_none() {
            metrics.independent_turn = Some(turn);
        }
        if turn < origin.turn {
            continue;
        }
        let consumed = initial - remaining(&point);
        if metrics.work != consumed {
            metrics.work_turn = Some(turn);
        }
        metrics.work = consumed;
        if turn > origin.turn {
            for effect in &point.event.as_ref().unwrap().effects {
                match effect {
                    Effect::Damage { .. } => {
                        metrics.damage += 1;
                        metrics.damage_turn = Some(turn);
                    }
                    Effect::Repaired { .. } => {
                        metrics.repairs += 1;
                        metrics.repair_turn = Some(turn);
                    }
                    _ => {}
                }
            }
        }
        points.push(MeasuredPoint {
            point,
            metrics: metrics.clone(),
        });
    }
    Ok(serde_json::to_value(Branch {
        id,
        origin,
        points,
        available,
        outcome,
    })?)
}

fn bay_report(id: u64, origin: BranchOrigin, store: &mut Store) -> Result<Value> {
    let snapshots = store.bay_history()?;
    verify_origin(&origin, &snapshots)?;
    let head = &snapshots.last().unwrap().state;
    let available = [
        challenge::Action::Observe,
        challenge::Action::CloseLink,
        challenge::Action::ShieldWest,
        challenge::Action::ShieldEast,
    ]
    .into_iter()
    .filter(|action| head.preview(*action).is_ok())
    .collect();
    let outcome = head.outcome();
    let start = u64::from(origin.turn);
    let mut metrics = BayMetrics::default();
    let mut points = Vec::new();
    for point in snapshots.into_iter().skip(usize::from(origin.turn)) {
        let regions = &point.state.world.regions;
        metrics.west_cells = regions[&RegionId::West].cells.len();
        metrics.east_cells = regions[&RegionId::East].cells.len();
        metrics.east_substrate = u16::try_from(regions[&RegionId::East].substrate)?;
        if point.turn > start
            && let Some(migration) = point
                .event
                .as_ref()
                .and_then(|event| event.tick.migration.as_ref())
        {
            metrics.first_migration.get_or_insert(point.turn);
            metrics.transfer_turn = Some(point.turn);
            metrics.transferred += u16::try_from(migration.material)?;
        }
        points.push(MeasuredPoint {
            point,
            metrics: metrics.clone(),
        });
    }
    Ok(serde_json::to_value(Branch {
        id,
        origin,
        points,
        available,
        outcome,
    })?)
}

fn read<T: DeserializeOwned>(request: &mut Request) -> Result<T> {
    let length = request.body_length().context("E_REQUEST_LENGTH")?;
    ensure!(length <= 512, "E_REQUEST_LENGTH");
    let mut bytes = vec![0; length];
    request.as_reader().read_exact(&mut bytes)?;
    Ok(serde_json::from_slice(&bytes)?)
}
