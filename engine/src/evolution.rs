//! A continuous, bounded sandbox with fictional heritable traits and conserved material.
use crate::{
    ecology,
    gateway::{self, Tape},
    world::hash,
};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub const RULES: &str = "evolution.v1;sites=20;body=2;facility=3;hull=4;capacity=12;maxage=13..19;survey=seeded-ledger;model=local-or-validated";
const SITE_LIMIT: usize = 20;
const BACKGROUND: u16 = 80 * (SITE_LIMIT as u16 - 3);
const DOMAIN: &[u8] = b"ee/evolution.v1/copy";
const CAPACITY: usize = 12;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Genome {
    pub uptake: u8,
    pub adhesion: u8,
    pub signal: u8,
}

impl Genome {
    pub fn digest(self) -> String {
        hash([b'E', 1, self.uptake, self.adhesion, self.signal])
    }

    fn valid(self) -> bool {
        (1..=3).contains(&self.uptake) && self.adhesion <= 2 && self.signal <= 2
    }

    fn changed(self, edit: Edit) -> Option<Self> {
        let mut result = self;
        let value = match edit.trait_name {
            Trait::Uptake => &mut result.uptake,
            Trait::Adhesion => &mut result.adhesion,
            Trait::Signal => &mut result.signal,
        };
        if !matches!(edit.delta, -1 | 1) {
            return None;
        }
        *value = value.checked_add_signed(edit.delta)?;
        result.valid().then_some(result)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Trait {
    Uptake,
    Adhesion,
    Signal,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Edit {
    #[serde(rename = "trait")]
    pub trait_name: Trait,
    pub delta: i8,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cell {
    pub id: u64,
    pub parent: Option<u64>,
    pub genome: Genome,
    pub reserve: u8,
    pub age: u8,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Planet {
    pub stock: u16,
    pub charge: u16,
    pub cells: Vec<Cell>,
    pub organization: Option<Organization>,
    pub solar: u8,
    pub star: u8,
    pub galaxy: u8,
    pub route_from: Option<u8>,
    pub distance: u8,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Organization {
    pub founded_by: [u64; 2],
    pub members: Vec<u64>,
    pub archive: u16,
    pub facility: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Transit {
    pub from: u8,
    pub to: u8,
    pub arrives: u64,
    pub cell: Cell,
    pub hull: u16,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct World {
    pub tick: u64,
    pub seed: u64,
    pub next_id: u64,
    pub input: u64,
    pub heat: u64,
    pub planets: Vec<Planet>,
    pub background: u16,
    pub in_transit: Vec<Transit>,
    pending: Option<Pending>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Pending {
    planet: u8,
    parent: Genome,
    candidate: Genome,
    response_hash: String,
    expires: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Context {
    pub observed_tick: u64,
    pub planet: u8,
    pub parent: Genome,
    pub snapshot: String,
    pub stock: u16,
    pub population: usize,
    pub archive: u16,
}

impl Context {
    pub fn prompt(&self) -> String {
        format!(
            "Propose one heritable change for a fictional game simulation. State: {}. +Uptake 1..3 governs how quickly cells acquire material for reproduction. +Adhesion 0..2 allows two or more adhesive cells to organize. +Signal 0..2 allows two signaling adhesive members to accumulate a durable knowledge archive and build. +Optimize sustained reproduction first, then cooperation. Do not repeat a trait that is already at its maximum. +Reply with JSON containing exactly trait (uptake, adhesion, or signal) and delta (-1 or 1).",
            serde_json::to_string(self).unwrap()
        )
    }

    pub fn schema(&self) -> Value {
        let traits = [Trait::Uptake, Trait::Adhesion, Trait::Signal];
        let variants: Vec<_> = traits
            .into_iter()
            .map(|trait_name| {
                let deltas: Vec<_> = [-1, 1]
                    .into_iter()
                    .filter(|&delta| self.parent.changed(Edit { trait_name, delta }).is_some())
                    .collect();
                json!({"type":"object","additionalProperties":false,"required":["trait","delta"],
                    "properties":{"trait":{"const":trait_name},"delta":{"enum":deltas}}})
            })
            .collect();
        json!({"anyOf":variants})
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Proposal {
    pub context: Context,
    pub tape: Tape,
}

impl Proposal {
    pub fn read(&self) -> Result<(String, Edit)> {
        let prompt = self.context.prompt();
        let reply = match self.tape.provider.as_str() {
            "ollama" => gateway::receive(&self.tape, &prompt)?,
            "llama.cpp" => gateway::receive_llama(&self.tape, &prompt)?,
            _ => anyhow::bail!("E_EVOLUTION_PROVIDER"),
        };
        ensure!(reply.model.len() <= 128, "E_PROVIDER_MODEL");
        let edit: Edit = serde_json::from_str(&reply.content)?;
        ensure!(matches!(edit.delta, -1 | 1), "E_EVOLUTION_EDIT");
        Ok((reply.model, edit))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Effect {
    Survey {
        from: u8,
        to: u8,
        distance: u8,
        galaxy: u8,
    },
    Birth {
        planet: u8,
        id: u64,
        parent: u64,
        genome: Genome,
        model_assisted: bool,
        response_hash: Option<String>,
    },
    Death {
        planet: u8,
        id: u64,
    },
    Organized {
        planet: u8,
        founders: [u64; 2],
    },
    Facility {
        planet: u8,
    },
    Departure {
        from: u8,
        to: u8,
        id: u64,
        arrives: u64,
    },
    Arrival {
        from: u8,
        to: u8,
        id: u64,
    },
    Assessed {
        planet: u8,
        model: String,
        edit: Edit,
        control: u16,
        treatment: u16,
        improves: bool,
    },
    ProposalExpired {
        planet: u8,
    },
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Turn {
    pub proposal: Option<Proposal>,
    pub effects: Vec<Effect>,
}

impl World {
    pub fn genesis() -> Self {
        let mut near = Planet {
            stock: 70,
            solar: 18,
            ..Planet::default()
        };
        near.cells.push(Cell {
            id: 1,
            parent: None,
            genome: Genome {
                uptake: 1,
                adhesion: 0,
                signal: 0,
            },
            reserve: 0,
            age: 0,
        });
        Self {
            tick: 0,
            seed: 6,
            next_id: 2,
            input: 0,
            heat: 0,
            planets: vec![
                near,
                Planet {
                    stock: 60,
                    solar: 16,
                    route_from: Some(0),
                    distance: 5,
                    ..Planet::default()
                },
                Planet {
                    stock: 70,
                    solar: 15,
                    star: 1,
                    route_from: Some(1),
                    distance: 12,
                    ..Planet::default()
                },
            ],
            background: BACKGROUND,
            in_transit: Vec::new(),
            pending: None,
        }
    }

    pub fn research(&self) -> Option<Context> {
        if self.pending.is_some() {
            return None;
        }
        self.planets
            .iter()
            .enumerate()
            .filter(|(_, p)| !p.cells.is_empty())
            .min_by_key(|(index, p)| (p.organization.as_ref().is_some_and(|g| g.facility), *index))
            .map(|(planet, p)| {
                let mut counts = std::collections::BTreeMap::<Genome, usize>::new();
                for cell in &p.cells {
                    *counts.entry(cell.genome).or_default() += 1;
                }
                let parent = counts
                    .into_iter()
                    .max_by_key(|(g, n)| (*n, g.signal + g.adhesion, *g))
                    .unwrap()
                    .0;
                Context {
                    observed_tick: self.tick,
                    planet: planet as u8,
                    parent,
                    snapshot: self.digest(),
                    stock: p.stock,
                    population: p.cells.len(),
                    archive: p.organization.as_ref().map_or(0, |o| o.archive),
                }
            })
    }

    pub fn awaiting_birth(&self) -> bool {
        self.pending.is_some()
    }

    pub fn digest(&self) -> String {
        hash(serde_json::to_vec(&(hash(RULES), self)).unwrap())
    }

    pub fn scale(&self) -> &'static str {
        if self
            .planets
            .iter()
            .any(|p| p.galaxy > 0 && !p.cells.is_empty())
        {
            "intergalactic"
        } else if self
            .planets
            .iter()
            .any(|p| p.star > 0 && !p.cells.is_empty())
        {
            "interstellar"
        } else if !self.planets[1].cells.is_empty() || !self.in_transit.is_empty() {
            "space"
        } else if self
            .planets
            .iter()
            .any(|p| p.organization.as_ref().is_some_and(|o| o.facility))
        {
            "industry"
        } else if self.planets.iter().any(|p| {
            p.organization
                .as_ref()
                .is_some_and(|o| !o.members.is_empty())
        }) {
            "organization"
        } else {
            "cell"
        }
    }

    pub(crate) fn validate(&self) -> Result<()> {
        ensure!(
            (3..=SITE_LIMIT).contains(&self.planets.len()),
            "invalid world size"
        );
        let mut material = u64::from(self.background);
        let mut energy = 0u64;
        let mut ids = std::collections::BTreeSet::new();
        let mut check_cell = |c: &Cell| -> Result<()> {
            ensure!(
                c.id > 0
                    && c.id < self.next_id
                    && ids.insert(c.id)
                    && c.genome.valid()
                    && c.reserve <= 8
                    && c.age <= 19
                    && c.parent.is_none_or(|parent| parent > 0 && parent < c.id),
                "invalid cell lineage"
            );
            Ok(())
        };
        for (index, p) in self.planets.iter().enumerate() {
            ensure!(
                p.cells.len() <= CAPACITY
                    && p.charge <= 40
                    && (12..=20).contains(&p.solar)
                    && p.galaxy <= 1
                    && usize::from(p.star) < SITE_LIMIT
                    && (index == 0 && p.route_from.is_none() && p.distance == 0
                        || p.route_from.is_some_and(|from| usize::from(from) < index)
                            && p.distance > 0),
                "invalid planet"
            );
            material += u64::from(p.stock);
            energy += u64::from(p.charge);
            for c in &p.cells {
                check_cell(c)?;
                material += 2 + u64::from(c.reserve);
            }
            if let Some(o) = &p.organization {
                material += 3 * u64::from(o.facility);
                ensure!(
                    o.founded_by[0] != o.founded_by[1]
                        && o.founded_by.iter().all(|id| *id > 0 && *id < self.next_id)
                        && o.members.windows(2).all(|pair| pair[0] < pair[1])
                        && o.members
                            .iter()
                            .all(|id| p.cells.iter().any(|c| c.id == *id && c.genome.adhesion > 0)),
                    "invalid organization"
                );
            }
        }
        let mut destinations = std::collections::BTreeSet::new();
        if let Some(pending) = &self.pending {
            ensure!(
                usize::from(pending.planet) < self.planets.len()
                    && pending.expires >= self.tick
                    && pending.parent.valid()
                    && pending.candidate.valid()
                    && pending.parent != pending.candidate
                    && pending.response_hash.len() == 64,
                "invalid queued variant"
            );
        }
        for ship in &self.in_transit {
            ensure!(
                self.planets
                    .get(usize::from(ship.to))
                    .is_some_and(|p| p.route_from == Some(ship.from) && p.cells.is_empty())
                    && destinations.insert(ship.to)
                    && ship.arrives > self.tick
                    && ship.hull == 4,
                "invalid transit"
            );
            check_cell(&ship.cell)?;
            material += u64::from(ship.hull) + 2 + u64::from(ship.cell.reserve);
        }
        ensure!(
            material == 202 + u64::from(BACKGROUND),
            "material ledger imbalance"
        );
        ensure!(
            self.input.checked_sub(self.heat) == Some(energy),
            "energy ledger imbalance"
        );
        Ok(())
    }

    pub fn plan(&self, proposal: Option<Proposal>) -> Result<Turn> {
        Ok(self.simulate(proposal)?.1)
    }

    pub(crate) fn apply(&self, turn: &Turn) -> Result<Self> {
        let (next, verified) = self.simulate(turn.proposal.clone())?;
        ensure!(
            &verified == turn,
            "evolution event differs from verified commit"
        );
        Ok(next)
    }

    fn simulate(&self, proposal: Option<Proposal>) -> Result<(Self, Turn)> {
        self.validate()?;
        let mut next = self.clone();
        next.tick = next
            .tick
            .checked_add(1)
            .ok_or_else(|| anyhow::anyhow!("tick overflow"))?;
        ensure!(next.tick < u64::MAX / 1024, "simulation time limit");
        let t = next.tick;
        let mut effects = Vec::new();
        if next.pending.as_ref().is_some_and(|p| p.expires < t) {
            let expired = next.pending.take().unwrap();
            effects.push(Effect::ProposalExpired {
                planet: expired.planet,
            });
        }
        if let Some(p) = &proposal {
            let site = p.context.planet;
            if let Some((model, edit, control, treatment, genome)) = self.assess(p) {
                let improves = treatment > control && next.pending.is_none();
                effects.push(Effect::Assessed {
                    planet: site,
                    model,
                    edit,
                    control,
                    treatment,
                    improves,
                });
                if improves {
                    next.pending = Some(Pending {
                        planet: site,
                        parent: p.context.parent,
                        candidate: genome,
                        response_hash: p.tape.response_hash.clone(),
                        expires: t + 16,
                    });
                }
            } else {
                effects.push(Effect::ProposalExpired { planet: site });
            }
        }
        for ship in std::mem::take(&mut next.in_transit) {
            if ship.arrives == t {
                let target = &mut next.planets[usize::from(ship.to)];
                target.stock += ship.hull;
                effects.push(Effect::Arrival {
                    from: ship.from,
                    to: ship.to,
                    id: ship.cell.id,
                });
                target.cells.push(ship.cell);
            } else {
                next.in_transit.push(ship);
            }
        }
        for (i, p) in next.planets.iter_mut().enumerate() {
            let received = u16::from(p.solar).min(40 - p.charge);
            p.charge += received;
            next.input += u64::from(received);
            ecology_step(
                p,
                t,
                next.seed,
                i as u8,
                &mut next.next_id,
                &mut next.heat,
                &mut next.pending,
                &mut effects,
            );
            organize(p, i as u8, &mut next.heat, &mut effects);
        }
        next.survey(&mut effects);
        for to in 1..next.planets.len() {
            let destination = &next.planets[to];
            let from = destination.route_from.unwrap();
            let distance = u64::from(destination.distance);
            let work = 4 + u16::from(destination.distance / 4);
            if !destination.cells.is_empty()
                || next.in_transit.iter().any(|ship| ship.to == to as u8)
            {
                continue;
            }
            let origin = &mut next.planets[usize::from(from)];
            if !origin
                .organization
                .as_ref()
                .is_some_and(|o| o.facility && o.archive >= 8)
                || origin.cells.len() < 4
                || origin.stock < 4
                || origin.charge < work
            {
                continue;
            }
            if let Some(index) = origin
                .cells
                .iter()
                .position(|c| c.genome.adhesion > 0 && c.genome.signal > 0 && c.age <= 8)
            {
                let cell = origin.cells.remove(index);
                origin
                    .organization
                    .as_mut()
                    .unwrap()
                    .members
                    .retain(|id| *id != cell.id);
                origin.stock -= 4;
                origin.charge -= work;
                next.heat += u64::from(work);
                let arrives = t + distance;
                effects.push(Effect::Departure {
                    from,
                    to: to as u8,
                    id: cell.id,
                    arrives,
                });
                next.in_transit.push(Transit {
                    from,
                    to: to as u8,
                    cell,
                    hull: 4,
                    arrives,
                });
            }
        }
        next.validate()?;
        Ok((next, Turn { proposal, effects }))
    }

    fn survey(&mut self, effects: &mut Vec<Effect>) {
        // One survey per origin. A descendant site must build its own facility to extend the frontier.
        let Some(index) = (2..self.planets.len()).find(|&index| {
            let origin = &self.planets[index];
            origin.cells.len() >= 5
                && origin.charge >= 4
                && origin
                    .organization
                    .as_ref()
                    .is_some_and(|org| org.facility && org.archive >= 12)
                && !self
                    .planets
                    .iter()
                    .any(|p| p.route_from == Some(index as u8))
        }) else {
            return;
        };
        if self.planets.len() >= SITE_LIMIT {
            return;
        }
        let to = self.planets.len() as u8;
        let draw = ecology::mutation_draw(
            b"ee/evolution.v1/survey",
            self.seed,
            u64::from(to),
            index as u64,
        );
        let origin = &mut self.planets[index];
        let star = origin.star + 1;
        let galaxy = u8::from(star >= 4);
        let distance = 10 + draw % 6 + if galaxy > origin.galaxy { 16 } else { 0 };
        let stock = 64 + u16::from(draw % 17);
        origin.charge -= 4;
        self.heat += 4;
        self.background -= stock;
        self.planets.push(Planet {
            stock,
            solar: 14 + draw % 7,
            route_from: Some(index as u8),
            distance,
            star,
            galaxy,
            ..Planet::default()
        });
        effects.push(Effect::Survey {
            from: index as u8,
            to,
            distance,
            galaxy,
        });
    }

    fn assess(&self, p: &Proposal) -> Option<(String, Edit, u16, u16, Genome)> {
        let site = self.planets.get(usize::from(p.context.planet))?;
        if p.context.observed_tick > self.tick
            || self.tick - p.context.observed_tick > 128
            || !site
                .cells
                .iter()
                .any(|cell| cell.genome == p.context.parent)
        {
            return None;
        }
        let (model, edit) = p.read().ok()?;
        let candidate = p.context.parent.changed(edit)?;
        let control = assay(p.context.parent, p.context.planet, site);
        let treatment = assay(candidate, p.context.planet, site);
        Some((model, edit, control, treatment, candidate))
    }
}

fn assay(genome: Genome, site: u8, environment: &Planet) -> u16 {
    let mut p = Planet {
        stock: environment.stock.min(24),
        charge: u16::from(environment.solar),
        ..Planet::default()
    };
    p.cells.push(Cell {
        id: 1,
        parent: None,
        genome,
        reserve: 0,
        age: 0,
    });
    let mut next = 2;
    let mut heat = 0;
    let mut pending = None;
    let mut effects = Vec::new();
    for t in 1..=6 {
        p.charge = (p.charge + u16::from(environment.solar)).min(40);
        // Both isolates use the same rule and fixed genome to measure the proposed change.
        ecology_step(
            &mut p,
            t,
            u64::MAX,
            site,
            &mut next,
            &mut heat,
            &mut pending,
            &mut effects,
        );
        organize(&mut p, site, &mut heat, &mut effects);
    }
    let cooperative = p
        .organization
        .as_ref()
        .map_or(0, |o| o.members.len() as u16 + 2 * o.archive);
    p.cells.len() as u16 * 3 + cooperative
}

fn ecology_step(
    p: &mut Planet,
    t: u64,
    seed: u64,
    site: u8,
    next_id: &mut u64,
    heat: &mut u64,
    pending: &mut Option<Pending>,
    effects: &mut Vec<Effect>,
) {
    p.cells.sort_unstable_by_key(|c| c.id);
    p.cells.retain_mut(|cell| {
        cell.age += 1;
        if cell.age <= 13 + 2 * cell.genome.uptake {
            return true;
        }
        p.stock += 2 + u16::from(cell.reserve);
        effects.push(Effect::Death {
            planet: site,
            id: cell.id,
        });
        false
    });
    let demands = p
        .cells
        .iter()
        .filter(|c| c.reserve < 8)
        .map(|c| (c.id, c.genome.uptake.min(8 - c.reserve)))
        .collect();
    let uptake = ecology::allocate(demands, u128::from(p.stock.min(p.charge)), t);
    for cell in &mut p.cells {
        let amount = uptake.get(&cell.id).copied().unwrap_or(0);
        cell.reserve += amount;
        p.stock -= u16::from(amount);
        p.charge -= u16::from(amount);
        *heat += u64::from(amount);
    }
    let n = p.cells.len();
    let mut births = Vec::new();
    for offset in 0..n {
        if p.charge == 0 || n + births.len() >= CAPACITY {
            break;
        }
        let cell = &mut p.cells[(offset + (t % n as u64) as usize) % n];
        if cell.reserve < 3 {
            continue;
        }
        let rand = ecology::mutation_draw(DOMAIN, seed, t, cell.id);
        let assisted = if pending
            .as_ref()
            .is_some_and(|p| p.planet == site && p.parent == cell.genome)
        {
            pending.take()
        } else {
            None
        };
        let genome = if let Some(p) = &assisted {
            p.candidate
        } else if seed != u64::MAX && rand & 3 == 0 {
            let trait_name =
                [Trait::Uptake, Trait::Adhesion, Trait::Signal][usize::from((rand >> 2) % 3)];
            let delta = if rand & 32 == 0 { 1 } else { -1 };
            cell.genome
                .changed(Edit { trait_name, delta })
                .unwrap_or(cell.genome)
        } else {
            cell.genome
        };
        cell.reserve -= 2;
        p.charge -= 1;
        *heat += 1;
        let id = *next_id;
        *next_id += 1;
        births.push(Cell {
            id,
            parent: Some(cell.id),
            genome,
            reserve: 0,
            age: 0,
        });
        effects.push(Effect::Birth {
            planet: site,
            id,
            parent: cell.id,
            genome,
            model_assisted: assisted.is_some(),
            response_hash: assisted.map(|p| p.response_hash),
        });
    }
    p.cells.extend(births);
}

fn organize(p: &mut Planet, site: u8, heat: &mut u64, effects: &mut Vec<Effect>) {
    let members: Vec<_> = p
        .cells
        .iter()
        .filter(|cell| cell.genome.adhesion > 0)
        .map(|c| c.id)
        .collect();
    if p.organization.is_none() && members.len() >= 2 && p.charge >= 2 {
        let founders = [members[0], members[1]];
        p.charge -= 2;
        *heat += 2;
        p.organization = Some(Organization {
            founded_by: founders,
            members: Vec::new(),
            archive: 0,
            facility: false,
        });
        effects.push(Effect::Organized {
            planet: site,
            founders,
        });
    }
    if let Some(org) = &mut p.organization {
        org.members = members;
        let signals = p
            .cells
            .iter()
            .filter(|c| c.genome.adhesion > 0 && c.genome.signal > 0)
            .count();
        if signals >= 2 && p.charge > 0 && org.archive < 24 {
            p.charge -= 1;
            *heat += 1;
            org.archive += 1;
        }
        if !org.facility && org.archive >= 6 && signals >= 2 && p.stock >= 3 && p.charge >= 3 {
            p.stock -= 3;
            p.charge -= 3;
            *heat += 3;
            org.facility = true;
            effects.push(Effect::Facility { planet: site });
        }
    }
}
