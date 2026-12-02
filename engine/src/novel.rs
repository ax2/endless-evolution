use anyhow::{Context, Result, ensure};
use endless_evolution::{
    gateway::{self, OpenAi},
    store::Store,
    world::State,
};
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    env,
    path::{Path, PathBuf},
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const TITLE: &str = "潮源纪";
const STYLE: &str = "简体中文硬科幻长篇。第三人称限知，以观测员、档案员或当代可成立的视角交替叙述。前文明章节使用自然史叙事。语言克制，用感官、动作和具体工作写困难与抉择，保留章内起伏与章末余韵。沿用人名、地名和记录方式，不写剧情解释、摘要或数值清单。";
const SETTING: &str = "潮源、近邻、远星是首批天体，编号从零开始。粒子、细胞与遗传参数是架空模拟。游戏步是记账序号，天体观测台的模型日是展示标尺。知识、物料和运力受局部环境、能量与运输延迟约束。";
const TOKEN_LIMIT: u64 = 9_000;
const MIN_PROSE: usize = 2_400;
const MAX_PROSE: usize = 7_000;
const RANGE_LIMIT: u64 = 4_096;

const SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS chapter (
        id INTEGER PRIMARY KEY, first_tick INTEGER NOT NULL, last_tick INTEGER NOT NULL,
        periodic INTEGER NOT NULL, status TEXT NOT NULL, body TEXT, model TEXT,
        before_hash TEXT, after_hash TEXT, error TEXT);
    CREATE INDEX IF NOT EXISTS chapter_interval ON chapter(first_tick,last_tick);
    CREATE TABLE IF NOT EXISTS schedule (
        singleton INTEGER PRIMARY KEY CHECK(singleton=1),
        enabled INTEGER NOT NULL, minutes INTEGER NOT NULL, cursor INTEGER NOT NULL, due INTEGER NOT NULL);
    INSERT OR IGNORE INTO schedule VALUES(1,0,20,0,0);
    UPDATE schedule SET due=0 WHERE enabled=1 AND
        EXISTS(SELECT 1 FROM chapter WHERE status='running' AND periodic=1);
    UPDATE chapter SET status='error', error='E_NOVEL_INTERRUPTED' WHERE status='running';";

pub struct Novel {
    path: PathBuf,
    world: PathBuf,
    model: Option<String>,
}

#[derive(Serialize)]
struct Chapter {
    id: i64,
    first: u64,
    last: u64,
    periodic: bool,
    status: String,
    model: Option<String>,
    error: Option<String>,
    title: Option<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Draft {
    title: String,
    paragraphs: Vec<String>,
    continuity: String,
    references: Vec<u64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Range {
    first: u64,
    last: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Schedule {
    enabled: bool,
    minutes: u64,
}

impl Novel {
    pub fn open(directory: &Path, world: PathBuf) -> Result<Self> {
        let path = directory.join("novel.db");
        let db = Connection::open(&path)?;
        db.busy_timeout(Duration::from_secs(3))?;
        db.execute_batch(SCHEMA)?;
        let remote = if env::var("EE_NO_MODEL").as_deref() == Ok("1") {
            None
        } else {
            OpenAi::configured("EE_NOVEL_MODEL", gateway::NOVEL_MODEL)
        };
        let novel = Self {
            path,
            world,
            model: remote.as_ref().map(|remote| remote.model.clone()),
        };
        if let Some(remote) = remote {
            let worker = Self {
                path: novel.path.clone(),
                world: novel.world.clone(),
                model: None,
            };
            thread::Builder::new()
                .name("novel-editor".into())
                .spawn(move || {
                    loop {
                        if let Err(error) = worker.write_next(&remote) {
                            eprintln!("小说队列：{error}");
                        }
                        thread::sleep(Duration::from_secs(5));
                    }
                })?;
        }
        Ok(novel)
    }

    fn db(&self) -> Result<Connection> {
        let db = Connection::open(&self.path)?;
        db.busy_timeout(Duration::from_secs(3))?;
        Ok(db)
    }

    fn world(&self) -> Result<Store> {
        Store::open(&self.world, false)
    }

    pub fn index(&self, before: Option<i64>) -> Result<Value> {
        let db = self.db()?;
        let world = self.world()?;
        let State::Evolution(state) = world.current()? else {
            anyhow::bail!("E_EVOLUTION_REQUIRED");
        };
        let milestones = world.evolution_milestones(state.tick)?;
        let mut volumes = [true, false, false, false, false];
        for event in &milestones {
            let effect = &event["effect"];
            match effect["kind"].as_str() {
                Some("settlement_founded") => volumes[1] = true,
                Some("arrival") if effect["from"] != effect["to"] => volumes[2] = true,
                Some("survey") if effect["galaxy"] == 1 => volumes[3] = true,
                _ => {}
            }
        }
        let freight = state.logistics.as_ref().map(|f| f.summary());
        let setting = json!({"tick":state.tick,"scale":state.scale(),"facts":SETTING,
            "sites":state.planets.len(),
            "settlements":state.planets.iter().filter(|p|p.surface.as_ref().is_some_and(|s|s.settlement.is_some())).count(),
            "relay_sites":state.planets.iter().filter(|p|p.surface.as_ref().and_then(|s|s.settlement.as_ref()).is_some_and(|s|s.relay)).count(),
            "relief_spent":state.planets.iter().filter_map(|p|p.council.as_ref().map(|c|c.spent)).sum::<u64>(),
            "recovered_parts":state.planets.iter().filter_map(|p|p.recovery.as_ref().map(|r|r.produced)).sum::<u64>(),
            "ore_delivered":freight.as_ref().map_or(0,|f|f.received),
            "cross_galaxy_ore":freight.as_ref().map_or(0,|f|f.cross_galaxy),
            "returned_ore":freight.as_ref().map_or(0,|f|f.returned),
            "supply_adjusting":state.logistics.as_ref().map_or(0, |network| network.stations.iter()
                .filter(|station| station.supply.mode.restricted() || station.return_notice.is_some()).count()),
            "industry_adopting":state.planets.iter().filter(|p| p.lab.as_ref().is_some_and(|lab| lab.active.is_some())).count(),
            "colonies":state.planets.iter().filter(|p|!p.cells.is_empty() || p.surface.as_ref().is_some_and(|s|!s.bodies.is_empty())).count(),
            "rules":state.rules().split(';').next(),
            "latest":milestones.into_iter().take(6).collect::<Vec<_>>()
        });
        let (enabled, minutes, cursor, due) =
            db.query_row("SELECT enabled,minutes,cursor,due FROM schedule", [], |r| {
                Ok((
                    r.get::<_, bool>(0)?,
                    r.get::<_, u64>(1)?,
                    r.get::<_, u64>(2)?,
                    r.get::<_, u64>(3)?,
                ))
            })?;
        let mut stmt = db.prepare(
            "SELECT id,first_tick,last_tick,periodic,status,model,error,json_extract(body,'$.title')
             FROM chapter WHERE id < ?1 ORDER BY id DESC LIMIT 41",
        )?;
        let mut chapters = stmt
            .query_map([before.unwrap_or(i64::MAX)], |r| {
                Ok(Chapter {
                    id: r.get(0)?,
                    first: r.get(1)?,
                    last: r.get(2)?,
                    periodic: r.get(3)?,
                    status: r.get(4)?,
                    model: r.get(5)?,
                    error: r.get(6)?,
                    title: r.get(7)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let next = if chapters.len() > 40 {
            chapters.truncate(40);
            chapters.last().map(|chapter| chapter.id)
        } else {
            None
        };
        Ok(
            json!({"title":TITLE,"style":STYLE,"outline":outline(),"volumes":volumes,"setting":setting,
            "model":self.model,"minimum":MIN_PROSE,"maximum_range":RANGE_LIMIT,"chapters":chapters,
            "next":next,"schedule":{"enabled":enabled,"minutes":minutes,"cursor":cursor,"due":due}}),
        )
    }

    pub fn chapter(&self, id: i64) -> Result<Option<Value>> {
        let db = self.db()?;
        let row = db.query_row(
            "SELECT first_tick,last_tick,model,before_hash,after_hash,body FROM chapter WHERE id=?1 AND status='completed'",
            [id], |r| Ok((r.get::<_,u64>(0)?,r.get::<_,u64>(1)?,r.get::<_,String>(2)?,
                r.get::<_,String>(3)?,r.get::<_,String>(4)?,r.get::<_,String>(5)?)),
        ).optional()?;
        row.map(
            |(first, last, model, before, after, body)| -> Result<Value> {
                let chapter: Draft = serde_json::from_str(&body)?;
                Ok(
                    json!({"first":first,"last":last,"model":model,"before":before,"after":after,
                "length":prose_length(&chapter),"chapter":chapter}),
                )
            },
        )
        .transpose()
    }

    pub fn enqueue(&self, range: Range) -> Result<Value> {
        ensure!(self.model.is_some(), "E_NOVEL_MODEL");
        let head = self.world()?.current()?.revision();
        ensure!(
            range.first > 0
                && range.first <= range.last
                && range.last <= head
                && range.last - range.first < RANGE_LIMIT,
            "E_NOVEL_RANGE"
        );
        let mut db = self.db()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let previous = tx.query_row(
            "SELECT id FROM chapter WHERE first_tick=?1 AND last_tick=?2 AND status != 'error' ORDER BY id DESC LIMIT 1",
            params![range.first,range.last], |r|r.get::<_,i64>(0),
        ).optional()?;
        let id = if let Some(id) = previous {
            id
        } else {
            ensure!(!busy(&tx)?, "E_NOVEL_BUSY");
            enqueue(&tx, range.first, range.last, false)?
        };
        tx.commit()?;
        Ok(json!({"id":id}))
    }

    pub fn schedule(&self, schedule: Schedule) -> Result<Value> {
        ensure!(!schedule.enabled || self.model.is_some(), "E_NOVEL_MODEL");
        ensure!((15..=1440).contains(&schedule.minutes), "E_NOVEL_INTERVAL");
        let head = self.world()?.current()?.revision();
        self.db()?.execute(
            "UPDATE schedule SET cursor=CASE WHEN enabled=0 AND cursor=0 AND due=0 AND ?1 THEN ?3 ELSE cursor END,
             enabled=?1, minutes=?2, due=CASE WHEN ?1 THEN ?4 ELSE due END WHERE singleton=1",
            params![
                schedule.enabled,
                schedule.minutes,
                head,
                now() + 60 * schedule.minutes
            ],
        )?;
        Ok(json!({"enabled":schedule.enabled,"minutes":schedule.minutes}))
    }

    fn write_next(&self, remote: &OpenAi) -> Result<()> {
        let mut db = self.db()?;
        let world = self.world()?;
        let head = world.current()?.revision();
        let Some((id, first, last, periodic)) = claim(&mut db, head)? else {
            return Ok(());
        };
        let generate = || -> Result<(String, String, String, String)> {
            let evidence = world.novel_evidence(first, last)?;
            let mut preceding = db.prepare(
                "SELECT first_tick,last_tick,after_hash,json_extract(body,'$.continuity') FROM chapter
                 WHERE status='completed' AND last_tick < ?1 ORDER BY periodic DESC,last_tick DESC,id DESC LIMIT 40",
            )?;
            let continuity = preceding
                .query_map([first], |r| {
                    Ok((
                        r.get::<_, u64>(0)?,
                        r.get::<_, u64>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                    ))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            let mut selected: Vec<(u64, u64, String)> = Vec::new();
            for (start, end, hash, note) in continuity {
                if selected.iter().all(|(a, b, _)| end < *a || start > *b)
                    && world.event(end)?["after"] == hash
                {
                    selected.push((start, end, note));
                    if selected.len() == 8 {
                        break;
                    }
                }
            }
            selected.sort_by_key(|(start, _, _)| *start);
            let carry = selected
                .into_iter()
                .map(|(_, _, note)| note)
                .collect::<Vec<_>>();
            let prompt = prompt(&evidence, &carry);
            let tape = remote.respond(
                &prompt,
                draft_schema(),
                TOKEN_LIMIT,
                "low",
                Duration::from_secs(150),
            )?;
            let received = gateway::receive_openai(&tape, &prompt, TOKEN_LIMIT)?;
            let draft: Draft = serde_json::from_str(&received.content).context("E_NOVEL_FORMAT")?;
            check_draft(&draft, &evidence)?;
            Ok((
                serde_json::to_string(&draft)?,
                received.model,
                evidence["before"].as_str().context("E_NOVEL_CHAIN")?.into(),
                evidence["after"].as_str().context("E_NOVEL_CHAIN")?.into(),
            ))
        };
        let result = generate();
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if let Ok((body, model, before, after)) = result {
            tx.execute("UPDATE chapter SET status='completed',body=?2,model=?3,before_hash=?4,after_hash=?5 WHERE id=?1",
                params![id,body,model,before,after])?;
            if periodic {
                finish_period(&tx, first, last)?;
            }
        } else {
            // Error codes are intentionally stable and provider data never enters the queue log.
            tx.execute(
                "UPDATE chapter SET status='error',error='E_NOVEL_GENERATION' WHERE id=?1",
                [id],
            )?;
            if periodic {
                tx.execute(
                    "UPDATE schedule SET due=0 WHERE enabled=1 AND cursor=?1",
                    [first - 1],
                )?;
            }
        }
        tx.commit()?;
        Ok(())
    }
}

fn finish_period(tx: &Transaction<'_>, first: u64, last: u64) -> Result<()> {
    tx.execute(
        "UPDATE schedule SET cursor=?2,due=?3+minutes*60 WHERE cursor=?1",
        params![first - 1, last, now()],
    )?;
    Ok(())
}

fn outline() -> [(&'static str, &'static str); 5] {
    [
        (
            "潮下",
            "从复制、变异和协作走到可持续的多细胞谱系，关注局部环境与灭绝。",
        ),
        (
            "地表",
            "追踪聚落、学习和生产，围绕风暴、工具与可回收物料展开。",
        ),
        ("远岸", "跟随首批航路和迁徙，写延迟、错过与异地适应。"),
        ("群星", "记录跨星系网络、断线、重联与知识的分化。"),
        ("无尽", "为更远尺度保留卷目，由未来发生的事件决定内容。"),
    ]
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn busy(tx: &Transaction<'_>) -> Result<bool> {
    Ok(tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM chapter WHERE status IN ('queued','running'))",
        [],
        |row| row.get(0),
    )?)
}

fn enqueue(tx: &Transaction<'_>, first: u64, last: u64, periodic: bool) -> Result<i64> {
    tx.execute(
        "INSERT INTO chapter(first_tick,last_tick,periodic,status) VALUES(?1,?2,?3,'queued')",
        params![first, last, periodic],
    )?;
    Ok(tx.last_insert_rowid())
}

fn claim(db: &mut Connection, head: u64) -> Result<Option<(i64, u64, u64, bool)>> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let (enabled, cursor, due): (bool, u64, u64) =
        tx.query_row("SELECT enabled,cursor,due FROM schedule", [], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })?;
    if enabled && due > 0 && now() >= due && head > cursor && !busy(&tx)? {
        let interrupted = tx.query_row(
            "SELECT last_tick FROM chapter WHERE periodic=1 AND status='error' AND first_tick=?1
             ORDER BY id DESC LIMIT 1",[cursor+1], |row|row.get::<_,u64>(0),
        ).optional()?;
        let last = interrupted
            .filter(|&tick| tick <= head)
            .unwrap_or_else(|| head.min(cursor + RANGE_LIMIT));
        let existing = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM chapter WHERE first_tick=?1 AND last_tick=?2 AND status='completed')",
            params![cursor+1,last], |r|r.get::<_,bool>(0),
        )?;
        if !existing {
            enqueue(&tx, cursor + 1, last, true)?;
        } else {
            finish_period(&tx, cursor + 1, last)?;
        }
    }
    let job = tx.query_row("SELECT id,first_tick,last_tick,periodic FROM chapter WHERE status='queued' ORDER BY id LIMIT 1",
        [], |r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?)),
    ).optional()?;
    if let Some((id, _, _, _)) = job {
        tx.execute("UPDATE chapter SET status='running' WHERE id=?1", [id])?;
    }
    tx.commit()?;
    Ok(job)
}

fn draft_schema() -> Value {
    json!({"type":"object","additionalProperties":false,
        "required":["title","paragraphs","continuity","references"],
        "properties":{"title":{"type":"string"},"paragraphs":{"type":"array","items":{"type":"string"}},
            "continuity":{"type":"string"},"references":{"type":"array","items":{"type":"integer"}}}})
}

fn prompt(evidence: &Value, continuity: &[String]) -> String {
    format!(
        "写《{TITLE}》的一章。\n固定文风：{STYLE}\n基础设定：{SETTING}\n卷目与故事方向：{}\n\
        前序章节的虚构连续性：{}\n该区间的已提交模拟史料（prior 是起点前的大事）：{evidence}\n\
        只把本段史料中的事件写成实际发生的变化。保留模拟先后顺序；缺少里程碑时写局部生活、等待、\
        可观察的平静或资源限制。卷目仅用于定调，后续卷目事件不可提前发生。允许虚构人物、感官、\
        对话与微观细节，遵守当时能力，不改变任何模拟记录，不虚构真实实验数据或生物工程做法。\n\
        正文目标 3200 至 4300 个汉字，至少 2400 个汉字，分 12 至 28 个段落。\
        continuity 用 350 个汉字以内交代下章应保留的人物、地名、已知技术和伏笔。\
        references 用整数列出本章实际取材的 points 步号。没有 points 时只列区间起止步。\
        返回结构化字段 title、paragraphs、continuity、references。",
        json!(outline()),
        json!(continuity)
    )
}

fn prose_length(draft: &Draft) -> usize {
    draft
        .paragraphs
        .iter()
        .flat_map(|paragraph| paragraph.chars())
        .filter(|&c| ('\u{3400}'..='\u{9fff}').contains(&c))
        .count()
}

fn check_draft(draft: &Draft, evidence: &Value) -> Result<()> {
    ensure!(
        (1..=80).contains(&draft.title.trim().chars().count())
            && (8..=40).contains(&draft.paragraphs.len())
            && draft
                .paragraphs
                .iter()
                .all(|p| !p.trim().is_empty() && p.chars().count() <= 1300)
            && (MIN_PROSE..=MAX_PROSE).contains(&prose_length(draft))
            && (1..=500).contains(&draft.continuity.trim().chars().count()),
        "E_NOVEL_LENGTH"
    );
    let points = evidence["points"].as_array().context("E_NOVEL_CHAIN")?;
    ensure!(
        (1..=20).contains(&draft.references.len())
            && draft.references.iter().all(|tick| {
                if points.is_empty() {
                    evidence["first"] == *tick || evidence["last"] == *tick
                } else {
                    points.iter().any(|point| point["tick"] == *tick)
                }
            }),
        "E_NOVEL_REFERENCES"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn periodic_jobs_claim_committed_ranges_without_overlap() -> Result<()> {
        let mut db = Connection::open_in_memory()?;
        db.execute_batch(SCHEMA)?;
        db.execute("UPDATE schedule SET enabled=1,cursor=10,due=1", [])?;
        assert_eq!(claim(&mut db, 10)?, None);
        assert_eq!(claim(&mut db, 9010)?, Some((1, 11, 4106, true)));
        assert_eq!(claim(&mut db, 9010)?, None);
        {
            let tx = db.transaction()?;
            tx.execute("UPDATE chapter SET status='completed'", [])?;
            finish_period(&tx, 11, 4106)?;
            tx.commit()?;
        }
        db.execute("UPDATE schedule SET due=1", [])?;
        assert_eq!(claim(&mut db, 9010)?, Some((2, 4107, 8202, true)));
        Ok(())
    }

    #[test]
    fn structured_responses_must_supply_full_prose_and_period_references() -> Result<()> {
        let evidence = json!({"first":20,"last":30,"points":[{"tick":23}]});
        let mut draft = Draft {
            title: "潮汐".into(),
            paragraphs: vec!["海".repeat(300); 8],
            continuity: "上一个潮汐仍可在沉积层中找到".into(),
            references: vec![23],
        };
        let input = prompt(&evidence, &[]);
        let raw = json!({"status":"completed","model":"gpt-6.2-sol","usage":{"output_tokens":8100},
            "output":[{"type":"message","role":"assistant","content":[{"type":"output_text","text":serde_json::to_string(&draft)?}]}]});
        let tape = gateway::Tape::new("openai", &input, raw.to_string());
        let output = gateway::receive_openai(&tape, &input, TOKEN_LIMIT)?;
        check_draft(&serde_json::from_str(&output.content)?, &evidence)?;
        assert!(gateway::receive_openai(&tape, "unbound prompt", TOKEN_LIMIT).is_err());
        draft.references = vec![30];
        assert!(check_draft(&draft, &evidence).is_err());
        draft.references = vec![23];
        draft.paragraphs[0].clear();
        assert!(check_draft(&draft, &evidence).is_err());
        Ok(())
    }
}
