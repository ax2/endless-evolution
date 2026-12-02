//! Fictional multicellular development and settlement economies on a shared world ledger.
use crate::{
    evolution::{Cell, Effect, Planet},
    industry::{self, Technique},
    logistics::Logistics,
    recovery,
    relief::{self, Petition},
    supply::{RESERVE_PARTS, SupplyMode},
};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

const BODY_LIMIT: usize = 3;
pub(crate) const PART_LIMIT: u16 = 9;
pub(crate) const ORE_LIMIT: u16 = 4;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Season {
    #[default]
    Mild,
    Bloom,
    Storm,
}

impl Season {
    pub fn at(tick: u64, site: u8) -> Self {
        match (tick + u64::from(site) * 5) % 18 {
            5..=7 => Self::Bloom,
            15..=17 => Self::Storm,
            _ => Self::Mild,
        }
    }

    pub fn solar(self, ambient: u8) -> u8 {
        match self {
            Self::Mild => ambient,
            Self::Bloom => ambient + 2,
            Self::Storm => ambient - 6,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Body {
    pub id: u64,
    pub parent: Option<u64>,
    pub core: Cell,
    pub shell: Cell,
    pub age: u8,
    pub armor: u8,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Policy {
    #[default]
    Balance,
    Conserve,
    Build,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settlement {
    pub founder: u64,
    pub ore: u16,
    pub parts: u16,
    pub dock: u16,
    pub workshop: bool,
    pub relay: bool,
    pub policy: Policy,
    pub blueprint_from: Option<u8>,
    pub blueprint_trials: u8,
    pub delivered: u32,
    pub requesting_parts: bool,
    pub requesting_blueprint: bool,
    pub orders: Vec<Order>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Order {
    pub buyer: u8,
    pub freight: Freight,
}

impl Settlement {
    fn material(&self) -> u64 {
        2 + u64::from(self.ore + self.parts + self.dock)
            + 2 * u64::from(self.workshop)
            + 2 * u64::from(self.relay)
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Surface {
    pub season: Season,
    pub bodies: Vec<Body>,
    pub buds: u64,
    pub settlement: Option<Settlement>,
}

impl Surface {
    pub fn material(&self) -> u64 {
        let living: u64 = self
            .bodies
            .iter()
            .map(|b| 4 + u64::from(b.armor + b.core.reserve + b.shell.reserve))
            .sum();
        living + self.settlement.as_ref().map_or(0, Settlement::material)
    }

    pub fn check(
        &self,
        tick: u64,
        index: u8,
        next_id: u64,
        sites: usize,
        mut cell: impl FnMut(&Cell) -> Result<()>,
        bodies: &mut std::collections::BTreeSet<u64>,
    ) -> Result<()> {
        ensure!(
            self.bodies.len() <= BODY_LIMIT && self.buds < next_id,
            "invalid surface population"
        );
        ensure!(
            tick == 0 || self.season == Season::at(tick, index),
            "invalid season"
        );
        for body in &self.bodies {
            ensure!(
                body.id > 0
                    && body.id < next_id
                    && bodies.insert(body.id)
                    && body.age <= 34
                    && body.armor <= 3
                    && body.parent.is_none_or(|id| id > 0 && id < body.id)
                    && body.core.genome.adhesion > 0
                    && body.shell.genome.adhesion > 0,
                "invalid organism"
            );
            cell(&body.core)?;
            cell(&body.shell)?;
        }
        if let Some(s) = &self.settlement {
            ensure!(
                s.founder > 0
                    && s.founder < next_id
                    && self.buds > 0
                    && s.ore <= ORE_LIMIT
                    && s.parts <= PART_LIMIT
                    && s.dock <= 2
                    && s.orders.len() <= 2 * sites
                    && s.orders.iter().all(|order| order.buyer != index
                        && usize::from(order.buyer) < sites
                        && matches!(order.freight, Freight::Parts | Freight::Blueprint))
                    && s.blueprint_trials <= 2
                    && (s.blueprint_trials == 0 || s.blueprint_from.is_some())
                    && (!s.relay || s.workshop)
                    && s.blueprint_from
                        .is_none_or(|from| from != index && usize::from(from) < sites),
                "invalid settlement"
            );
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Freight {
    Blueprint,
    Parts,
    OrderBlueprint,
    OrderParts,
    ReliefPetition,
    ReliefApproved,
    ReliefRejected,
    ReliefParts,
}

impl Freight {
    pub(crate) fn is_relief(self) -> bool {
        matches!(
            self,
            Self::ReliefPetition | Self::ReliefApproved | Self::ReliefRejected | Self::ReliefParts
        )
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Transfer {
    pub from: u8,
    pub to: u8,
    pub freight: Freight,
    pub units: u16,
    pub arrives: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub petition: Option<Petition>,
}

pub fn validate_transit(traffic: &[Transfer], planets: &[Planet], tick: u64) -> Result<()> {
    let mut lanes = std::collections::BTreeSet::new();
    for trip in traffic {
        let Some(from) = planets.get(usize::from(trip.from)) else {
            anyhow::bail!("unknown departure site")
        };
        let Some(to) = planets.get(usize::from(trip.to)) else {
            anyhow::bail!("unknown destination site")
        };
        ensure!(
            (from.route_from == Some(trip.to) || to.route_from == Some(trip.from))
                && settlement(from).is_some_and(|s| s.relay
                    || matches!(trip.freight, Freight::OrderBlueprint | Freight::OrderParts))
                && settlement(to).is_some()
                && trip.arrives > tick
                && trip.petition.is_some() == trip.freight.is_relief()
                && lanes.insert((trip.from, trip.to, trip.freight)),
            "invalid freight itinerary"
        );
        match trip.freight {
            Freight::Blueprint
            | Freight::OrderBlueprint
            | Freight::OrderParts
            | Freight::ReliefPetition
            | Freight::ReliefApproved
            | Freight::ReliefRejected => {
                ensure!(trip.units == 0, "message has material")
            }
            Freight::Parts | Freight::ReliefParts => {
                ensure!(trip.units == relief::LOAD, "invalid freight load");
            }
        }
    }
    Ok(())
}

pub fn arrive(
    traffic: &mut Vec<Transfer>,
    planets: &mut [Planet],
    tick: u64,
    effects: &mut Vec<Effect>,
) {
    traffic.retain(|trip| {
        if trip.arrives > tick {
            return true;
        }
        let destination = &mut planets[usize::from(trip.to)];
        if trip.freight.is_relief() {
            relief::receive(destination, trip, tick);
            effects.push(Effect::TransferArrived {
                transfer: trip.clone(),
            });
            return false;
        }
        let settlement = destination
            .surface
            .as_mut()
            .unwrap()
            .settlement
            .as_mut()
            .unwrap();
        match trip.freight {
            Freight::Blueprint => {
                settlement.blueprint_from.get_or_insert(trip.from);
                settlement.requesting_blueprint = false;
            }
            Freight::Parts => {
                let accepted = trip.units.min(PART_LIMIT - settlement.parts);
                settlement.parts += accepted;
                settlement.dock += trip.units - accepted;
                settlement.delivered = settlement.delivered.saturating_add(u32::from(trip.units));
                settlement.requesting_parts = false;
            }
            Freight::OrderParts | Freight::OrderBlueprint => settlement.orders.push(Order {
                buyer: trip.from,
                freight: if trip.freight == Freight::OrderParts {
                    Freight::Parts
                } else {
                    Freight::Blueprint
                },
            }),
            _ => unreachable!("relief was delivered through the council"),
        }
        effects.push(Effect::TransferArrived {
            transfer: trip.clone(),
        });
        false
    });
}

pub fn dispatch(
    traffic: &mut Vec<Transfer>,
    planets: &mut [Planet],
    logistics: Option<&Logistics>,
    tick: u64,
    heat: &mut u64,
    effects: &mut Vec<Effect>,
) {
    for site in 1..planets.len() {
        let parent = usize::from(planets[site].route_from.unwrap());
        let distance = u64::from(planets[site].distance);
        for (from, to) in [(parent, site), (site, parent)] {
            // A connected station can exchange messages. Stock decisions use only local
            // inventory and orders that have already reached this station.
            if settlement(&planets[to]).is_none()
                || !planets[to].operational()
                || !planets[from].operational()
                || planets[from].charge < 4
            {
                continue;
            }
            let origin = &mut planets[from];
            let priority = logistics.is_some_and(|l| l.stations[from].supply.mode.restricted());
            let Some(s) = origin
                .surface
                .as_mut()
                .and_then(|surface| surface.settlement.as_mut())
            else {
                continue;
            };
            let order = s.orders.iter().position(|order| {
                usize::from(order.buyer) == to
                    && s.relay
                    && (order.freight == Freight::Blueprint
                        || s.parts >= if priority { 8 } else { 6 })
            });
            let (freight, units, delay, work) = if let Some(index) = order {
                let freight = s.orders.remove(index).freight;
                if freight == Freight::Parts {
                    (freight, 2, distance, 4)
                } else {
                    (freight, 0, distance.div_ceil(2), 2)
                }
            } else if priority && s.parts + s.dock < RESERVE_PARTS && !s.requesting_parts {
                s.requesting_parts = true;
                (Freight::OrderParts, 0, distance.div_ceil(2), 1)
            } else if s.blueprint_from.is_none() && !s.requesting_blueprint {
                s.requesting_blueprint = true;
                (Freight::OrderBlueprint, 0, distance.div_ceil(2), 1)
            } else if s.parts + s.dock <= 2 && !s.requesting_parts {
                s.requesting_parts = true;
                (Freight::OrderParts, 0, distance.div_ceil(2), 1)
            } else {
                continue;
            };
            origin.charge -= work;
            *heat += u64::from(work);
            s.parts -= units;
            let transfer = Transfer {
                from: from as u8,
                to: to as u8,
                freight,
                units,
                arrives: tick + delay,
                petition: None,
            };
            effects.push(Effect::TransferSent {
                transfer: transfer.clone(),
            });
            traffic.push(transfer);
        }
    }
}

pub(crate) fn settlement(p: &Planet) -> Option<&Settlement> {
    p.surface.as_ref()?.settlement.as_ref()
}

pub fn step(
    p: &mut Planet,
    site: u8,
    tick: u64,
    supply: SupplyMode,
    next_id: &mut u64,
    heat: &mut u64,
    effects: &mut Vec<Effect>,
) {
    let Some(mut surface) = p.surface.take() else {
        return;
    };
    develop(p, &mut surface, site, tick, next_id, heat, effects);
    service_equipment(p, &mut surface, site, tick, heat, effects);
    if p.recovery.is_some() {
        recovery::step(p, &mut surface, site, tick, heat, effects);
    }
    produce(p, &mut surface, site, supply, heat, effects);
    p.surface = Some(surface);
}

fn service_equipment(
    p: &mut Planet,
    surface: &mut Surface,
    site: u8,
    tick: u64,
    heat: &mut u64,
    effects: &mut Vec<Effect>,
) {
    let durability = p
        .lab
        .as_ref()
        .and_then(|lab| lab.active)
        .filter(|&technique| technique == Technique::Durability && p.charge >= 4);
    let (work, restored) = industry::service_recipe(durability);
    let (Some(m), Some(s)) = (&mut p.maintenance, &mut surface.settlement) else {
        return;
    };
    if !s.workshop {
        return;
    }
    let storm = surface.season == Season::Storm;
    if m.wear < Planet::WEAR_LIMIT && (storm || tick.is_multiple_of(9)) {
        m.wear += 1;
        if m.wear == Planet::WEAR_LIMIT {
            effects.push(Effect::DistrictOffline { planet: site });
        }
    }
    let has_relief = p.council.as_ref().is_some_and(|c| c.reserve.is_some());
    if !storm && m.wear >= 8 && (has_relief || s.parts > 0) && p.charge >= work {
        let supplied = p.council.as_mut().and_then(relief::Council::use_part);
        if supplied.is_none() {
            s.parts -= 1;
        }
        m.scrap += 1;
        p.charge -= work;
        *heat += u64::from(work);
        m.wear -= restored;
        effects.push(Effect::EquipmentServiced {
            planet: site,
            wear: m.wear,
            technique: durability,
        });
        if let Some(petition) = supplied {
            effects.push(Effect::ReliefUsed {
                planet: site,
                petition,
                wear: m.wear,
            });
        }
    }
    let retained_scrap = if p.recovery.is_some() {
        recovery::SCRAP_RESERVE
    } else {
        0
    };
    if !storm
        && m.scrap > retained_scrap
        && (p.stock < 16 || tick.is_multiple_of(7))
        && p.charge >= 2
    {
        m.scrap -= 1;
        p.stock += 1;
        p.charge -= 2;
        *heat += 2;
        effects.push(Effect::ScrapRecycled { planet: site });
    }
}

fn develop(
    p: &mut Planet,
    surface: &mut Surface,
    site: u8,
    tick: u64,
    next_id: &mut u64,
    heat: &mut u64,
    effects: &mut Vec<Effect>,
) {
    surface.bodies.retain_mut(|b| {
        b.age += 1;
        if surface.season == Season::Storm && b.armor > 0 {
            b.armor -= 1;
            p.stock += 1;
            effects.push(Effect::BodyWeathered {
                planet: site,
                id: b.id,
                armor: b.armor,
            });
        }
        if b.age <= 34 {
            return true;
        }
        p.stock += 4 + u16::from(b.armor) + u16::from(b.core.reserve + b.shell.reserve);
        effects.push(Effect::BodyDied {
            planet: site,
            id: b.id,
        });
        false
    });
    let mut buds = Vec::new();
    let free_slots = BODY_LIMIT - surface.bodies.len();
    for body in &mut surface.bodies {
        if body.core.reserve > body.shell.reserve && body.shell.reserve < 8 && p.charge > 0 {
            body.core.reserve -= 1;
            body.shell.reserve += 1;
            p.charge -= 1;
            *heat += 1;
        }
        if surface.season != Season::Storm
            && body.armor < body.shell.genome.adhesion
            && body.shell.reserve > 0
            && p.charge >= 2
        {
            body.shell.reserve -= 1;
            body.armor += 1;
            p.charge -= 2;
            *heat += 2;
            effects.push(Effect::BodyRepaired {
                planet: site,
                id: body.id,
                armor: body.armor,
            });
        }
        if buds.len() >= free_slots
            || body.age < 4
            || body.armor == 0
            || body.core.reserve < 3
            || body.shell.reserve < 3
            || p.charge < 3
        {
            continue;
        }
        body.core.reserve -= 2;
        body.shell.reserve -= 2;
        p.charge -= 3;
        *heat += 3;
        let id = *next_id;
        *next_id += 3;
        let daughter = Body {
            id,
            parent: Some(body.id),
            age: 0,
            armor: 0,
            core: Cell {
                id: id + 1,
                parent: Some(body.core.id),
                genome: body.core.genome,
                reserve: 0,
                age: 0,
            },
            shell: Cell {
                id: id + 2,
                parent: Some(body.shell.id),
                genome: body.shell.genome,
                reserve: 0,
                age: 0,
            },
        };
        effects.push(Effect::BodyBudded {
            planet: site,
            id,
            parent: body.id,
            cell_parents: [body.core.id, body.shell.id],
            cells: [daughter.core.id, daughter.shell.id],
        });
        buds.push(daughter);
        surface.buds += 1;
    }
    surface.bodies.extend(buds);
    if !surface.bodies.is_empty() || p.cells.len() < 6 || p.charge < 3 {
        return;
    }
    let n = p.cells.len();
    let mut pair: Vec<_> = (0..n)
        .map(|i| (i + tick as usize % n) % n)
        .filter(|&i| p.cells[i].genome.adhesion > 0 && p.cells[i].reserve >= 2)
        .take(2)
        .collect();
    if pair.len() != 2 {
        return;
    }
    pair.sort_unstable();
    let shell = p.cells.remove(pair[1]);
    let core = p.cells.remove(pair[0]);
    if let Some(org) = &mut p.organization {
        org.members.retain(|&id| id != core.id && id != shell.id);
    }
    let id = *next_id;
    *next_id += 1;
    p.charge -= 3;
    *heat += 3;
    effects.push(Effect::BodyFormed {
        planet: site,
        id,
        cells: [core.id, shell.id],
    });
    surface.bodies.push(Body {
        id,
        parent: None,
        core,
        shell,
        age: 0,
        armor: 0,
    });
}

fn produce(
    p: &mut Planet,
    surface: &mut Surface,
    site: u8,
    supply: SupplyMode,
    heat: &mut u64,
    effects: &mut Vec<Effect>,
) {
    let powered_shop = p.operational();
    let priority = supply.restricted();
    let Some(org) = &mut p.organization else {
        return;
    };
    if surface.settlement.is_none() {
        let Some(body) = surface
            .bodies
            .iter()
            .find(|b| b.parent.is_some() && b.age >= 3 && b.armor > 0)
        else {
            return;
        };
        if org.archive < 3 || p.stock < 2 || p.charge < 4 {
            return;
        }
        surface.settlement = Some(Settlement {
            founder: body.id,
            ore: 0,
            parts: 0,
            dock: 0,
            workshop: false,
            relay: false,
            policy: Policy::Balance,
            blueprint_from: None,
            blueprint_trials: 0,
            delivered: 0,
            requesting_parts: false,
            requesting_blueprint: false,
            orders: Vec::new(),
        });
        p.stock -= 2;
        p.charge -= 4;
        *heat += 4;
        effects.push(Effect::SettlementFounded {
            planet: site,
            body: body.id,
        });
    }
    let s = surface.settlement.as_mut().unwrap();
    let unloaded = s.dock.min(PART_LIMIT - s.parts);
    s.dock -= unloaded;
    s.parts += unloaded;
    if surface.bodies.is_empty() && org.members.len() < 2 {
        return;
    }
    let policy = if p.stock < 8 || surface.season == Season::Storm {
        Policy::Conserve
    } else if !org.facility || !s.relay {
        Policy::Build
    } else {
        Policy::Balance
    };
    if s.policy != policy {
        s.policy = policy;
        effects.push(Effect::PolicyChanged {
            planet: site,
            policy,
        });
    }
    if powered_shop
        && !priority
        && s.blueprint_from.is_some()
        && s.blueprint_trials < 2
        && s.ore > 0
        && p.charge >= 6
    {
        s.ore -= 1;
        p.stock += 1;
        p.charge -= 4;
        *heat += 4;
        s.blueprint_trials += 1;
        effects.push(Effect::BlueprintTrial {
            planet: site,
            pass: s.blueprint_trials,
        });
    }
    let technique = p
        .lab
        .as_ref()
        .and_then(|lab| lab.active)
        .filter(|&technique| powered_shop && technique == Technique::Precision);
    let work = if powered_shop {
        industry::fabrication_work(s.blueprint_trials == 2, technique)
    } else {
        5
    };
    if s.ore > 0
        && s.parts < PART_LIMIT
        && (!priority || s.parts + s.dock < RESERVE_PARTS)
        && p.charge >= if powered_shop { 4 } else { 5 }
    {
        s.ore -= 1;
        s.parts += 1;
        p.charge -= work;
        *heat += u64::from(work);
        effects.push(Effect::PartMade {
            planet: site,
            work,
            technique,
        });
    }
    let (stock_floor, ore_target, extraction_work, can_extract) = if priority {
        (6, 2, 3, powered_shop && surface.season != Season::Storm)
    } else {
        (12, ORE_LIMIT, 2, policy != Policy::Conserve)
    };
    if can_extract
        && s.ore < ore_target
        && s.parts + s.ore < PART_LIMIT
        && p.stock > stock_floor
        && p.charge > extraction_work
    {
        p.stock -= 1;
        s.ore += 1;
        p.charge -= extraction_work;
        *heat += u64::from(extraction_work);
        if priority {
            effects.push(Effect::SupplyOreExtracted {
                planet: site,
                substrate_after: p.stock,
                work: extraction_work,
            });
        }
    }
    if priority || policy == Policy::Conserve || !powered_shop {
        return;
    }
    let shop_work = if s.blueprint_trials == 2 { 3 } else { 5 };
    let rebuilding = p.recovery.as_ref().is_some_and(|r| r.dismantled > 0);
    let can_build_launcher = if rebuilding {
        s.parts >= 5
            && p.recovery.as_ref().unwrap().batch.is_none()
            && p.maintenance.as_ref().unwrap().wear <= 4
    } else {
        s.parts >= 3
    };
    if !s.workshop && s.parts >= 2 && org.archive >= 5 && p.charge >= shop_work {
        s.workshop = true;
        s.parts -= 2;
        p.charge -= shop_work;
        *heat += u64::from(shop_work);
        effects.push(Effect::WorkshopBuilt { planet: site });
    } else if s.workshop && !org.facility && can_build_launcher && p.charge >= 6 {
        org.facility = true;
        s.parts -= 3;
        p.charge -= 6;
        *heat += 6;
        effects.push(if rebuilding {
            Effect::LaunchpadRebuilt { planet: site }
        } else {
            Effect::Facility { planet: site }
        });
    } else if org.facility && !s.relay && s.parts >= 2 && p.charge >= 5 {
        s.relay = true;
        s.parts -= 2;
        p.charge -= 5;
        *heat += 5;
        effects.push(Effect::RelayBuilt { planet: site });
    }
}
