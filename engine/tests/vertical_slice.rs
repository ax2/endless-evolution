use anyhow::{Result, bail};
use endless_evolution::{
    body::{Action as BodyAction, Site},
    challenge::Action,
    commons::{Action as CommonsAction, Cargo, Knowledge},
    ecology::Ecology,
    evolution::Proposal,
    gateway::{self, Fixed, Ollama, Provider, Recording, Tape},
    regions::{Region, RegionId, RegionalWorld},
    store::{LabChapter, Store},
    validation,
    workshop::{Action as ShopAction, Design, Stage},
    world::{Snapshot, State, genome, hash},
};
use rusqlite::Connection;
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

struct Save(PathBuf);

#[test]
fn executable_with_no_arguments_starts_on_a_free_port_and_saves_beside_exe() -> Result<()> {
    use std::{
        io::{BufRead, BufReader},
        net::TcpListener,
        process::{Child, Command, Stdio},
        sync::mpsc,
    };
    struct Running(Child);
    impl Drop for Running {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    let scratch = Save::new();
    let portable = scratch.0.join("试玩副本");
    fs::create_dir(&portable)?;
    let binary = Path::new(env!("CARGO_BIN_EXE_endless-evolution"));
    let executable = portable.join(binary.file_name().unwrap());
    if fs::hard_link(binary, &executable).is_err() {
        fs::copy(binary, &executable)?;
    }
    let _busy_port = TcpListener::bind(("127.0.0.1", 7878)).ok();
    let mut child = Running(
        Command::new(executable)
            .env("EE_NO_BROWSER", "1")
            .env("EE_NO_MODEL", "1")
            .env("EE_TICK_MS", "1000")
            .current_dir(&scratch.0)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?,
    );
    let stdout = child.0.stdout.take().unwrap();
    let (send, receive) = mpsc::channel();
    std::thread::spawn(move || {
        let mut stdout = BufReader::new(stdout);
        let mut line = String::new();
        let _ = send.send(stdout.read_line(&mut line).map(|_| line));
        // Keep reading until the child exits, since it prints more startup lines.
        let _ = std::io::copy(&mut stdout, &mut std::io::sink());
    });
    let ready = receive.recv_timeout(Duration::from_secs(10))??;
    let url = ready
        .split_whitespace()
        .last()
        .expect("game prints launch address");
    assert!(url.starts_with("http://127.0.0.1:") && !url.contains(":7878/"));
    let agent = ureq::Agent::config_builder()
        .proxy(None)
        .timeout_global(Some(Duration::from_secs(5)))
        .build()
        .new_agent();
    let page = agent.get(url).call()?.body_mut().read_to_string()?;
    assert!(page.contains("世界概况") && page.contains("现场谱系"));
    assert!(page.contains("天体观测台"));
    assert!(page.contains("route-network") && page.contains("潮源纪"));
    assert!(page.contains("聚落互助"));
    assert!(page.contains("工业复产"));
    assert!(page.contains("星际原料转运"));
    let read = |route: &str| -> Result<Value> {
        let raw = agent
            .get(format!("{url}{route}"))
            .call()?
            .body_mut()
            .read_to_string()?;
        Ok(serde_json::from_str(&raw)?)
    };
    let genesis = read("api/evolution/frame/0")?;
    let novel = read("api/novel")?;
    assert_eq!(novel["title"], "潮源纪");
    assert_eq!(novel["minimum"], 2400);
    assert!(novel["model"].is_null());
    assert_eq!(novel["schedule"]["enabled"], false);
    let response = agent
        .post(format!("{url}api/novel/jobs"))
        .header("Content-Type", "application/json")
        .header("Origin", url.trim_end_matches('/'))
        .send(r#"{"first":1,"last":1}"#);
    assert!(matches!(response, Err(ureq::Error::StatusCode(400))));
    assert_eq!(genesis["state"]["tick"], genesis["observatory"]["tick"]);
    assert_eq!(genesis["observatory"]["sites"].as_array().unwrap().len(), 3);
    let ledger = &genesis["ledger"];
    let actual = [
        "substrate",
        "surface_and_life",
        "in_transit",
        "undiscovered",
    ]
    .iter()
    .map(|key| ledger[*key].as_u64().unwrap())
    .sum::<u64>();
    assert_eq!(ledger["expected_material"], actual);
    let earth = read("api/evolution/orbit/earth")?;
    assert_eq!(earth["points"].as_array().unwrap().len(), 73);
    let samples = read("api/evolution/series/0/0")?;
    assert_eq!(samples["points"].as_array().unwrap().len(), 1);
    assert_eq!(samples["points"][0]["tick"], 0);
    assert_eq!(samples["points"][0]["site"]["cells"], 1);
    let image = agent
        .get(format!("{url}earth-blue-marble.jpg"))
        .call()?
        .body_mut()
        .read_to_vec()?;
    assert!(image.starts_with(&[0xff, 0xd8, 0xff]) && image.len() > 10_000);
    let clock = || -> Result<u64> {
        let raw = agent
            .get(format!("{url}api/evolution"))
            .call()?
            .body_mut()
            .read_to_string()?;
        Ok(serde_json::from_str::<Value>(&raw)?["state"]["tick"]
            .as_u64()
            .unwrap())
    };
    let before = clock()?;
    std::thread::sleep(Duration::from_millis(2100));
    assert!(clock()? > before);
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while read("api/novel")?["setting"]["rules"] != "evolution.v9" {
        assert!(
            std::time::Instant::now() < deadline,
            "workshop learning migration did not commit"
        );
        std::thread::sleep(Duration::from_millis(100));
    }
    assert_eq!(read("api/evolution")?["freight"]["received"], 0);
    assert_eq!(read("api/evolution")?["freight"]["returned"], 0);
    assert_eq!(
        read("api/evolution")?["state"]["logistics"]["supply_enabled"],
        true
    );
    assert!(portable.join("saves/biosphere.db").is_file());
    assert_eq!(
        read("api/evolution")?["state"]["design_signals"],
        serde_json::json!([])
    );
    let bay = agent
        .get(format!("{url}bay"))
        .call()?
        .body_mut()
        .read_to_string()?;
    assert!(bay.contains("双湾复苏"));
    let status = agent
        .get(format!("{url}api/session"))
        .call()?
        .body_mut()
        .read_to_string()?;
    assert_eq!(
        serde_json::from_str::<Value>(&status)?["state"]["world"]["revision"],
        0
    );
    assert!(portable.join("saves/bay-1.db").is_file());
    assert!(!scratch.0.join("saves").exists());
    Ok(())
}

#[test]
fn single_world_reaches_a_second_star_without_actions_and_replays_its_lineage() -> Result<()> {
    use std::collections::BTreeMap;
    let save = Save::new();
    let mut store = Store::create_evolution(&save.db())?;
    assert_eq!(
        store.current()?.digest(),
        "10bc500b13e6a25f09c10fcc1842fa3c67c64a6807d71b0a07575658fed8b6fc"
    );
    let mut ancestors = BTreeMap::from([(1u64, None)]);
    let mut launch = [None; 2];
    let mut arrival = [None; 2];
    let mut descendant = None;
    let mut remote_birth = None;
    for tick in 1..=1600 {
        let State::Evolution(world) = store.evolve(None)? else {
            unreachable!()
        };
        let event = store.event(tick)?;
        for effect in event["delta"]["turn"]["effects"].as_array().unwrap() {
            let id = effect["id"].as_u64();
            match effect["kind"].as_str().unwrap() {
                "birth" => {
                    let id = id.unwrap();
                    let parent = effect["parent"].as_u64().unwrap();
                    assert!(ancestors.contains_key(&parent));
                    assert_eq!(ancestors.insert(id, Some(parent)), None);
                    if effect["planet"] == 2 {
                        descendant.get_or_insert((tick, id));
                    }
                    let site = effect["planet"].as_u64().unwrap() as usize;
                    if world.planets[site].galaxy > 0 {
                        remote_birth.get_or_insert((tick, id));
                    }
                }
                "departure" => {
                    let from = effect["from"].as_u64().unwrap() as usize;
                    if from < launch.len() {
                        launch[from].get_or_insert((tick, id.unwrap()));
                    }
                }
                "arrival" => {
                    let from = effect["from"].as_u64().unwrap() as usize;
                    if from < arrival.len() {
                        arrival[from].get_or_insert((tick, id.unwrap()));
                    }
                }
                _ => {}
            }
        }
        if tick == 32 {
            drop(store);
            store = Store::open(&save.db(), true)?;
        }
        if remote_birth.is_some() {
            break;
        }
    }
    let (launched, aboard) = launch[0].expect("launch from home");
    let (landed, passenger) = arrival[0].expect("first landing");
    assert_eq!((landed, passenger), (launched + 5, aboard));
    let (launched, aboard) = launch[1].expect("launch from second planet");
    let (landed, passenger) = arrival[1].expect("interstellar landing");
    assert_eq!((landed, passenger), (launched + 12, aboard));
    let (born, mut cell) = descendant.expect("a descendant must reproduce after landing");
    assert!(born >= landed);
    let mut from_passenger = false;
    while let Some(parent) = ancestors[&cell] {
        from_passenger |= parent == passenger;
        cell = parent;
    }
    assert!(from_passenger);
    assert_eq!(cell, 1);
    let head = store.current()?;
    assert_eq!(store.recover()?, head);
    let (far_tick, mut far_cell) = remote_birth.expect("lineage advances to a second galaxy");
    while let Some(parent) = ancestors[&far_cell] {
        far_cell = parent;
    }
    assert_eq!(far_cell, 1);
    eprintln!(
        "interstellar arrival at {landed}; first local birth at {born}; intergalactic birth at {far_tick}"
    );
    Ok(())
}

#[test]
fn surface_model_trial_binds_environment_and_ancestry() -> Result<()> {
    let save = Save::new();
    let mut store = Store::create_biosphere(&save.db())?;
    let State::Evolution(world) = store.current()? else {
        unreachable!()
    };
    let context = world.research().unwrap();
    assert!(context.surface.is_some());
    let response = json!({"model":"surface-fixture","done":true,"done_reason":"stop","eval_count":15,
        "message":{"content":json!({"trait":"adhesion","delta":1}).to_string()}});
    let tape = Tape::new("ollama", &context.prompt(), response.to_string());
    let response_hash = tape.response_hash.clone();
    store.evolve(Some(Proposal { context, tape }))?;
    store.evolve(None)?;
    store.evolve(None)?;
    let assessment = store.event(1)?;
    let birth = store.event(3)?;
    assert!(
        assessment["delta"]["turn"]["effects"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["kind"] == "assessed" && e["improves"] == true)
    );
    assert!(
        birth["delta"]["turn"]["effects"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["kind"] == "birth" && e["response_hash"] == response_hash)
    );
    assert_eq!(store.current()?, store.recover()?);
    Ok(())
}

#[test]
fn biosphere_migrates_at_committed_ticks_and_replays_all_surface_rules() -> Result<()> {
    use endless_evolution::evolution::{
        INDUSTRY_RULES, LEARNING_RULES, LOGISTICS_RULES, RECOVERY_RULES, RELIEF_RULES,
        RETURN_RULES, SUPPLY_RULES, SURFACE_RULES,
    };
    let save = Save::new();
    let path = save.db();
    let mut store = Store::create_biosphere(&path)?;
    for _ in 0..555 {
        store.evolve(None)?;
    }
    let legacy = store.current()?;
    assert_eq!(legacy.rules(), SURFACE_RULES);
    let upgraded = store.evolve_with_industry(None, true)?;
    assert_eq!(upgraded.rules(), INDUSTRY_RULES);
    assert_eq!(store.evolution_frame(556)?.unwrap(), upgraded);
    assert_eq!(store.event(556)?["before"], legacy.digest());
    let mut serviced = false;
    let mut recycled = false;
    for tick in 557..=1400 {
        store.evolve_with_industry(None, true)?;
        let event = store.event(tick)?;
        for effect in event["delta"]["turn"]["effects"].as_array().unwrap() {
            serviced |= effect["kind"] == "equipment_serviced";
            recycled |= effect["kind"] == "scrap_recycled";
        }
    }
    assert!(serviced && recycled);
    let evidence = store.novel_evidence(540, 600)?;
    assert_eq!(evidence["after"], store.event(600)?["after"]);
    assert_eq!(evidence["counts"]["maintenance_introduced"], 1);
    assert!(
        evidence["prior"]
            .as_array()
            .unwrap()
            .iter()
            .all(|point| point["tick"].as_u64().unwrap() < 540)
    );
    let pre_charter = store.current()?;
    let charter = store.evolve_latest(None)?;
    assert_eq!(charter.rules(), RELIEF_RULES);
    assert_eq!(store.event(1401)?["before"], pre_charter.digest());
    assert_eq!(store.evolution_frame(1401)?.unwrap(), charter);
    for _ in 0..440 {
        store.evolve(None)?;
    }
    let evidence = store.novel_evidence(1401, 1841)?;
    assert_eq!(evidence["counts"]["relief_introduced"], 1);
    assert!(evidence["counts"]["relief_decided"].as_u64().unwrap_or(0) > 0);
    let before_recovery = store.current()?;
    let recycled = store.evolve_latest(None)?;
    assert_eq!(recycled.rules(), RECOVERY_RULES);
    assert_eq!(store.event(1842)?["before"], before_recovery.digest());
    assert_eq!(store.evolution_frame(1842)?.unwrap(), recycled);
    for _ in 0..280 {
        store.evolve(None)?;
    }
    let evidence = store.novel_evidence(1842, 2122)?;
    assert_eq!(evidence["counts"]["recovery_introduced"], 1);
    assert!(
        evidence["counts"]["recovery_completed"]
            .as_u64()
            .unwrap_or(0)
            > 0
    );
    let before_logistics = store.current()?;
    let migrated = store.evolve_latest(None)?;
    assert_eq!(migrated.rules(), LOGISTICS_RULES);
    assert_eq!(store.event(2123)?["before"], before_logistics.digest());
    assert_eq!(store.evolution_frame(2123)?.unwrap(), migrated);
    for _ in 0..420 {
        store.evolve(None)?;
    }
    let evidence = store.novel_evidence(2123, 2543)?;
    assert_eq!(evidence["counts"]["logistics_introduced"], 1);
    assert!(evidence["counts"]["ore_delivered"].as_u64().unwrap_or(0) > 0);
    let before_returns = store.current()?;
    let returned = store.evolve_latest(None)?;
    assert_eq!(returned.rules(), RETURN_RULES);
    assert_eq!(store.event(2544)?["before"], before_returns.digest());
    assert_eq!(store.evolution_frame(2544)?.unwrap(), returned);
    for _ in 0..280 {
        store.evolve(None)?;
    }
    let evidence = store.novel_evidence(2544, 2824)?;
    assert_eq!(evidence["counts"]["freight_returns_introduced"], 1);
    let before_supply = store.current()?;
    let planned = store.evolve_latest(None)?;
    assert_eq!(planned.rules(), SUPPLY_RULES);
    assert_eq!(store.event(2825)?["before"], before_supply.digest());
    assert_eq!(store.evolution_frame(2825)?.unwrap(), planned);
    for _ in 0..360 {
        store.evolve(None)?;
    }
    let evidence = store.novel_evidence(2825, 3185)?;
    assert_eq!(evidence["counts"]["supply_planning_introduced"], 1);
    assert!(
        evidence["counts"]["supply_plan_changed"]
            .as_u64()
            .unwrap_or(0)
            > 0
    );
    let before_learning = store.current()?;
    let learning = store.evolve_latest(None)?;
    assert_eq!(learning.rules(), LEARNING_RULES);
    assert_eq!(store.event(3186)?["before"], before_learning.digest());
    assert_eq!(store.evolution_frame(3186)?.unwrap(), learning);
    for _ in 0..360 {
        store.evolve_latest(None)?;
    }
    let evidence = store.novel_evidence(3186, 3546)?;
    assert_eq!(evidence["counts"]["industry_learning_introduced"], 1);
    for kind in [
        "industry_trial_started",
        "industry_benchmark",
        "industry_adopted",
        "industry_design_received",
    ] {
        assert!(
            evidence["counts"][kind].as_u64().unwrap_or(0) > 0,
            "missing {kind}"
        );
    }
    drop(store);
    let mut store = Store::open(&path, true)?;
    assert_eq!(store.recover()?.digest(), store.current()?.digest());
    Ok(())
}

#[test]
fn biosphere_bodies_industrialize_and_support_interstellar_exchange() -> Result<()> {
    let save = Save::new();
    let mut store = Store::create_biosphere(&save.db())?;
    let mut first = std::collections::BTreeMap::new();
    let mut transfers = std::collections::BTreeMap::new();
    let mut received = std::collections::BTreeSet::new();
    let mut weathered = false;
    let mut repaired = false;
    let mut cross_galaxy = false;
    let mut received_blueprints = std::collections::BTreeMap::new();
    let mut received_orders = std::collections::BTreeSet::new();
    let mut calibrated = std::collections::BTreeSet::new();
    let mut improved_industry = false;
    for tick in 1..=2400 {
        let State::Evolution(world) = store.evolve(None)? else {
            unreachable!()
        };
        let event = store.event(tick)?;
        for effect in event["delta"]["turn"]["effects"].as_array().unwrap() {
            let kind = effect["kind"].as_str().unwrap();
            let site = effect["planet"].as_u64().unwrap_or(u64::MAX);
            first.entry((site, kind.to_string())).or_insert(tick);
            weathered |= kind == "body_weathered";
            repaired |= kind == "body_repaired";
            if kind == "transfer_sent" || kind == "transfer_arrived" {
                let transfer = &effect["transfer"];
                let key = serde_json::to_string(transfer)?;
                let from = transfer["from"].as_u64().unwrap() as usize;
                let to = transfer["to"].as_u64().unwrap() as usize;
                let freight = transfer["freight"].as_str().unwrap();
                if kind == "transfer_sent" {
                    let distance = if from < to {
                        world.planets[to].distance
                    } else {
                        world.planets[from].distance
                    };
                    let expected = if freight == "parts" {
                        distance
                    } else {
                        distance.div_ceil(2)
                    };
                    if !freight.starts_with("order_") {
                        assert!(received_orders.remove(&(to, from, format!("order_{freight}"))));
                    }
                    assert_eq!(
                        transfer["arrives"].as_u64().unwrap(),
                        tick + u64::from(expected)
                    );
                    assert_eq!(transfer["units"], if freight == "parts" { 2 } else { 0 });
                    assert!(transfers.insert(key, tick).is_none());
                } else {
                    assert!(transfers.remove(&key).unwrap() < tick);
                    assert_eq!(transfer["arrives"].as_u64().unwrap(), tick);
                    if freight.starts_with("order_") {
                        assert!(received_orders.insert((from, to, freight.to_string())));
                    } else {
                        received.insert(freight.to_string());
                    }
                    if freight == "blueprint" {
                        received_blueprints.insert(to as u64, tick);
                    }
                }
            }
            if kind == "blueprint_trial" {
                assert!(received_blueprints[&site] <= tick);
                if effect["pass"] == 2 {
                    calibrated.insert(site);
                }
            }
            if kind == "settlement_founded" {
                let founder = effect["body"].as_u64().unwrap();
                let surface = world.planets[site as usize].surface.as_ref().unwrap();
                let body = surface.bodies.iter().find(|b| b.id == founder).unwrap();
                assert!(body.parent.is_some() && body.age >= 3 && body.armor > 0);
            }
            if kind == "part_made" && effect["work"] == 2 {
                assert!(calibrated.contains(&site));
                improved_industry = true;
            }
            if kind == "arrival" {
                let to = effect["to"].as_u64().unwrap() as usize;
                cross_galaxy |= world.planets[to].galaxy > 0;
                let from = effect["from"].as_u64().unwrap();
                assert!(first.contains_key(&(from, "facility".into())));
            }
        }
        if tick == 100 {
            drop(store);
            store = Store::open(&save.db(), true)?;
        }
        if cross_galaxy && received.len() == 2 && repaired && weathered && improved_industry {
            break;
        }
    }
    let required = |name: &str| {
        *first
            .get(&(0, name.to_string()))
            .unwrap_or_else(|| panic!("home never reached {name}, got {first:?}"))
    };
    let formed = required("body_formed");
    let bud = required("body_budded");
    let founded = required("settlement_founded");
    let workshop = required("workshop_built");
    let launch = required("facility");
    let relay = required("relay_built");
    assert!(
        formed < bud && bud <= founded && founded < workshop && workshop < launch && launch < relay
    );
    assert!(repaired && weathered);
    assert!(cross_galaxy, "seed never passed the next galaxy: {first:?}");
    assert_eq!(received.len(), 2, "observed delivered freight types");
    assert!(
        improved_industry,
        "no imported blueprint improved local production"
    );
    let head = store.current()?;
    assert_eq!(store.recover()?, head);
    let marks = store.evolution_milestones(head.revision())?;
    let frame = store
        .evolution_frame(formed)?
        .expect("first organism checkpoint");
    assert_eq!(
        frame.digest(),
        store.event(formed)?["after"].as_str().unwrap()
    );
    assert!(store.evolution_frame(0)?.is_some());
    assert!(store.evolution_frame(head.revision() + 1)?.is_none());
    assert!(
        marks
            .iter()
            .any(|row| row["tick"] == formed && row["effect"]["kind"] == "body_formed")
    );
    eprintln!(
        "body {formed}; bud {bud}; settlement {founded}; workshop {workshop}; port {launch}; relay {relay}; tick {}",
        head.revision()
    );
    Ok(())
}

#[test]
fn evolution_checks_actual_http_reply_and_records_one_heritable_edit() -> Result<()> {
    let save = Save::new();
    let mut store = Store::create_evolution(&save.db())?;
    let State::Evolution(world) = store.current()? else {
        unreachable!()
    };
    let context = world.research().unwrap();
    let allowed = context.schema();
    assert!(
        allowed["anyOf"]
            .as_array()
            .unwrap()
            .iter()
            .all(|choice| choice["properties"]["delta"]["enum"] == json!([1]))
    );
    let server = tiny_http::Server::http("127.0.0.1:0").map_err(|e| anyhow::anyhow!("{e}"))?;
    let port = server.server_addr().to_ip().unwrap().port();
    let fixture = std::thread::spawn(move || {
        let mut req = server.recv().unwrap();
        assert_eq!(req.url(), "/api/chat");
        let mut raw = String::new();
        req.as_reader().read_to_string(&mut raw).unwrap();
        let request: Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(request["format"], allowed);
        assert_eq!(request["model"], "test-fixture");
        let response = json!({"model":"test-fixture", "done":true, "done_reason":"stop","eval_count":13,
            "message":{"content":json!({"trait":"uptake","delta":1}).to_string()}});
        req.respond(tiny_http::Response::from_string(response.to_string()))
            .unwrap();
    });
    let model = Ollama {
        model: "test-fixture".to_string(),
        port,
        timeout: Duration::from_secs(4),
    };
    let tape = model.complete(&context.prompt(), context.schema())?;
    fixture.join().unwrap();
    let response_hash = tape.response_hash.clone();
    store.advance()?;
    store.evolve(Some(Proposal { context, tape }))?;
    assert!(
        store.event(2)?["delta"]["turn"]["effects"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["kind"] == "assessed" && e["improves"] == true)
    );
    let mut assisted = Vec::new();
    for tick in 3..=10 {
        store.evolve(None)?;
        let event = store.event(tick)?;
        for effect in event["delta"]["turn"]["effects"].as_array().unwrap() {
            if effect["model_assisted"] == true {
                assisted.push(effect.clone());
            }
        }
    }
    assert_eq!(assisted.len(), 1);
    assert_eq!(assisted[0]["genome"]["uptake"], 2);
    assert_eq!(assisted[0]["response_hash"], response_hash);
    assert_eq!(store.recover()?, store.current()?);
    Ok(())
}

#[test]
fn workshop_provenance_and_production_have_distinct_committed_stages() -> Result<()> {
    use ShopAction::*;
    let save = Save::new();
    let mut db = Store::create_workshop(&save.db())?;
    let initial = db.current()?;
    assert!(
        db.play_workshop_turn(&initial.digest(), Reserve(Design::Pulse))
            .is_err()
    );
    assert!(
        db.play_workshop_turn(&initial.digest(), Replicate(Design::Pulse))
            .is_err()
    );
    assert_eq!(db.current()?, initial);
    let first = db.play_workshop_turn(&initial.digest(), Trial(Design::Pulse))?;
    assert_eq!(
        db.event(1)?["delta"]["turn"]["effects"][0]["measurement"]["candidate_error"],
        5
    );
    let shipment = db.play_workshop_turn(&first.digest(), Order)?;
    assert!(db.play_workshop_turn(&first.digest(), Order).is_err());
    let replication = db.play_workshop_turn(&shipment.digest(), Replicate(Design::Pulse))?;
    let State::Workshop(snapshot) = &replication else {
        panic!("expected workshop")
    };
    assert_eq!(snapshot.transit.as_ref().unwrap().due, 4);
    assert_eq!(snapshot.stock.plates, 3);
    assert_eq!(snapshot.evidence[0].replication.unwrap().control_error, 9);
    assert!(!snapshot.evidence[0].qualified);
    let ready = db.play_workshop_turn(&replication.digest(), Calibrate(Design::Pulse))?;
    let State::Workshop(snapshot) = &ready else {
        panic!("expected workshop")
    };
    assert_eq!(
        (snapshot.stock.plates, snapshot.stock.boards, snapshot.scrap),
        (8, 3, 3)
    );
    assert!(snapshot.transit.is_none() && snapshot.evidence[0].qualified);
    let placed = db.play_workshop_turn(&ready.digest(), Reserve(Design::Pulse))?;
    let State::Workshop(snapshot) = &placed else {
        panic!("expected workshop")
    };
    assert_eq!(snapshot.job.as_ref().unwrap().stage, Stage::Reserved);
    assert!(db.play_workshop_turn(&placed.digest(), Inspect).is_err());
    let started = db.play_workshop_turn(&placed.digest(), Observe)?;
    let State::Workshop(snapshot) = &started else {
        panic!("expected workshop")
    };
    assert_eq!(snapshot.job.as_ref().unwrap().stage, Stage::Assembling);
    let assembled = db.play_workshop_turn(&started.digest(), Observe)?;
    let State::Workshop(snapshot) = &assembled else {
        panic!("expected workshop")
    };
    assert_eq!(snapshot.job.as_ref().unwrap().stage, Stage::AwaitingQc);
    assert_eq!(snapshot.scrap, 4);
    assert!(snapshot.device.is_none());
    let inspected = db.play_workshop_turn(&assembled.digest(), Inspect)?;
    let launch = db.play_workshop_turn(&inspected.digest(), Launch)?;
    let State::Workshop(launched) = &launch else {
        panic!("expected workshop")
    };
    assert_eq!(
        (launched.work, launched.device.as_ref().unwrap().charge),
        (6, 5)
    );
    let first_station = db.play_workshop_turn(&launch.digest(), Observe)?;
    let State::Workshop(one) = &first_station else {
        panic!("expected workshop")
    };
    assert_eq!((one.work, one.device.as_ref().unwrap().readings), (6, 1));
    let last = db.play_workshop_turn(&first_station.digest(), Observe)?;
    let State::Workshop(done) = &last else {
        panic!("expected workshop")
    };
    assert_eq!(done.outcome(), "won");
    assert_eq!(
        (done.work, done.heat, done.device.as_ref().unwrap().charge),
        (6, 17, 1)
    );
    drop(db);
    assert_eq!(Store::open(&save.db(), false)?.recover()?, last);
    Ok(())
}

#[test]
fn workshop_cancellation_and_underpowered_deployment_have_measurable_costs() -> Result<()> {
    use ShopAction::*;
    for (charge_choice, outcome, reading_count) in [(Launch, "won", 2), (LaunchLean, "lost", 1)] {
        let save = Save::new();
        let mut db = Store::create_workshop(&save.db())?;
        let design = Design::Buffer;
        let mut state = db.current()?;
        for action in [
            Trial(design),
            Order,
            Replicate(design),
            Calibrate(design),
            Reserve(design),
            Cancel,
        ] {
            state = db.play_workshop_turn(&state.digest(), action)?;
        }
        let State::Workshop(cancelled) = &state else {
            panic!("expected workshop")
        };
        assert_eq!(
            (
                cancelled.stock.plates,
                cancelled.stock.boards,
                cancelled.work,
                cancelled.scrap
            ),
            (8, 3, 16, 3)
        );
        assert!(cancelled.job.is_none());
        for action in [
            Reserve(design),
            Observe,
            Observe,
            Inspect,
            charge_choice,
            Observe,
            Observe,
        ] {
            state = db.play_workshop_turn(&state.digest(), action)?;
        }
        let State::Workshop(done) = &state else {
            panic!("expected workshop")
        };
        let device = done.device.as_ref().unwrap();
        assert_eq!(
            (done.shift, done.outcome(), device.readings),
            (13, outcome, reading_count)
        );
        assert_eq!((device.material.plates, device.material.boards), (5, 1));
        assert_eq!(
            u16::from(done.work) + u16::from(done.heat) + u16::from(device.charge),
            24
        );
        assert_eq!(done.stock.plates + done.scrap + device.material.plates, 11);
        assert_eq!(done.stock.boards + device.material.boards, 3);
        assert_eq!(db.recover()?, state);
    }
    Ok(())
}

#[test]
fn workshop_replay_rejects_changed_measurements() -> Result<()> {
    let save = Save::new();
    let mut db = Store::create_workshop(&save.db())?;
    db.play_workshop_turn(&db.current()?.digest(), ShopAction::Trial(Design::Buffer))?;
    let mut raw = db.event(1)?["delta"].clone();
    raw["turn"]["effects"][0]["measurement"]["candidate_error"] = json!(1);
    Connection::open(save.db())?.execute(
        "UPDATE event SET delta=?1 WHERE revision=1",
        [raw.to_string()],
    )?;
    assert!(
        db.recover()
            .unwrap_err()
            .to_string()
            .contains("committed production")
    );
    Ok(())
}

#[test]
fn commons_distinguishes_delivery_practice_and_authorized_relief() -> Result<()> {
    use CommonsAction::*;
    let save = Save::new();
    let mut db = Store::create_commons(&save.db())?;
    let initial = db.current()?;
    let State::Commons(opening) = &initial else {
        panic!("expected commons scenario")
    };
    let (declined, turn) = opening.preview(Charter)?;
    assert!(!declined.charter);
    assert_eq!(
        serde_json::to_value(turn)?["effects"][0]["reason"],
        "need_report"
    );
    assert_eq!(db.current()?, initial);
    let first = db.play_commons_turn(&initial.digest(), Teach)?;
    let State::Commons(sent) = &first else {
        panic!("expected commons scenario")
    };
    assert_eq!(sent.villages[1].knowledge, Knowledge::Unknown);
    assert_eq!(sent.in_transit[0].kind, Cargo::Lesson);
    assert_eq!(sent.in_transit[0].due_day, 2);
    let second = db.play_commons_turn(&first.digest(), Charter)?;
    let State::Commons(learned) = &second else {
        panic!("expected commons scenario")
    };
    assert_eq!(
        (
            learned.granary,
            learned.villages[1].grain,
            learned.villages[1].field
        ),
        (3, 0, 15)
    );
    assert_eq!(learned.villages[1].knowledge, Knowledge::Practiced);
    let events = db.event(2)?["delta"]["turn"]["effects"].clone();
    let events = events.as_array().unwrap();
    assert_eq!(events[0]["kind"], "arrival");
    assert!(events.iter().any(|event| event["kind"] == "practice"));
    let third = db.play_commons_turn(&second.digest(), Observe)?;
    let State::Commons(dispatch) = &third else {
        panic!("expected commons scenario")
    };
    assert_eq!(
        (
            dispatch.granary,
            dispatch.delivered_relief,
            dispatch.villages[1].field
        ),
        (1, 0, 13)
    );
    assert!(
        dispatch
            .in_transit
            .iter()
            .any(|s| s.kind == Cargo::Relief && s.due_day == 4)
    );
    let fourth = db.play_commons_turn(&third.digest(), Observe)?;
    let State::Commons(arrival) = &fourth else {
        panic!("expected commons scenario")
    };
    assert_eq!(
        (arrival.delivered_relief, arrival.villages[1].grain),
        (2, 2)
    );
    assert!(db.play_commons_turn(&third.digest(), Observe).is_err());
    drop(db);
    assert_eq!(Store::open(&save.db(), false)?.recover()?, fourth);
    Ok(())
}

#[test]
fn commons_winning_routes_conserve_grain_and_observation_has_meal_shortage() -> Result<()> {
    use CommonsAction::*;
    for (choices, outcome, missed) in [
        (
            [Teach, Charter, Observe, Observe, Observe, Observe],
            "won",
            0,
        ),
        ([Gift, Teach, Charter, Observe, Observe, Observe], "won", 0),
        ([Observe; 6], "lost", 7),
    ] {
        let save = Save::new();
        let mut db = Store::create_commons(&save.db())?;
        for choice in choices {
            let state = db.play_commons_turn(&db.current()?.digest(), choice)?;
            let State::Commons(world) = state else {
                panic!("expected commons scenario")
            };
            let farms = world
                .villages
                .iter()
                .map(|v| u16::from(v.field) + u16::from(v.grain))
                .sum::<u16>();
            let in_transit = world
                .in_transit
                .iter()
                .filter(|s| matches!(s.kind, Cargo::Gift | Cargo::Relief))
                .map(|s| u16::from(s.amount))
                .sum::<u16>();
            assert_eq!(
                farms + in_transit + u16::from(world.granary) + u16::from(world.consumed),
                57
            );
        }
        let final_state = db.recover()?;
        let State::Commons(world) = &final_state else {
            panic!("expected commons scenario")
        };
        assert_eq!(world.outcome(), outcome);
        assert_eq!(world.villages[1].missed, missed);
        assert!(
            db.play_commons_turn(&final_state.digest(), Observe)
                .is_err()
        );
    }
    Ok(())
}

#[test]
fn commons_detects_a_forged_vote_during_replay() -> Result<()> {
    let save = Save::new();
    let mut db = Store::create_commons(&save.db())?;
    db.play_commons_turn(&db.current()?.digest(), CommonsAction::Charter)?;
    let mut delta = db.event(1)?["delta"].clone();
    delta["turn"]["effects"][0]["reason"] = json!("consent");
    Connection::open(save.db())?.execute(
        "UPDATE event SET delta=?1 WHERE revision=1",
        [delta.to_string()],
    )?;
    assert!(
        db.recover()
            .unwrap_err()
            .to_string()
            .contains("committed decision")
    );
    Ok(())
}

#[test]
fn bay_experiments_replay_distinct_migration_and_conserve_material() -> Result<()> {
    let source_save = Save::new();
    let mut source = Store::create_challenge(&source_save.db())?;
    let first = source.play_turn(&source.current()?.digest(), Action::Observe)?;
    let main = source.play_turn(&first.digest(), Action::Observe)?;
    for (actions, expected, first_move, east_cells, east_stock) in [
        ([Action::Observe; 3], "lost", 2, 4, 2),
        (
            [Action::CloseLink, Action::Observe, Action::Observe],
            "won",
            3,
            2,
            12,
        ),
    ] {
        let save = Save::new();
        assert!(
            source
                .fork_experiment(&save.db(), LabChapter::Body, 1, 1, &first.digest())
                .is_err()
        );
        assert!(!save.db().exists());
        let mut fork =
            source.fork_experiment(&save.db(), LabChapter::Bay, 1, 1, &first.digest())?;
        assert_eq!(fork.branch_origin()?.chapter, LabChapter::Bay);
        assert_eq!(fork.branch_origin()?.hash, first.digest());
        assert_eq!(fork.event(1)?, source.event(1)?);
        for action in actions {
            let state = fork.play_turn(&fork.current()?.digest(), action)?;
            let State::Challenge(challenge) = state else {
                panic!("expected bay challenge")
            };
            assert_eq!(
                challenge.world.regions.values().map(material).sum::<u128>(),
                36
            );
        }
        let history = fork.bay_history()?;
        let first = history
            .iter()
            .find(|point| {
                point
                    .event
                    .as_ref()
                    .is_some_and(|event| event.tick.migration.is_some())
            })
            .unwrap();
        assert_eq!(first.turn, first_move);
        let east = &history.last().unwrap().state.world.regions[&RegionId::East];
        assert_eq!((east.cells.len(), east.substrate), (east_cells, east_stock));
        assert_eq!(history.last().unwrap().state.outcome(), expected);
        let head = fork.current()?;
        drop(fork);
        assert_eq!(Store::open(&save.db(), false)?.recover()?, head);
    }
    assert_eq!(source.recover()?, main);
    Ok(())
}

#[test]
fn body_branches_inherit_the_exact_prefix_and_diverge_independently() -> Result<()> {
    use BodyAction::*;
    let main_save = Save::new();
    let left_save = Save::new();
    let right_save = Save::new();
    let mut main = Store::create_body(&main_save.db())?;
    for _ in 0..3 {
        main.play_body_turn(&main.current()?.digest(), Observe)?;
    }
    let original = main.current()?;
    let history = main.body_history()?;
    let checkpoint = &history[2];
    assert_eq!(checkpoint.state.turn, 2);
    assert!(checkpoint.state.bodies[0].shell == 2);

    let mut left = main.fork_body(&left_save.db(), 1, 2, &checkpoint.hash)?;
    let mut right = main.fork_body(&right_save.db(), 1, 2, &checkpoint.hash)?;
    assert_eq!(left.branch_origin()?, right.branch_origin()?);
    assert_eq!(left.branch_origin()?.hash, checkpoint.hash);
    assert_eq!(left.event(2)?, main.event(2)?);
    assert_eq!(right.event(2)?, main.event(2)?);
    assert!(left.event(3).is_err());
    assert!(right.event(3).is_err());
    for (target, route) in [
        (&mut left, [Shelter, Release, Observe, Observe]),
        (&mut right, [Observe, Repair, Release, Observe]),
    ] {
        for choice in route {
            target.play_body_turn(&target.current()?.digest(), choice)?;
        }
    }
    let left_head = left.current()?;
    let right_head = right.current()?;
    assert_ne!(left_head.digest(), right_head.digest());
    let remaining_work = |state: &State| {
        let State::Body(body) = state else {
            panic!("expected body checkpoint")
        };
        body.patches
            .iter()
            .map(|patch| u16::from(patch.work))
            .sum::<u16>()
    };
    assert_eq!(remaining_work(&left_head), 50);
    assert_eq!(remaining_work(&right_head), 56);
    assert_eq!(main.recover()?, original);
    assert_eq!(
        left.body_history()?
            .iter()
            .find(|p| p.state.goals().offspring)
            .unwrap()
            .state
            .turn,
        5
    );
    assert_eq!(
        right
            .body_history()?
            .iter()
            .find(|p| p.state.goals().offspring)
            .unwrap()
            .state
            .turn,
        6
    );
    drop((left, right));
    assert_eq!(Store::open(&left_save.db(), false)?.recover()?, left_head);
    assert_eq!(Store::open(&right_save.db(), false)?.recover()?, right_head);
    Ok(())
}

#[test]
fn body_fork_rejects_invalid_checkpoint_without_overwriting_history() -> Result<()> {
    let source_save = Save::new();
    let fork_save = Save::new();
    let mut source = Store::create_body(&source_save.db())?;
    let initial = source.current()?;
    let one = source.play_body_turn(&initial.digest(), BodyAction::Observe)?;
    assert!(
        source
            .fork_body(&fork_save.db(), 1, 1, &initial.digest())
            .is_err()
    );
    assert!(
        source
            .fork_body(&fork_save.db(), 1, 2, &one.digest())
            .is_err()
    );
    assert!(!fork_save.db().exists());
    let fork = source.fork_body(&fork_save.db(), 1, 1, &one.digest())?;
    assert!(
        source
            .fork_body(&fork_save.db(), 1, 0, &initial.digest())
            .is_err()
    );
    assert_eq!(fork.current()?, one);
    let raw = Connection::open(source_save.db())?;
    raw.execute("UPDATE event SET after_hash='changed' WHERE revision=1", [])?;
    let other = Save::new();
    assert!(
        source
            .fork_body(&other.db(), 1, 0, &initial.digest())
            .is_err()
    );
    assert!(!other.db().exists());
    Ok(())
}

#[test]
fn body_develops_a_supply_chain_and_shelters_before_the_tide() -> Result<()> {
    use BodyAction::*;
    let save = Save::new();
    let mut store = Store::create_body(&save.db())?;
    let genesis = store.current()?;
    assert!(store.play_body_turn(&genesis.digest(), Shelter).is_err());
    assert_eq!(store.current()?, genesis);
    let first = store.play_body_turn(&genesis.digest(), Observe)?;
    let State::Body(world) = &first else {
        panic!("expected body scenario")
    };
    assert!(world.bodies[0].conduit);
    assert_eq!(
        (
            world.bodies[0].shell,
            world.patches[0].food,
            world.patches[0].work
        ),
        (0, 21, 44)
    );
    let second = store.play_body_turn(&first.digest(), Observe)?;
    let State::Body(world) = &second else {
        panic!("expected body scenario")
    };
    assert_eq!((world.bodies[0].shell, world.patches[0].work), (2, 39));
    let (control, _) = world.preview(Observe)?;
    let (sheltered, _) = world.preview(Shelter)?;
    assert_eq!((control.bodies[0].shell, control.patches[0].debris), (1, 4));
    assert_eq!(
        (sheltered.bodies[0].site, sheltered.bodies[0].shell),
        (Site::Cove, 2)
    );
    assert_eq!(
        (sheltered.patches[0].work, sheltered.patches[1].food),
        (37, 17)
    );
    assert_eq!(store.current()?, second);
    let third = store.play_body_turn(&second.digest(), Shelter)?;
    assert_eq!(third, State::Body(sheltered));
    let fourth = store.play_body_turn(&third.digest(), Release)?;
    let State::Body(world) = &fourth else {
        panic!("expected body scenario")
    };
    assert_eq!(world.bodies[1].genome, world.bodies[0].genome);
    assert_eq!((world.bodies[1].age, world.bodies[1].core), (0, 1));
    assert!(!world.goals().offspring);
    let fifth = store.play_body_turn(&fourth.digest(), Observe)?;
    let State::Body(world) = &fifth else {
        panic!("expected body scenario")
    };
    assert_eq!(world.bodies[1].age, 1);
    assert!(world.goals().offspring);
    let last = store.play_body_turn(&fifth.digest(), Observe)?;
    let State::Body(world) = &last else {
        panic!("expected body scenario")
    };
    assert_eq!(world.outcome(), "won");
    assert!(store.play_body_turn(&last.digest(), Observe).is_err());
    drop(store);
    assert_eq!(Store::open(&save.db(), false)?.recover()?, last);
    Ok(())
}

#[test]
fn body_repair_path_preserves_matter_and_missing_intervention_loses() -> Result<()> {
    use BodyAction::*;
    for (choices, expected) in [
        ([Observe, Observe, Observe, Repair, Release, Observe], "won"),
        ([Observe; 6], "lost"),
    ] {
        let save = Save::new();
        let mut store = Store::create_body(&save.db())?;
        let mut current = store.current()?;
        for action in choices {
            current = store.play_body_turn(&current.digest(), action)?;
            let State::Body(world) = &current else {
                panic!("expected body scenario")
            };
            let body_material: u16 = world
                .bodies
                .iter()
                .map(|body| {
                    2 + u16::from(body.core)
                        + u16::from(body.distal)
                        + 2 * u16::from(body.conduit)
                        + u16::from(body.shell)
                })
                .sum();
            assert_eq!(
                body_material
                    + world
                        .patches
                        .iter()
                        .map(|p| u16::from(p.food) + u16::from(p.debris))
                        .sum::<u16>(),
                46
            );
            assert_eq!(
                world
                    .patches
                    .iter()
                    .map(|p| u16::from(p.heat) + u16::from(p.work))
                    .sum::<u16>(),
                88
            );
        }
        let State::Body(world) = &current else {
            panic!("expected body scenario")
        };
        assert_eq!(world.outcome(), expected);
        assert_eq!(store.recover()?, current);
    }
    Ok(())
}

#[test]
fn body_rejects_stale_turn_and_tampered_anatomy_effect() -> Result<()> {
    let save = Save::new();
    let mut store = Store::create_body(&save.db())?;
    let genesis = store.current()?.digest();
    let first = store.play_body_turn(&genesis, BodyAction::Observe)?;
    assert_eq!(
        store
            .play_body_turn(&genesis, BodyAction::Observe)
            .unwrap_err()
            .to_string(),
        "E_STALE_TURN"
    );
    assert_eq!(store.current()?, first);
    let mut delta = store.event(1)?["delta"].clone();
    delta["turn"]["effects"][0]["amount"] = json!(4);
    Connection::open(save.db())?.execute(
        "UPDATE event SET delta=?1 WHERE revision=1",
        [delta.to_string()],
    )?;
    assert!(
        store
            .recover()
            .unwrap_err()
            .to_string()
            .contains("tissue transitions")
    );
    Ok(())
}

#[test]
fn playable_challenge_has_distinct_natural_and_intervention_endings() -> Result<()> {
    for (action, outcome, east_stock) in
        [(Action::Observe, "lost", 2), (Action::CloseLink, "won", 12)]
    {
        let save = Save::new();
        let mut store = Store::create_challenge(&save.db())?;
        let genesis = store.current()?;
        let after_one = store.play_turn(&genesis.digest(), Action::Observe)?;
        assert!(
            store
                .play_turn(&genesis.digest(), Action::CloseLink)
                .is_err()
        );
        let State::Challenge(before) = &after_one else {
            panic!("expected challenge")
        };
        let (_, natural) = before.preview(Action::Observe)?;
        let (_, redirected) = before.preview(Action::CloseLink)?;
        assert!(natural.tick.migration.is_some());
        assert!(redirected.tick.migration.is_none());
        assert_eq!(store.current()?, after_one);
        assert!(store.event(2).is_err());

        let checkpoint = store.play_turn(&after_one.digest(), action)?;
        drop(store);
        let mut loaded = Store::open(&save.db(), true)?;
        assert_eq!(loaded.recover()?, checkpoint);
        for _ in 2..4 {
            let hash = loaded.current()?.digest();
            loaded.play_turn(&hash, Action::Observe)?;
        }
        let final_state = loaded.recover()?;
        let State::Challenge(game) = &final_state else {
            panic!("expected challenge")
        };
        assert_eq!(game.outcome(), outcome);
        assert_eq!(game.world.regions[&RegionId::East].substrate, east_stock);
        assert!(
            loaded
                .play_turn(&final_state.digest(), Action::Observe)
                .is_err()
        );
        assert_eq!(loaded.current()?, final_state);
    }
    Ok(())
}

#[test]
fn challenge_enforces_intervention_budget_and_records_shield_rules() -> Result<()> {
    let save = Save::new();
    let mut store = Store::create_challenge(&save.db())?;
    for action in [Action::Observe, Action::CloseLink, Action::ShieldWest] {
        let current = store.current()?;
        store.play_turn(&current.digest(), action)?;
    }
    let shielded = store.event(3)?;
    assert_eq!(
        shielded["delta"]["turn"]["tick"]["regions"][0]["uptake_penalty"],
        0
    );
    let current = store.current()?;
    assert_eq!(
        store
            .play_turn(&current.digest(), Action::ShieldEast)
            .unwrap_err()
            .to_string(),
        "E_NO_CREDITS"
    );
    assert_eq!(store.recover()?, current);
    assert!(store.event(4).is_err());
    Ok(())
}

fn material(region: &Region) -> u128 {
    region.substrate
        + region
            .cells
            .values()
            .map(|cell| 4 + 2 * cell.reserve)
            .sum::<u128>()
}

#[test]
fn regions_move_one_cell_and_its_reserve_then_apply_local_heat_feedback() -> Result<()> {
    use RegionId::{East, West};
    let save = Save::new();
    let mut db = Store::create_regions(&save.db(), 6)?;
    let State::Regions(first) = db.advance()? else {
        panic!("expected regional state")
    };
    assert_eq!(
        (
            material(&first.regions[&West]),
            material(&first.regions[&East])
        ),
        (20, 16)
    );
    assert!(first.regions[&East].cells.is_empty());
    assert!(db.event(1)?["delta"]["tick"]["migration"].is_null());
    let State::Regions(second) = db.advance()? else {
        panic!("expected regional state")
    };
    let event = db.event(2)?;
    assert_eq!(
        event["delta"]["tick"]["migration"],
        json!({"cell_id":2,"from":"west","to":"east","material":"6"})
    );
    assert!(!second.regions[&West].cells.contains_key(&2));
    let migrant = &second.regions[&East].cells[&2];
    assert_eq!((migrant.uptake_rate, migrant.reserve), (3, 1));
    assert_eq!(
        (
            material(&second.regions[&West]),
            material(&second.regions[&East])
        ),
        (14, 22)
    );
    assert_eq!(
        (
            second.regions[&West].usable_work,
            second.regions[&West].heat
        ),
        (1, 11)
    );
    assert_eq!(
        (
            second.regions[&East].usable_work,
            second.regions[&East].heat
        ),
        (12, 0)
    );

    drop(db);
    let mut db = Store::open(&save.db(), true)?;
    assert_eq!(db.recover()?, State::Regions(second));
    db.advance()?;
    let event = db.event(3)?;
    let local = &event["delta"]["tick"]["regions"];
    assert_eq!(local[0]["uptake_penalty"], 1);
    assert_eq!(local[0]["assimilations"], json!({"4":1}));
    assert_eq!(local[1]["uptake_penalty"], 0);
    assert_eq!(local[1]["assimilations"], json!({"2":3}));
    assert_eq!(local[1]["births"][0]["parent_id"], 2);
    db.advance()?;
    let next = db.event(4)?;
    let warmed = &next["delta"]["tick"]["regions"][1];
    assert_eq!(warmed["uptake_penalty"], 1);
    assert_eq!(warmed["assimilations"], json!({"2":2,"5":2}));
    for _ in 4..12 {
        let State::Regions(world) = db.advance()? else {
            panic!("expected regional state")
        };
        assert_eq!(world.regions.values().map(material).sum::<u128>(), 36);
        for region in world.regions.values() {
            assert_eq!(region.usable_work + region.heat, 12);
        }
    }
    assert_eq!(db.current()?, db.recover()?);
    Ok(())
}

#[test]
fn regional_migration_rolls_back_and_forged_transfer_fails_replay() -> Result<()> {
    let save = Save::new();
    let mut db = Store::create_regions(&save.db(), 6)?;
    assert_eq!(db.current()?, State::Regions(RegionalWorld::genesis(6)));
    let first = db.advance()?;
    let sql = Connection::open(save.db())?;
    sql.execute_batch("CREATE TRIGGER fail_transfer BEFORE UPDATE ON head BEGIN SELECT RAISE(ABORT,'failure injection'); END;")?;
    assert!(db.advance().is_err());
    assert!(db.event(2).is_err());
    assert_eq!(db.recover()?, first);
    sql.execute_batch("DROP TRIGGER fail_transfer")?;
    db.advance()?;
    let mut invalid = db.event(2)?["delta"].clone();
    invalid["tick"]["migration"]["material"] = json!("4");
    sql.execute(
        "UPDATE event SET delta=?1 WHERE revision=2",
        [invalid.to_string()],
    )?;
    assert!(
        db.recover()
            .unwrap_err()
            .to_string()
            .contains("invalid regional migration")
    );
    Ok(())
}

#[test]
fn ecology_birth_records_mutation_and_inherits_rate() -> Result<()> {
    let save = Save::new();
    let mut db = Store::create_ecology(&save.db(), 2)?;
    let State::Ecology(first) = db.advance()? else {
        panic!("expected ecology")
    };
    assert_eq!(
        (first.substrate, first.usable_work, first.heat),
        (28, 21, 3)
    );
    assert_eq!(
        (first.cells[&1].reserve, first.cells[&2].uptake_rate),
        (0, 3)
    );
    let event = db.event(1)?;
    let tick = &event["delta"]["tick"];
    assert_eq!(tick["assimilations"], json!({"1":2}));
    let birth = &tick["births"][0];
    assert_eq!(
        (birth["parent_id"].as_u64(), birth["child_id"].as_u64()),
        (Some(1), Some(2))
    );
    assert_eq!(birth["mutation_draw"], 172);
    assert_ne!(birth["parent_genome"], birth["child_genome"]);
    let State::Ecology(second) = db.advance()? else {
        panic!("expected ecology")
    };
    // Captured from the previous single-region executable.
    assert_eq!(
        State::Ecology(second.clone()).digest(),
        "221e2076839cd77ea4f52de474d3563d1ab53ab11be6311f35c89d362ff6c05a"
    );
    assert_eq!(
        (second.substrate, second.usable_work, second.heat),
        (18, 14, 10)
    );
    assert_eq!(second.cells.len(), 4);
    assert_eq!(second.cells[&2].reserve, 1);
    assert_eq!(
        db.event(2)?["delta"]["tick"]["assimilations"],
        json!({"1":2,"2":3})
    );
    drop(db);
    let mut loaded = Store::open(&save.db(), false)?;
    assert_eq!(loaded.recover()?, State::Ecology(second));
    Ok(())
}

#[test]
fn seeded_ecology_resumes_and_conserves_matter_and_energy_through_exhaustion() -> Result<()> {
    let a = Save::new();
    let b = Save::new();
    let mut continuous = Store::create_ecology(&a.db(), 0)?;
    let mut resumed = Store::create_ecology(&b.db(), 0)?;
    for rev in 1..=12 {
        let State::Ecology(state) = continuous.advance()? else {
            panic!("expected ecology")
        };
        assert_eq!(
            state.substrate
                + state
                    .cells
                    .values()
                    .map(|c| 4 + 2 * c.reserve)
                    .sum::<u128>(),
            36
        );
        assert_eq!(state.usable_work + state.heat, 24);
        assert_eq!(resumed.advance()?, State::Ecology(state));
        assert_eq!(continuous.event(rev)?, resumed.event(rev)?);
        drop(resumed);
        resumed = Store::open(&b.db(), true)?;
    }
    let initial = continuous.event(1)?;
    let birth = &initial["delta"]["tick"]["births"][0];
    assert_eq!(birth["mutation_draw"], 114);
    assert_eq!(birth["child_rate"], 2);
    assert_eq!(birth["parent_genome"], birth["child_genome"]);
    assert_eq!(
        continuous.event(12)?["delta"]["tick"],
        json!({"assimilations":{},"births":[]})
    );
    assert_eq!(resumed.recover()?, continuous.current()?);
    assert!(resumed.propose(&Fixed).is_err());
    assert_eq!(resumed.current()?.revision(), 12);
    Ok(())
}

#[test]
fn failed_ecology_commit_gives_same_birth_on_retry_and_invalid_lineage_fails_replay() -> Result<()>
{
    let save = Save::new();
    let mut db = Store::create_ecology(&save.db(), 2)?;
    let sql = Connection::open(save.db())?;
    sql.execute_batch("CREATE TRIGGER stop_head BEFORE UPDATE ON head BEGIN SELECT RAISE(ABORT,'failure injection'); END;")?;
    assert!(db.advance().is_err());
    assert_eq!(db.recover()?, State::Ecology(Ecology::genesis(2)));
    assert!(db.event(1).is_err());
    sql.execute_batch("DROP TRIGGER stop_head")?;
    db.advance()?;
    let event = db.event(1)?;
    assert_eq!(event["delta"]["tick"]["births"][0]["mutation_draw"], 172);
    let mut invalid = event["delta"].clone();
    invalid["tick"]["births"][0]["parent_id"] = json!(2);
    sql.execute(
        "UPDATE event SET delta=?1 WHERE revision=1",
        [invalid.to_string()],
    )?;
    assert!(
        db.recover()
            .unwrap_err()
            .to_string()
            .contains("invalid birth lineage")
    );
    Ok(())
}
impl Save {
    fn new() -> Self {
        static ID: AtomicU64 = AtomicU64::new(0);
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!(
            "pool-{}-{}",
            std::process::id(),
            ID.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
    fn db(&self) -> PathBuf {
        self.0.join("world.db")
    }
}
impl Drop for Save {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn registration_commit_and_recovery() -> Result<()> {
    let s = Save::new();
    let mut db = Store::create(&s.db())?;
    let a = db.propose(&Fixed)?;
    assert_eq!(a["mode"], "offline_fixture");
    assert_eq!(a["experiment"]["control_gain"], "2");
    assert_eq!(a["experiment"]["treatment_gain"], "6");
    let id = a["candidate"].as_str().unwrap();
    assert_eq!(db.candidate(id)?["state"], "registered");
    assert_eq!(db.propose(&Fixed)?["duplicate"], true);
    assert!(db.admit(id, false).is_err());
    assert_eq!(db.snapshot()?, Snapshot::genesis());
    assert_eq!(db.admit(id, true)?, 1);
    assert_eq!(db.admit(id, true)?, 1);
    assert_eq!(db.candidate(id)?["state"], "admitted");
    let w = db.step()?;
    assert_eq!(
        (w.pool, w.biomass, w.spent, w.uptake_rate, w.revision),
        (7, 3, 2, 3, 2)
    );
    let sql = Connection::open(s.db())?;
    let delta: String =
        sql.query_row("SELECT delta FROM event WHERE revision=1", [], |r| r.get(0))?;
    let delta: Value = serde_json::from_str(&delta)?;
    assert_eq!(delta["parent"], genome(1));
    assert_eq!(delta["child"], genome(3));
    drop(db);
    let mut loaded = Store::open(&s.db(), false)?;
    assert_eq!(loaded.replay()?, w);
    assert!(loaded.step().is_err());
    Ok(())
}

#[test]
fn delayed_response_cannot_overwrite_a_tick_from_another_session() -> Result<()> {
    struct SlowProposal(PathBuf);
    impl Provider for SlowProposal {
        fn mode(&self) -> &'static str {
            "offline_fixture"
        }
        fn fetch(&self, w: &Snapshot, p: &str) -> Result<Tape> {
            Store::open(&self.0, true)?.step()?;
            Fixed.fetch(w, p)
        }
    }
    let s = Save::new();
    let mut db = Store::create(&s.db())?;
    let audit = db.propose(&SlowProposal(s.db()))?;
    assert_eq!(audit["candidate_state"], "expired");
    assert_eq!(audit["request_state"], "completed");
    assert_eq!(audit["error"], "E_EXPIRED");
    assert_eq!(db.replay()?.pool, 11);
    Ok(())
}

#[test]
fn transient_timeout_retries_the_same_request_with_a_bound() -> Result<()> {
    use std::cell::Cell;
    struct Flaky(Cell<u8>);
    impl Provider for Flaky {
        fn mode(&self) -> &'static str {
            "offline_fixture"
        }
        fn fetch(&self, w: &Snapshot, p: &str) -> Result<Tape> {
            let n = self.0.get();
            self.0.set(n + 1);
            if n == 0 {
                bail!("E_TIMEOUT");
            }
            Fixed.fetch(w, p)
        }
    }
    let s = Save::new();
    let mut db = Store::create(&s.db())?;
    let audit = db.propose(&Flaky(Cell::new(0)))?;
    assert_eq!(audit["request_id"], 1);
    assert_eq!(audit["attempt"], 2);
    assert_eq!(audit["prior_attempt"]["status"], "timed_out");
    assert_eq!(db.audit(1)?, audit);
    assert!(db.audit(2).is_err());
    assert_eq!(db.snapshot()?, Snapshot::genesis());
    Ok(())
}

#[test]
fn recorded_response_preserves_bytes_and_requires_its_bound_prompt() -> Result<()> {
    let s = Save::new();
    let mut db = Store::create(&s.db())?;
    let a = db.propose(&Fixed)?;
    let tape = db.tape(1)?;
    assert_eq!(hash(&tape.raw), a["response_hash"]);
    let file = s.0.join("tape.json");
    fs::write(&file, serde_json::to_vec(&tape)?)?;
    let r = db.propose(&Recording(file.clone()))?;
    assert_eq!(r["mode"], "recorded_response");
    assert_eq!(r["provider"], "fixture");
    assert_eq!(r["duplicate"], true);
    assert_eq!(r["candidate"], a["candidate"]);
    db.step()?;
    assert_eq!(db.propose(&Recording(file.clone()))?["error"], "E_EXPIRED");
    let w = Snapshot::genesis();
    let mut bad = tape;
    bad.raw.push(' ');
    fs::write(&file, serde_json::to_vec(&bad)?)?;
    assert_eq!(
        Recording(file)
            .fetch(&w, &gateway::prompt(&w))
            .unwrap_err()
            .to_string(),
        "E_TAPE_HASH"
    );
    Ok(())
}

#[test]
fn stale_and_unfunded_edits_never_partially_apply() -> Result<()> {
    let s = Save::new();
    let mut db = Store::create(&s.db())?;
    let a = db.propose(&Fixed)?;
    let id = a["candidate"].as_str().unwrap();
    let w = db.step()?;
    assert_eq!(db.admit(id, true).unwrap_err().to_string(), "E_EXPIRED");
    assert_eq!(db.candidate(id)?["state"], "expired");
    assert_eq!(db.snapshot()?, w);
    for _ in 0..10 {
        db.step()?;
    }
    let a = db.propose(&Fixed)?;
    let last = db.snapshot()?;
    assert_eq!(last.pool, 1);
    assert_eq!(
        db.admit(a["candidate"].as_str().unwrap(), true)
            .unwrap_err()
            .to_string(),
        "insufficient pool"
    );
    assert_eq!(db.replay()?, last);
    Ok(())
}

#[test]
fn failed_persistence_rolls_back_and_tampered_history_is_detected() -> Result<()> {
    let s = Save::new();
    let mut db = Store::create(&s.db())?;
    let sql = Connection::open(s.db())?;
    sql.execute_batch("CREATE TRIGGER abort_update BEFORE UPDATE ON head BEGIN SELECT RAISE(ABORT,'disk failure injection'); END;")?;
    assert!(db.step().is_err());
    assert_eq!(db.replay()?, Snapshot::genesis());
    sql.execute_batch("DROP TRIGGER abort_update")?;
    db.step()?;
    sql.execute("UPDATE event SET after_hash='broken'", [])?;
    assert!(db.replay().is_err());
    Ok(())
}

#[test]
fn concurrent_commits_return_one_admission_receipt() -> Result<()> {
    let s = Save::new();
    let mut db = Store::create(&s.db())?;
    let a = db.propose(&Fixed)?;
    let id = a["candidate"].as_str().unwrap();
    std::thread::scope(|scope| {
        let mut workers = Vec::new();
        for _ in 0..2 {
            workers.push(scope.spawn(|| Store::open(&s.db(), true)?.admit(id, true)));
        }
        for worker in workers {
            assert_eq!(worker.join().unwrap().unwrap(), 1);
        }
    });
    assert_eq!(db.replay()?.pool, 10);
    Ok(())
}

#[test]
fn handoff_proposal_oracles() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../design/fixtures/cases");
    for i in 1..=16 {
        let case: Value = serde_json::from_slice(&fs::read(root.join(format!("AI-{i:02}.json")))?)?;
        let input = &case["inputs"];
        let expected = &case["expected"];
        let result = validation::proposal(&input["payload"], &input["context"]);
        if let Some(code) = expected["error_code"].as_str() {
            assert!(
                result.unwrap_err().to_string().starts_with(code),
                "AI-{i:02}"
            );
        } else {
            assert_eq!(
                result?,
                expected["result_subset"]["admission"].as_str().unwrap()
            );
        }
    }
    Ok(())
}

struct Response(&'static str);
impl Provider for Response {
    fn mode(&self) -> &'static str {
        "offline_fixture"
    }
    fn fetch(&self, w: &Snapshot, p: &str) -> Result<Tape> {
        if self.0 == "timeout" {
            bail!("E_TIMEOUT");
        }
        let tape = Fixed.fetch(w, p)?;
        let mut raw: Value = serde_json::from_str(&tape.raw)?;
        let mut c: Value = serde_json::from_str(raw["message"]["content"].as_str().unwrap())?;
        match self.0 {
            "operator" => c["body"]["operator_id"] = json!("arbitrary"),
            "ref" => c["source_refs"] = json!(["secret.unknown"]),
            "metadata" => c["request_id"] = json!(9),
            "budget" => raw["eval_count"] = json!(513),
            "refused" => raw["done_reason"] = json!("refused"),
            "incomplete" => raw["done"] = json!(false),
            "none" | "dup" => {}
            _ => bail!("bad fixture"),
        }
        raw["message"]["content"] = json!(match self.0 {
            "none" => "null".into(),
            "dup" =>
                c.to_string()
                    .replacen("\"kind\":", "\"kind\":\"mutation_candidate\",\"kind\":", 1),
            _ => c.to_string(),
        });
        Ok(Tape::new("fixture", p, raw.to_string()))
    }
}
#[test]
fn request_failure_is_distinct_from_candidate_rejection() -> Result<()> {
    let s = Save::new();
    let mut db = Store::create(&s.db())?;
    for (case, status, code) in [
        ("timeout", "timed_out", "E_TIMEOUT"),
        ("budget", "incomplete", "E_BUDGET"),
        ("refused", "refused", "E_REFUSED"),
        ("incomplete", "incomplete", "E_INCOMPLETE"),
        ("operator", "completed", "E_UNREGISTERED_OPERATOR"),
        ("ref", "completed", "E_UNKNOWN_SOURCE"),
        ("metadata", "completed", "E_SCHEMA"),
        ("dup", "completed", "E_SCHEMA"),
    ] {
        let a = db.propose(&Response(case))?;
        assert_eq!(a["request_state"], status);
        assert_eq!(a["error"], code);
        if status == "completed" {
            assert_eq!(a["candidate_state"], "rejected");
        }
        assert_eq!(db.snapshot()?, Snapshot::genesis());
    }
    let no = db.propose(&Response("none"))?;
    assert_eq!(no["request_state"], "completed");
    assert!(no.get("candidate").is_none());
    let w = db.snapshot()?;
    let p = gateway::prompt(&w);
    let tape = Fixed.fetch(&w, &p)?;
    let received = gateway::receive(&tape, &p)?;
    assert!(
        matches!(gateway::evaluate(&w,&tape,&received,false),Err(e) if e.to_string()=="E_KNOWLEDGE")
    );
    Ok(())
}

#[test]
fn adapter_posts_structured_task_to_a_loopback_test_server() -> Result<()> {
    use std::io::{BufRead, BufReader, Read, Write};
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0))?;
    let port = listener.local_addr()?.port();
    let w = Snapshot::genesis();
    let p = gateway::prompt(&w);
    let expected = Fixed.fetch(&w, &p)?.raw;
    let raw = expected.clone();
    let thread = std::thread::spawn(move || -> Result<()> {
        let (mut client, _) = listener.accept()?;
        client.set_read_timeout(Some(Duration::from_secs(5)))?;
        let mut reader = BufReader::new(&client);
        let mut line = String::new();
        reader.read_line(&mut line)?;
        assert!(line.starts_with("POST /api/chat "));
        let mut len = None;
        loop {
            line.clear();
            reader.read_line(&mut line)?;
            if line == "\r\n" {
                break;
            }
            if let Some(n) = line.to_lowercase().strip_prefix("content-length:") {
                len = Some(n.trim().parse::<usize>()?);
            }
        }
        let mut buf = vec![0; len.unwrap()];
        reader.read_exact(&mut buf)?;
        let request: Value = serde_json::from_slice(&buf)?;
        assert_eq!(request["model"], "mock.pool");
        assert_eq!(request["stream"], false);
        assert!(request["format"].is_object());
        write!(
            client,
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            raw.len(),
            raw
        )?;
        Ok(())
    });
    let tape = Ollama {
        model: "mock.pool".into(),
        port,
        timeout: Duration::from_secs(5),
    }
    .fetch(&w, &p)?;
    thread.join().unwrap()?;
    assert_eq!(tape.raw, expected);
    assert_eq!(tape.response_hash, hash(expected));
    Ok(())
}
