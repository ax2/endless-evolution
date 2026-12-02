use anyhow::{Result, bail, ensure};
use endless_evolution::{
    gateway::{Fixed, Ollama, Recording},
    store::Store,
    world::{self, State},
};
use serde_json::{Value, json};
use std::{env, path::Path, time::Duration};
mod evolution_run;
mod lab;
mod launcher;
mod novel;
mod play;

const USAGE: &str = "endless-evolution <save.db> init [biosphere|evolution|ecology|regions [SEED]] | query | step | replay | propose fixed | propose live MODEL | propose recorded TAPE | audit REQUEST | tape REQUEST | event REV | candidate ID | admit ID --authorize";
fn view(state: State) -> Value {
    let hash = state.digest();
    match state {
        State::Pool(w) => {
            json!({"state":w,"hash":hash,"genome":world::genome(w.uptake_rate),"unit":"game_material_quantum"})
        }
        State::Ecology(w) => json!({"state":w,"hash":hash,"profile":"ecology.v1"}),
        State::Regions(w) => json!({"state":w,"hash":hash,"profile":"regions.v1"}),
        State::Challenge(w) => json!({"state":w,"hash":hash,"profile":"challenge.v1"}),
        State::Body(w) => json!({"state":w,"hash":hash,"profile":"body.v1"}),
        State::Commons(w) => json!({"state":w,"hash":hash,"profile":"commons.v1"}),
        State::Workshop(w) => json!({"state":w,"hash":hash,"profile":"workshop.v1"}),
        State::Evolution(w) => {
            let profile = w.rules().split_once(';').unwrap().0;
            json!({"state":w,"hash":hash,"profile":profile,"scale":w.scale()})
        }
    }
}
fn run(args: &[String]) -> Result<Value> {
    let [path, cmd, rest @ ..] = args else {
        bail!(USAGE)
    };
    let path = Path::new(path);
    let args: Vec<_> = rest.iter().map(String::as_str).collect();
    if cmd == "init" {
        let db = match args.as_slice() {
            [] => Store::create(path)?,
            ["evolution"] => Store::create_evolution(path)?,
            ["biosphere"] => Store::create_biosphere(path)?,
            ["ecology"] => Store::create_ecology(path, 0)?,
            ["ecology", seed] => Store::create_ecology(path, seed.parse()?)?,
            ["regions"] => Store::create_regions(path, 0)?,
            ["regions", seed] => Store::create_regions(path, seed.parse()?)?,
            _ => bail!(USAGE),
        };
        return Ok(view(db.current()?));
    }
    let mut db = Store::open(path, matches!(cmd.as_str(), "admit" | "step" | "propose"))?;
    match (cmd.as_str(), args.as_slice()) {
        ("query", []) => Ok(view(db.current()?)),
        ("replay", []) => Ok(view(db.recover()?)),
        ("step", []) => Ok(view(db.advance()?)),
        ("propose", ["fixed"]) => db.propose(&Fixed),
        ("propose", ["recorded", file]) => db.propose(&Recording(file.into())),
        ("propose", ["live", model]) => {
            ensure!(
                !model.trim().is_empty(),
                "specify an installed Ollama model"
            );
            let port = env::var("EE_OLLAMA_PORT")
                .ok()
                .map(|s| s.parse())
                .transpose()?
                .unwrap_or(11434);
            db.propose(&Ollama {
                model: model.to_string(),
                port,
                timeout: Duration::from_secs(30),
            })
        }
        ("admit", [id, "--authorize"]) => Ok(json!({"committed_revision":db.admit(id,true)?})),
        ("admit", [_]) => bail!("E_AUTHORIZATION: explicit --authorize required"),
        ("tape", [id]) => Ok(serde_json::to_value(db.tape(id.parse()?)?)?),
        ("audit", [id]) => db.audit(id.parse()?),
        ("candidate", [id]) => db.candidate(id),
        ("event", [rev]) => db.event(rev.parse()?),
        _ => bail!(USAGE),
    }
}
fn main() -> std::process::ExitCode {
    let args = env::args().skip(1).collect::<Vec<_>>();
    if args.is_empty() {
        return match launcher::start() {
            Ok(()) => std::process::ExitCode::SUCCESS,
            Err(error) => {
                launcher::report_failure(&error);
                std::process::ExitCode::FAILURE
            }
        };
    }
    if matches!(args.as_slice(), [option] if option == "--help" || option == "-h") {
        println!(
            "endless-evolution               双击启动游戏\nendless-evolution play [SAVE_DIR] [PORT]\n{USAGE}"
        );
        return std::process::ExitCode::SUCCESS;
    }
    if args.first().is_some_and(|a| a == "play") {
        let result = (|| -> Result<()> {
            ensure!(args.len() <= 3, "endless-evolution play [SAVE_DIR] [PORT]");
            let directory = args.get(1).map(String::as_str).unwrap_or("saves");
            let port = args.get(2).map(|p| p.parse()).transpose()?.unwrap_or(7878);
            play::serve(Path::new(directory), port)
        })();
        return match result {
            Ok(()) => std::process::ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("{e:#}");
                std::process::ExitCode::FAILURE
            }
        };
    }
    match run(&args) {
        Ok(v) => {
            println!("{}", serde_json::to_string_pretty(&v).unwrap());
            if v.get("error").is_some() {
                std::process::ExitCode::FAILURE
            } else {
                std::process::ExitCode::SUCCESS
            }
        }
        Err(e) => {
            eprintln!("{e:#}");
            std::process::ExitCode::FAILURE
        }
    }
}
