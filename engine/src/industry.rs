//! Local workshop experiments and delayed exchange of tested designs.
use crate::{
    evolution::{Effect, Planet},
    planetary::{Season, settlement},
};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

const REVIEW_STEPS: u64 = 24;
const TRIAL_LIMIT: u64 = 48;
const OPEN_WORK: u16 = 2;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Technique {
    Precision,
    Durability,
}

impl Technique {
    const ALL: [Self; 2] = [Self::Precision, Self::Durability];

    fn slot(self) -> usize {
        match self {
            Self::Precision => 0,
            Self::Durability => 1,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Benchmark {
    pub baseline_work: u16,
    pub candidate_work: u16,
    pub baseline_yield: u8,
    pub candidate_yield: u8,
}

pub(crate) fn fabrication_work(tested_blueprint: bool, technique: Option<Technique>) -> u16 {
    (if tested_blueprint { 2 } else { 3 }) - u16::from(technique == Some(Technique::Precision))
}

pub(crate) fn service_recipe(technique: Option<Technique>) -> (u16, u8) {
    if technique == Some(Technique::Durability) {
        (4, 8)
    } else {
        (3, 6)
    }
}

fn benchmark(technique: Technique, tested_blueprint: bool) -> Benchmark {
    match technique {
        Technique::Precision => Benchmark {
            baseline_work: fabrication_work(tested_blueprint, None),
            candidate_work: fabrication_work(tested_blueprint, Some(technique)),
            baseline_yield: 1,
            candidate_yield: 1,
        },
        Technique::Durability => {
            let (baseline_work, baseline_yield) = service_recipe(None);
            let (candidate_work, candidate_yield) = service_recipe(Some(technique));
            Benchmark {
                baseline_work,
                candidate_work,
                baseline_yield,
                candidate_yield,
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Trial {
    pub technique: Technique,
    pub opened: u64,
    pub completed: u8,
    pub required: u8,
    pub source: Option<u8>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkshopLab {
    pub active: Option<Technique>,
    pub adopted: Option<u64>,
    pub verified: [bool; 2],
    pub notes: [Option<u8>; 2],
    pub review: u64,
    pub parts: u8,
    pub servicing: u8,
    pub trial: Option<Trial>,
}

impl WorkshopLab {
    fn new(tick: u64) -> Self {
        Self {
            active: None,
            adopted: None,
            verified: [false; 2],
            notes: [None; 2],
            review: tick,
            parts: 0,
            servicing: 0,
            trial: None,
        }
    }

    pub fn material(&self) -> u64 {
        u64::from(self.trial.is_some())
    }

    pub(crate) fn validate(&self, site: usize, planets: &[Planet], tick: u64) -> Result<()> {
        ensure!(
            (1..=tick).contains(&self.review)
                && tick - self.review < REVIEW_STEPS
                && self.parts <= REVIEW_STEPS as u8 + 1
                && self.servicing <= REVIEW_STEPS as u8 + 1
                && self.active.is_some() == self.adopted.is_some()
                && self
                    .adopted
                    .is_none_or(|adopted| (1..=tick).contains(&adopted))
                && self.active.is_none_or(|t| self.verified[t.slot()])
                && self
                    .notes
                    .iter()
                    .enumerate()
                    .all(|(slot, note)| note.is_none_or(|from| {
                        adjacent(planets, from, site as u8).is_some()
                            && planets[usize::from(from)]
                                .lab
                                .as_ref()
                                .is_some_and(|l| l.verified[slot])
                    }))
                && self.trial.is_none_or(|trial| {
                    (1..=tick).contains(&trial.opened)
                        && tick - trial.opened < TRIAL_LIMIT
                        && trial.required == if trial.source.is_some() { 1 } else { 2 }
                        && trial.completed < trial.required
                        && !self.verified[trial.technique.slot()]
                        && trial
                            .source
                            .is_none_or(|from| self.notes[trial.technique.slot()] == Some(from))
                }),
            "invalid workshop research"
        );
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DesignSignal {
    pub from: u8,
    pub to: u8,
    pub technique: Technique,
    pub arrives: u64,
}

fn adjacent(planets: &[Planet], from: u8, to: u8) -> Option<u64> {
    let a = planets.get(usize::from(from))?;
    let b = planets.get(usize::from(to))?;
    if a.route_from == Some(to) {
        Some(u64::from(a.distance))
    } else if b.route_from == Some(from) {
        Some(u64::from(b.distance))
    } else {
        None
    }
}

pub(crate) fn validate_signals(
    signals: &[DesignSignal],
    planets: &[Planet],
    tick: u64,
) -> Result<()> {
    let mut destinations = BTreeSet::new();
    for signal in signals {
        let Some(distance) = adjacent(planets, signal.from, signal.to) else {
            anyhow::bail!("invalid design signal route");
        };
        ensure!(
            (tick + 1..=tick + distance.div_ceil(2)).contains(&signal.arrives)
                && destinations.insert((signal.to, signal.technique))
                && planets[usize::from(signal.from)]
                    .lab
                    .as_ref()
                    .is_some_and(|l| l.verified[signal.technique.slot()])
                && planets[usize::from(signal.to)].lab.is_some(),
            "invalid design signal"
        );
    }
    Ok(())
}

pub(crate) fn receive(
    signals: &mut Vec<DesignSignal>,
    planets: &mut [Planet],
    tick: u64,
    effects: &mut Vec<Effect>,
) {
    signals.retain(|signal| {
        if signal.arrives > tick {
            return true;
        }
        let lab = planets[usize::from(signal.to)].lab.as_mut().unwrap();
        lab.notes[signal.technique.slot()] = Some(signal.from);
        effects.push(Effect::IndustryDesignReceived { signal: *signal });
        false
    });
}

pub(crate) fn share(
    signals: &mut Vec<DesignSignal>,
    planets: &mut [Planet],
    tick: u64,
    heat: &mut u64,
    effects: &mut Vec<Effect>,
) {
    for site in 1..planets.len() {
        let parent = usize::from(planets[site].route_from.unwrap());
        let delay = u64::from(planets[site].distance).div_ceil(2);
        for (from, to) in [(parent, site), (site, parent)] {
            let (source, target) = (&planets[from], &planets[to]);
            let (Some(source_lab), Some(target_lab)) = (&source.lab, &target.lab) else {
                continue;
            };
            if source.charge == 0 || !source.operational() {
                continue;
            }
            if let Some(technique) = Technique::ALL.into_iter().find(|&t| {
                let slot = t.slot();
                source_lab.verified[slot]
                    && !target_lab.verified[slot]
                    && target_lab.notes[slot].is_none()
                    && !signals
                        .iter()
                        .any(|s| usize::from(s.to) == to && s.technique == t)
            }) {
                let signal = DesignSignal {
                    from: from as u8,
                    to: to as u8,
                    technique,
                    arrives: tick + delay,
                };
                planets[from].charge -= 1;
                *heat += 1;
                signals.push(signal);
                effects.push(Effect::IndustryDesignSent { signal, work: 1 });
            }
        }
    }
}

pub(crate) fn observe(
    p: &mut Planet,
    site: u8,
    tick: u64,
    industrial_events: usize,
    heat: &mut u64,
    effects: &mut Vec<Effect>,
) {
    if !settlement(p).is_some_and(|s| s.workshop && s.relay) {
        return;
    }
    let powered = p.operational() && p.surface.as_ref().unwrap().season != Season::Storm;
    let s = p.surface.as_mut().unwrap().settlement.as_mut().unwrap();
    let lab = p.lab.get_or_insert_with(|| WorkshopLab::new(tick));
    for effect in &effects[industrial_events..] {
        match effect {
            Effect::PartMade { .. } => lab.parts += 1,
            Effect::EquipmentServiced { .. } => lab.servicing += 1,
            _ => {}
        }
    }
    let review = tick - lab.review >= REVIEW_STEPS;
    let (parts, servicing) = (lab.parts, lab.servicing);
    if review {
        lab.review = tick;
        lab.parts = 0;
        lab.servicing = 0;
    }

    if let Some(mut trial) = lab.trial {
        if tick - trial.opened >= TRIAL_LIMIT {
            lab.trial = None;
            p.maintenance.as_mut().unwrap().scrap += 1;
            effects.push(Effect::IndustryTrialStopped {
                planet: site,
                technique: trial.technique,
            });
        } else if powered {
            let result = benchmark(trial.technique, s.blueprint_trials == 2);
            let work = result.baseline_work + result.candidate_work;
            if p.charge >= work {
                p.charge -= work;
                *heat += u64::from(work);
                trial.completed += 1;
                effects.push(Effect::IndustryBenchmark {
                    planet: site,
                    technique: trial.technique,
                    pass: trial.completed,
                    result,
                });
                if trial.completed == trial.required {
                    lab.trial = None;
                    p.maintenance.as_mut().unwrap().scrap += 1;
                    lab.verified[trial.technique.slot()] = true;
                    adopt(lab, trial.technique, trial.source, site, tick, effects);
                } else {
                    lab.trial = Some(trial);
                }
            }
        }
        return;
    }
    if !review || !powered {
        return;
    }
    let desired = if servicing > 0 && 2 * servicing >= parts {
        Technique::Durability
    } else if parts >= 3 {
        Technique::Precision
    } else {
        return;
    };
    if lab.active == Some(desired) {
        return;
    }
    let slot = desired.slot();
    if lab.verified[slot] {
        adopt(lab, desired, None, site, tick, effects);
    } else if s.parts >= 2 && p.charge >= OPEN_WORK {
        let source = lab.notes[slot];
        let required = if source.is_some() { 1 } else { 2 };
        s.parts -= 1;
        p.charge -= OPEN_WORK;
        *heat += u64::from(OPEN_WORK);
        lab.trial = Some(Trial {
            technique: desired,
            opened: tick,
            completed: 0,
            required,
            source,
        });
        effects.push(Effect::IndustryTrialStarted {
            planet: site,
            technique: desired,
            source,
            parts,
            servicing,
            required,
            work: OPEN_WORK,
        });
    }
}

fn adopt(
    lab: &mut WorkshopLab,
    technique: Technique,
    source: Option<u8>,
    site: u8,
    tick: u64,
    effects: &mut Vec<Effect>,
) {
    effects.push(Effect::IndustryAdopted {
        planet: site,
        previous: lab.active,
        technique,
        source,
    });
    lab.active = Some(technique);
    lab.adopted = Some(tick);
    lab.review = tick;
    lab.parts = 0;
    lab.servicing = 0;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        evolution::{Maintenance, Organization},
        planetary::{self, Settlement, Surface},
        supply::SupplyMode,
    };

    fn workshop() -> Planet {
        Planet {
            stock: 4,
            charge: 40,
            maintenance: Some(Maintenance::default()),
            organization: Some(Organization {
                founded_by: [1, 2],
                members: vec![1, 2],
                archive: 12,
                facility: true,
            }),
            surface: Some(Surface {
                settlement: Some(Settlement {
                    founder: 1,
                    ore: 1,
                    parts: 4,
                    dock: 0,
                    workshop: true,
                    relay: true,
                    policy: Default::default(),
                    blueprint_from: Some(2),
                    blueprint_trials: 2,
                    delivered: 0,
                    requesting_parts: false,
                    requesting_blueprint: false,
                    orders: vec![],
                }),
                ..Surface::default()
            }),
            ..Planet::default()
        }
    }

    fn material(p: &Planet) -> u64 {
        u64::from(p.stock + p.maintenance.as_ref().unwrap().scrap)
            + p.surface.as_ref().unwrap().material()
            + p.lab.as_ref().map_or(0, WorkshopLab::material)
    }

    #[test]
    fn a_design_crosses_a_galaxy_boundary_and_must_be_retested_before_saving_work() -> Result<()> {
        let mut sites = [
            workshop(),
            Planet {
                galaxy: 1,
                distance: 14,
                route_from: Some(0),
                ..workshop()
            },
        ];
        let total = material(&sites[0]) + material(&sites[1]);
        let mut heat = 0;
        let mut signals = Vec::new();
        for tick in 1..=50 {
            let mut effects = Vec::new();
            receive(&mut signals, &mut sites, tick, &mut effects);
            for (site, planet) in sites.iter_mut().enumerate() {
                let start = effects.len();
                if (site == 0 && (2..=4).contains(&tick))
                    || (site == 1 && (35..=37).contains(&tick))
                {
                    effects.push(Effect::PartMade {
                        planet: site as u8,
                        work: 2,
                        technique: None,
                    });
                }
                observe(planet, site as u8, tick, start, &mut heat, &mut effects);
            }
            share(&mut signals, &mut sites, tick, &mut heat, &mut effects);
            validate_signals(&signals, &sites, tick)?;
            for (site, p) in sites.iter().enumerate() {
                p.lab.as_ref().unwrap().validate(site, &sites, tick)?;
            }
            assert_eq!(material(&sites[0]) + material(&sites[1]), total);
            assert_eq!(u64::from(sites[0].charge + sites[1].charge) + heat, 80);
            assert_eq!(sites[0].lab.as_ref().unwrap().active.is_some(), tick >= 27);
            let target = sites[1].lab.as_ref().unwrap();
            assert_eq!(target.notes[0], (tick >= 34).then_some(0));
            assert_eq!(target.active.is_some(), tick >= 50);
            if tick == 49 {
                let trial = target.trial.unwrap();
                assert_eq!(
                    (trial.source, trial.required, target.material()),
                    (Some(0), 1, 1)
                );
            }
        }
        assert_eq!(heat, 14);
        let mut effects = Vec::new();
        planetary::step(
            &mut sites[1],
            1,
            51,
            SupplyMode::Routine,
            &mut 3,
            &mut heat,
            &mut effects,
        );
        assert!(effects.iter().any(|effect| matches!(
            effect,
            Effect::PartMade {
                planet: 1,
                work: 1,
                technique: Some(Technique::Precision)
            }
        )));
        assert_eq!(material(&sites[0]) + material(&sites[1]), total);
        assert_eq!(u64::from(sites[0].charge + sites[1].charge) + heat, 80);
        Ok(())
    }

    #[test]
    fn servicing_pressure_changes_real_wear_recovery_with_a_low_power_fallback() {
        let mut p = workshop();
        let total = material(&p);
        let mut heat = 0;
        for tick in 1..=27 {
            let mut effects = Vec::new();
            if tick == 3 {
                effects.push(Effect::EquipmentServiced {
                    planet: 0,
                    wear: 2,
                    technique: None,
                });
            }
            observe(&mut p, 0, tick, 0, &mut heat, &mut effects);
            assert_eq!(material(&p), total);
        }
        assert_eq!(p.lab.as_ref().unwrap().active, Some(Technique::Durability));
        assert_eq!(heat, 16);
        for (charge, technique, wear) in [(4, Some(Technique::Durability), 0), (3, None, 2)] {
            p.charge = charge;
            p.maintenance.as_mut().unwrap().wear = 8;
            let mut effects = Vec::new();
            let before = heat;
            planetary::step(
                &mut p,
                0,
                28,
                SupplyMode::Routine,
                &mut 3,
                &mut heat,
                &mut effects,
            );
            assert!(effects.iter().any(|effect| matches!(effect,
                Effect::EquipmentServiced { planet: 0, wear: actual, technique: used } if *actual == wear && *used == technique)));
            assert_eq!(heat - before, u64::from(charge));
            assert_eq!(material(&p), total);
        }
    }
}
