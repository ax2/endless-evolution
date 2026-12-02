//! Delayed freight requests and physical cargo custody across established relays.
use crate::{
    evolution::{Effect, Planet},
    planetary::{ORE_LIMIT, Season, settlement},
    supply::{PRIORITY_RETRY, ReturnReport, SupplyMode, SupplyPlan},
};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, VecDeque};

const MAX_STOPS: usize = 4;
const LOAD: u16 = 2;
const SUBSTRATE_RESERVE: u16 = 4;
const SUPPLY_WINDOW: u64 = 36;
const COOLDOWN: u64 = 60;
const RETURN_WAIT: u64 = 24;
const EMERGENCY_WORK: u16 = 4;
const DELIVERY_MARGIN: u64 = 6;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FreightPhase {
    Request,
    Cargo,
    Return,
    Refusal,
}

impl FreightPhase {
    fn carries_ore(self) -> bool {
        matches!(self, Self::Cargo | Self::Return)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HoldReason {
    DeliveryExpired,
    WarehouseFull,
    StationOffline,
    Storm,
    InsufficientWork,
    DepartureOccupied,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Leg {
    pub departed: u64,
    pub arrives: u64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub emergency: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Shipment {
    pub id: u64,
    pub route: Vec<u8>,
    pub cursor: usize,
    pub phase: FreightPhase,
    pub opened: u64,
    pub docked: u64,
    pub leg: Option<Leg>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delivery_due: Option<u64>,
}

impl Shipment {
    fn next_stop(&self) -> Option<usize> {
        match self.phase {
            FreightPhase::Request | FreightPhase::Return => {
                (self.cursor + 1 < self.route.len()).then_some(self.cursor + 1)
            }
            FreightPhase::Cargo | FreightPhase::Refusal => self.cursor.checked_sub(1),
        }
    }

    fn travel_time(&self, distance: u64) -> u64 {
        match self.phase {
            FreightPhase::Cargo | FreightPhase::Return => distance,
            _ => distance.div_ceil(2),
        }
    }

    fn delivery_due(&self, planets: &[Planet], tick: u64) -> u64 {
        let (ready, cursor) = self
            .leg
            .map_or((tick.max(self.docked + 1), self.cursor), |leg| {
                (leg.arrives + 1, self.cursor - 1)
            });
        ready
            + self.route[..=cursor]
                .windows(2)
                .map(|pair| road_length(planets, pair[0], pair[1]).unwrap() + 1)
                .sum::<u64>()
            + DELIVERY_MARGIN
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Station {
    pub attempted: u64,
    pub received: u64,
    pub refused: u64,
    pub cross_galaxy: u64,
    retry_at: u64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub returned: u64,
    #[serde(default, skip_serializing_if = "SupplyPlan::is_default")]
    pub supply: SupplyPlan,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub return_notice: Option<ReturnNotice>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReturnNotice {
    pub shipment: u64,
    pub route: Vec<u8>,
    pub arrives: Option<u64>,
}

fn is_zero(value: &u64) -> bool {
    *value == 0
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Logistics {
    next_id: u64,
    packed: u64,
    pub stations: Vec<Station>,
    pub shipments: Vec<Shipment>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub returns_enabled: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub supply_enabled: bool,
}

#[derive(Serialize)]
pub struct Summary {
    pub held: u64,
    pub travelling: u64,
    pub received: u64,
    pub cross_galaxy: u64,
    pub returned: u64,
}

impl Logistics {
    pub fn summary(&self) -> Summary {
        let (held, travelling) = self.material();
        Summary {
            held,
            travelling,
            received: self.stations.iter().map(|s| s.received).sum(),
            cross_galaxy: self.stations.iter().map(|s| s.cross_galaxy).sum(),
            returned: self.stations.iter().map(|s| s.returned).sum(),
        }
    }
    pub(crate) fn new(sites: usize) -> Self {
        Self {
            next_id: 1,
            packed: 0,
            stations: vec![Station::default(); sites],
            shipments: vec![],
            returns_enabled: false,
            supply_enabled: false,
        }
    }

    pub(crate) fn add_station(&mut self) {
        self.stations.push(Station::default());
    }

    pub(crate) fn enable_returns(&mut self, planets: &[Planet], tick: u64) {
        self.returns_enabled = true;
        for job in &mut self.shipments {
            if job.phase == FreightPhase::Cargo {
                job.delivery_due = Some(job.delivery_due(planets, tick));
            }
        }
    }

    pub(crate) fn observe_supply(
        &mut self,
        site: usize,
        p: &Planet,
        tick: u64,
        effects: &mut Vec<Effect>,
    ) -> SupplyMode {
        let Some(shop) = settlement(p).filter(|s| self.supply_enabled && s.relay) else {
            return SupplyMode::Routine;
        };
        let station = &mut self.stations[site];
        let report = if station
            .return_notice
            .as_ref()
            .is_some_and(|r| r.arrives == Some(tick))
        {
            let notice = station.return_notice.take().unwrap();
            Some(ReturnReport {
                shipment: notice.shipment,
                supplier: *notice.route.last().unwrap(),
                heard: tick,
            })
        } else {
            None
        };
        let was_restricted = station.supply.mode.restricted();
        station
            .supply
            .observe(site as u8, p.stock, shop, tick, report, effects);
        if report.is_some() || (!was_restricted && station.supply.mode.restricted()) {
            station.retry_at = station.retry_at.min(tick + PRIORITY_RETRY);
        }
        station.supply.mode
    }

    pub fn material(&self) -> (u64, u64) {
        let mut held = 0;
        let mut travelling = 0;
        for job in &self.shipments {
            if job.phase.carries_ore() {
                if job.leg.is_some() {
                    travelling += u64::from(LOAD);
                } else {
                    held += u64::from(LOAD);
                }
            }
        }
        (held, travelling)
    }

    pub(crate) fn validate(&self, planets: &[Planet], tick: u64) -> Result<()> {
        ensure!(
            self.stations.len() == planets.len()
                && (!self.supply_enabled || self.returns_enabled)
                && (1..=tick + 1).contains(&self.next_id)
                && self.shipments.len() <= planets.len()
                && self.packed <= (self.next_id - 1) * u64::from(LOAD),
            "invalid freight network"
        );
        let mut last_id = 0;
        let mut open = BTreeSet::new();
        for job in &self.shipments {
            ensure!(
                (3..=MAX_STOPS).contains(&job.route.len())
                    && job.cursor < job.route.len()
                    && (last_id + 1..self.next_id).contains(&job.id)
                    && job.opened > 0
                    && job.opened <= job.docked
                    && job.docked <= tick
                    && (self.returns_enabled || job.phase != FreightPhase::Return)
                    && job.delivery_due.is_some()
                        == (self.returns_enabled && job.phase.carries_ore())
                    && job.delivery_due.is_none_or(|due| due > job.opened
                        && due <= tick + MAX_STOPS as u64 * 256 + DELIVERY_MARGIN + 1)
                    && open.insert(job.route[0]),
                "invalid freight order"
            );
            last_id = job.id;
            let mut seen = BTreeSet::new();
            for &stop in &job.route {
                ensure!(
                    seen.insert(stop) && planets.get(usize::from(stop)).is_some_and(has_relay),
                    "invalid freight stop"
                );
            }
            for pair in job.route.windows(2) {
                ensure!(
                    road_length(planets, pair[0], pair[1]).is_some(),
                    "invalid freight route"
                );
            }
            if let Some(leg) = job.leg {
                let next = job
                    .next_stop()
                    .ok_or_else(|| anyhow::anyhow!("freight departed a terminal"))?;
                let distance =
                    road_length(planets, job.route[job.cursor], job.route[next]).unwrap();
                ensure!(
                    leg.departed > job.docked
                        && leg.departed <= tick
                        && leg.departed + job.travel_time(distance) == leg.arrives
                        && leg.arrives > tick
                        && (!leg.emergency || job.phase == FreightPhase::Return),
                    "invalid freight transit time"
                );
            }
        }
        let mut attempts = 0;
        let mut received = 0;
        let mut returned = 0;
        for (i, station) in self.stations.iter().enumerate() {
            ensure!(
                station.attempted <= tick
                    && station.received <= station.attempted * u64::from(LOAD)
                    && station.received.is_multiple_of(u64::from(LOAD))
                    && station.returned <= station.attempted * u64::from(LOAD)
                    && station.returned.is_multiple_of(u64::from(LOAD))
                    && (self.returns_enabled || station.returned == 0)
                    && station.cross_galaxy <= station.received
                    && station.cross_galaxy.is_multiple_of(u64::from(LOAD))
                    && station.refused <= station.attempted
                    && (self.supply_enabled
                        || (station.supply.is_default() && station.return_notice.is_none()))
                    && station
                        .supply
                        .validate(planets.len(), i, self.next_id, tick)
                    && (station.supply.report.is_none() || station.returned >= u64::from(LOAD))
                    && station.return_notice.as_ref().is_none_or(|notice| {
                        station.returned >= u64::from(LOAD)
                            && !open.contains(&(i as u8))
                            && (1..self.next_id).contains(&notice.shipment)
                            && (3..=MAX_STOPS).contains(&notice.route.len())
                            && notice.route.first() == Some(&(i as u8))
                            && notice.route.iter().copied().collect::<BTreeSet<_>>().len()
                                == notice.route.len()
                            && notice
                                .route
                                .windows(2)
                                .all(|pair| road_length(planets, pair[0], pair[1]).is_some())
                            && notice.arrives.is_none_or(|arrives| {
                                (tick + 1..=tick + signal_delay(planets, &notice.route))
                                    .contains(&arrives)
                            })
                    })
                    && station.retry_at <= tick + COOLDOWN
                    && station.received / u64::from(LOAD)
                        + station.returned / u64::from(LOAD)
                        + station.refused
                        + u64::from(open.contains(&(i as u8)))
                        == station.attempted
                    && (has_relay(&planets[i]) || *station == Station::default()),
                "invalid station freight account"
            );
            attempts += station.attempted;
            received += station.received;
            returned += station.returned;
        }
        let (held, travelling) = self.material();
        ensure!(
            attempts == self.next_id - 1 && self.packed == received + returned + held + travelling,
            "freight material account imbalance"
        );
        Ok(())
    }

    pub(crate) fn step(
        &mut self,
        planets: &mut [Planet],
        tick: u64,
        heat: &mut u64,
        effects: &mut Vec<Effect>,
    ) {
        let stations = &mut self.stations;
        let packed = &mut self.packed;
        let returns_enabled = self.returns_enabled;
        let supply_enabled = self.supply_enabled;
        let mut departure_used = vec![false; planets.len()];
        self.shipments.retain_mut(|job| {
            let buyer = job.route[0];
            let supplier = *job.route.last().unwrap();
            if let Some(leg) = job.leg {
                if leg.arrives == tick {
                    let from = job.route[job.cursor];
                    job.cursor = job.next_stop().unwrap();
                    job.docked = tick;
                    job.leg = None;
                    effects.push(Effect::LogisticsArrived {
                        shipment: job.id,
                        from,
                        to: job.route[job.cursor],
                        phase: job.phase,
                    });
                }
                return true;
            }
            // A station can only forward cargo on a later tick than its receipt.
            if tick <= job.docked {
                return true;
            }
            if job.phase == FreightPhase::Cargo && job.delivery_due.is_some_and(|due| tick > due) {
                start_return(job, tick, HoldReason::DeliveryExpired, effects);
                return true;
            }
            let here = job.route[job.cursor];
            let at = usize::from(here);
            if let Some(next) = job.next_stop() {
                let to = job.route[next];
                let distance = road_length(planets, here, to).unwrap();
                let p = &mut planets[at];
                let cargo = job.phase.carries_ore();
                let emergency = job.phase == FreightPhase::Return && !p.operational();
                let work = (if cargo { 3 + (distance / 6) as u16 } else { 1 })
                    + if emergency { EMERGENCY_WORK } else { 0 };
                let blocked = if cargo && p.surface.as_ref().unwrap().season == Season::Storm {
                    Some(HoldReason::Storm)
                } else if job.phase == FreightPhase::Cargo && !p.operational() {
                    Some(HoldReason::StationOffline)
                } else if p.charge < work {
                    Some(HoldReason::InsufficientWork)
                } else if departure_used[at] {
                    Some(HoldReason::DepartureOccupied)
                } else {
                    None
                };
                if let Some(reason) = blocked {
                    if returns_enabled && job.phase == FreightPhase::Cargo {
                        start_return(job, tick, reason, effects);
                    }
                    return true;
                }
                departure_used[at] = true;
                p.charge -= work;
                *heat += u64::from(work);
                let arrives = tick + job.travel_time(distance);
                job.leg = Some(Leg {
                    departed: tick,
                    arrives,
                    emergency,
                });
                effects.push(Effect::LogisticsDeparted {
                    shipment: job.id,
                    from: here,
                    to,
                    phase: job.phase,
                    arrives,
                    work,
                    emergency,
                });
                return true;
            }
            match job.phase {
                FreightPhase::Request => {
                    let p = &mut planets[at];
                    let reserve = if stations[at].supply.mode.restricted() {
                        6
                    } else {
                        SUBSTRATE_RESERVE
                    };
                    if ready_for_cargo(p) && p.charge >= 2 && p.stock >= reserve + LOAD {
                        let stock_before = p.stock;
                        p.stock -= LOAD;
                        p.charge -= 2;
                        *heat += 2;
                        *packed += u64::from(LOAD);
                        job.phase = FreightPhase::Cargo;
                        job.docked = tick;
                        if returns_enabled {
                            job.delivery_due = Some(job.delivery_due(planets, tick));
                        }
                        effects.push(Effect::OrePacked {
                            shipment: job.id,
                            supplier,
                            buyer,
                            units: LOAD,
                            stock_before,
                            work: 2,
                            delivery_due: job.delivery_due,
                        });
                    } else if tick - job.docked >= SUPPLY_WINDOW {
                        job.phase = FreightPhase::Refusal;
                        job.docked = tick;
                        effects.push(Effect::OreUnavailable {
                            shipment: job.id,
                            supplier,
                            buyer,
                        });
                    }
                    true
                }
                FreightPhase::Cargo => {
                    let cross_galaxy = planets[usize::from(supplier)].galaxy != planets[at].galaxy;
                    let shop = planets[at]
                        .surface
                        .as_mut()
                        .unwrap()
                        .settlement
                        .as_mut()
                        .unwrap();
                    if shop.ore + LOAD > ORE_LIMIT {
                        if returns_enabled {
                            start_return(job, tick, HoldReason::WarehouseFull, effects);
                        }
                        return true;
                    }
                    shop.ore += LOAD;
                    stations[at].received += u64::from(LOAD);
                    if cross_galaxy {
                        stations[at].cross_galaxy += u64::from(LOAD);
                    }
                    stations[at].retry_at = tick + stations[at].retry_delay();
                    effects.push(Effect::OreDelivered {
                        shipment: job.id,
                        buyer,
                        supplier,
                        units: LOAD,
                        hops: (job.route.len() - 1) as u8,
                        cross_galaxy,
                    });
                    false
                }
                FreightPhase::Return => {
                    planets[at].stock += LOAD;
                    let account = &mut stations[usize::from(buyer)];
                    account.returned += u64::from(LOAD);
                    account.retry_at = tick + account.retry_delay();
                    if supply_enabled {
                        account.return_notice = Some(ReturnNotice {
                            shipment: job.id,
                            route: job.route.clone(),
                            arrives: None,
                        });
                    }
                    effects.push(Effect::OreReturned {
                        shipment: job.id,
                        buyer,
                        supplier,
                        units: LOAD,
                    });
                    false
                }
                FreightPhase::Refusal => {
                    stations[at].refused += 1;
                    stations[at].retry_at = tick + stations[at].retry_delay();
                    effects.push(Effect::OreRequestClosed {
                        shipment: job.id,
                        buyer,
                        supplier,
                    });
                    false
                }
            }
        });
        for (buyer, station) in stations.iter_mut().enumerate() {
            let Some(notice) = station
                .return_notice
                .as_mut()
                .filter(|n| n.arrives.is_none())
            else {
                continue;
            };
            let supplier = *notice.route.last().unwrap();
            let p = &mut planets[usize::from(supplier)];
            if p.charge == 0 {
                continue;
            }
            p.charge -= 1;
            *heat += 1;
            let arrives = tick + signal_delay(planets, &notice.route);
            notice.arrives = Some(arrives);
            effects.push(Effect::SupplyReturnReported {
                buyer: buyer as u8,
                supplier,
                shipment: notice.shipment,
                arrives,
                work: 1,
            });
        }
        // Rotate which buyer gets to originate the next order. Routes expose relay
        // registrations, so no buyer reads an unseen supplier's inventory.
        let first_buyer = (tick % planets.len() as u64) as usize;
        for offset in 0..planets.len() {
            let buyer = (first_buyer + offset) % planets.len();
            let p = &planets[buyer];
            let station = &mut self.stations[buyer];
            let priority = station.supply.mode.restricted();
            if station.retry_at > tick
                || station.return_notice.is_some()
                || !settlement(p).is_some_and(|s| {
                    s.relay
                        && s.ore <= u16::from(priority)
                        && s.parts + s.dock <= 2 + u16::from(priority)
                })
                || self
                    .shipments
                    .iter()
                    .any(|job| usize::from(job.route[0]) == buyer)
            {
                continue;
            }
            let routes = supply_routes(planets, buyer as u8);
            if routes.is_empty() {
                continue;
            }
            let rotation = (station.attempted % routes.len() as u64) as usize;
            let alternate = station.supply.report.and_then(|report| {
                routes
                    .iter()
                    .cycle()
                    .skip(rotation)
                    .take(routes.len())
                    .filter(|route| route.last() != Some(&report.supplier))
                    .min_by_key(|route| signal_delay(planets, route))
                    .map(|route| (report.supplier, route))
            });
            let route = alternate
                .map_or(&routes[rotation], |(_, route)| route)
                .clone();
            if let Some((avoided_supplier, _)) = alternate {
                effects.push(Effect::SupplyRouteChanged {
                    planet: buyer as u8,
                    shipment: self.next_id,
                    avoided_supplier,
                    route: route.clone(),
                });
            }
            station.attempted += 1;
            effects.push(Effect::OreRequested {
                shipment: self.next_id,
                route: route.clone(),
            });
            self.shipments.push(Shipment {
                id: self.next_id,
                route,
                cursor: 0,
                phase: FreightPhase::Request,
                opened: tick,
                docked: tick,
                leg: None,
                delivery_due: None,
            });
            self.next_id += 1;
            break;
        }
    }
}

impl Station {
    fn retry_delay(&self) -> u64 {
        if self.supply.mode.restricted() {
            PRIORITY_RETRY
        } else {
            COOLDOWN
        }
    }
}

fn signal_delay(planets: &[Planet], route: &[u8]) -> u64 {
    route
        .windows(2)
        .map(|edge| road_length(planets, edge[0], edge[1]).unwrap().div_ceil(2))
        .sum::<u64>()
        + (route.len() as u64 - 2)
}

fn start_return(job: &mut Shipment, tick: u64, reason: HoldReason, effects: &mut Vec<Effect>) {
    let waited = tick - job.docked;
    if waited < RETURN_WAIT && reason != HoldReason::DeliveryExpired {
        return;
    }
    job.phase = FreightPhase::Return;
    job.docked = tick;
    effects.push(Effect::OreReturnStarted {
        shipment: job.id,
        buyer: job.route[0],
        at: job.route[job.cursor],
        supplier: *job.route.last().unwrap(),
        reason,
        waited,
    });
}

fn has_relay(p: &Planet) -> bool {
    settlement(p).is_some_and(|s| s.relay)
}

fn ready_for_cargo(p: &Planet) -> bool {
    p.operational()
        && p.surface
            .as_ref()
            .is_some_and(|s| s.season != Season::Storm)
}

fn road_length(planets: &[Planet], a: u8, b: u8) -> Option<u64> {
    let first = planets.get(usize::from(a))?;
    let second = planets.get(usize::from(b))?;
    if first.route_from == Some(b) {
        Some(u64::from(first.distance))
    } else if second.route_from == Some(a) {
        Some(u64::from(second.distance))
    } else {
        None
    }
}

fn supply_routes(planets: &[Planet], buyer: u8) -> Vec<Vec<u8>> {
    let mut routes = Vec::new();
    let mut queue = VecDeque::from([vec![buyer]]);
    while let Some(path) = queue.pop_front() {
        if path.len() >= 3 {
            routes.push(path.clone());
        }
        if path.len() == MAX_STOPS {
            continue;
        }
        let here = *path.last().unwrap();
        for (i, site) in planets.iter().enumerate() {
            let candidate = i as u8;
            if has_relay(site)
                && !path.contains(&candidate)
                && road_length(planets, here, candidate).is_some()
            {
                let mut extended = path.clone();
                extended.push(candidate);
                queue.push_back(extended);
            }
        }
    }
    routes.sort_by_key(|path| *path.last().unwrap());
    routes
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        evolution::Maintenance,
        planetary::{Settlement, Surface},
    };

    fn stations(supply: u16) -> [Planet; 3] {
        std::array::from_fn(|i| Planet {
            route_from: i.checked_sub(1).map(|parent| parent as u8),
            distance: if i == 0 { 0 } else { 4 },
            galaxy: u8::from(i == 2),
            charge: 20,
            stock: [4, 0, supply][i],
            maintenance: Some(Maintenance::default()),
            surface: Some(Surface {
                settlement: Some(Settlement {
                    founder: 1,
                    ore: 0,
                    parts: if i == 0 { 0 } else { 5 },
                    dock: 0,
                    workshop: true,
                    relay: true,
                    policy: Default::default(),
                    blueprint_from: None,
                    blueprint_trials: 0,
                    delivered: 0,
                    requesting_parts: false,
                    requesting_blueprint: false,
                    orders: vec![],
                }),
                ..Surface::default()
            }),
            ..Planet::default()
        })
    }

    fn mass(planets: &[Planet], freight: &Logistics) -> u64 {
        let (held, in_flight) = freight.material();
        planets
            .iter()
            .map(|p| u64::from(p.stock) + p.surface.as_ref().unwrap().material())
            .sum::<u64>()
            + held
            + in_flight
    }

    #[test]
    fn cargo_is_held_at_offline_relay_and_full_destination_until_delivery() -> Result<()> {
        let mut ports = stations(10);
        let mut freight = Logistics::new(ports.len());
        let total = mass(&ports, &freight);
        let mut heat = 0;
        for tick in 1..=23 {
            if tick == 13 {
                ports[1].maintenance.as_mut().unwrap().wear = Planet::WEAR_LIMIT;
            }
            if tick == 16 {
                ports[1].maintenance.as_mut().unwrap().wear = 5;
            }
            if tick == 20 {
                // An unrelated local deposit fills the buyer's warehouse before receipt.
                ports[0].stock -= ORE_LIMIT;
                ports[0]
                    .surface
                    .as_mut()
                    .unwrap()
                    .settlement
                    .as_mut()
                    .unwrap()
                    .ore = ORE_LIMIT;
            }
            if tick == 23 {
                let shop = ports[0]
                    .surface
                    .as_mut()
                    .unwrap()
                    .settlement
                    .as_mut()
                    .unwrap();
                shop.parts = shop.ore;
                shop.ore = 0;
            }
            let mut effects = vec![];
            freight.step(&mut ports, tick, &mut heat, &mut effects);
            freight.validate(&ports, tick)?;
            assert_eq!(mass(&ports, &freight), total);
            assert_eq!(
                ports.iter().map(|p| u64::from(p.charge)).sum::<u64>() + heat,
                60
            );
            if tick < 8 {
                assert_eq!(ports[2].stock, 10);
                assert_eq!(freight.material(), (0, 0));
            }
            if tick == 10 {
                let mut forged = freight.clone();
                forged.shipments[0].leg.as_mut().unwrap().arrives -= 1;
                assert!(forged.validate(&ports, tick).is_err());
            }
            if (13..=15).contains(&tick) || (20..=22).contains(&tick) {
                assert_eq!(freight.material(), (2, 0));
                assert_eq!(
                    freight.shipments[0].route[freight.shipments[0].cursor],
                    u8::from(tick <= 15)
                );
            }
            if tick < 20 {
                assert_eq!(settlement(&ports[0]).unwrap().ore, 0);
            }
            if tick == 23 {
                assert!(matches!(
                    effects.as_slice(),
                    [Effect::OreDelivered {
                        shipment: 1,
                        buyer: 0,
                        supplier: 2,
                        units: 2,
                        hops: 2,
                        cross_galaxy: true
                    }]
                ));
            }
        }
        assert_eq!(settlement(&ports[0]).unwrap().ore, 2);
        assert_eq!(settlement(&ports[1]).unwrap().ore, 0);
        assert_eq!(ports[2].stock, 8);
        assert_eq!(freight.summary().cross_galaxy, 2);
        assert!(freight.shipments.is_empty());
        assert_eq!(heat, 10);
        Ok(())
    }

    #[test]
    fn a_legacy_load_in_flight_can_return_from_a_long_offline_relay() -> Result<()> {
        let mut ports = stations(10);
        ports[1].distance = 60;
        let mut freight = Logistics::new(ports.len());
        let total = mass(&ports, &freight);
        let mut heat = 0;
        for tick in 1..=71 {
            if tick == 38 {
                let old = freight.shipments[0].clone();
                assert_eq!(old.phase, FreightPhase::Cargo);
                assert_eq!(old.leg.unwrap().arrives, 41);
                assert_eq!(old.delivery_due, None);
                freight.enable_returns(&ports, tick);
                assert_eq!(
                    freight.shipments[0],
                    Shipment {
                        delivery_due: Some(109),
                        ..old
                    }
                );
            }
            if tick == 41 {
                ports[1].maintenance.as_mut().unwrap().wear = Planet::WEAR_LIMIT;
            }
            let mut effects = vec![];
            freight.step(&mut ports, tick, &mut heat, &mut effects);
            freight.validate(&ports, tick)?;
            assert_eq!(mass(&ports, &freight), total);
            assert_eq!(
                ports.iter().map(|p| u64::from(p.charge)).sum::<u64>() + heat,
                60
            );
            assert_eq!(freight.summary().returned, if tick == 71 { 2 } else { 0 });
            assert_eq!(
                ports[2].stock,
                if (36..71).contains(&tick) { 8 } else { 10 }
            );
            if (41..=65).contains(&tick) {
                assert_eq!(freight.material(), (2, 0));
                assert_eq!(
                    freight.shipments[0].phase,
                    if tick < 65 {
                        FreightPhase::Cargo
                    } else {
                        FreightPhase::Return
                    }
                );
            }
            match tick {
                65 => assert!(matches!(
                    effects.as_slice(),
                    [Effect::OreReturnStarted {
                        shipment: 1,
                        at: 1,
                        reason: HoldReason::StationOffline,
                        waited: 24,
                        ..
                    }]
                )),
                66 => assert!(matches!(
                    effects.as_slice(),
                    [Effect::LogisticsDeparted {
                        shipment: 1,
                        from: 1,
                        to: 2,
                        phase: FreightPhase::Return,
                        arrives: 70,
                        work: 7,
                        emergency: true
                    }]
                )),
                71 => assert!(matches!(
                    effects.as_slice(),
                    [Effect::OreReturned {
                        shipment: 1,
                        buyer: 0,
                        supplier: 2,
                        units: 2
                    }]
                )),
                _ => {}
            }
        }
        assert!(freight.shipments.is_empty());
        assert_eq!(freight.stations[0].retry_at, 131);
        assert_eq!(freight.summary().received, 0);
        assert_eq!(heat, 14);
        Ok(())
    }

    #[test]
    fn a_full_destination_returns_overdue_cargo_along_each_inbound_hop() -> Result<()> {
        let mut ports = stations(10);
        let mut freight = Logistics::new(ports.len());
        freight.enable_returns(&ports, 0);
        let total = mass(&ports, &freight);
        let mut heat = 0;
        let mut legs = vec![];
        for tick in 1..=37 {
            if tick == 18 {
                ports[0].stock -= ORE_LIMIT;
                ports[0]
                    .surface
                    .as_mut()
                    .unwrap()
                    .settlement
                    .as_mut()
                    .unwrap()
                    .ore = ORE_LIMIT;
            }
            let mut effects = vec![];
            freight.step(&mut ports, tick, &mut heat, &mut effects);
            freight.validate(&ports, tick)?;
            assert_eq!(mass(&ports, &freight), total);
            for effect in effects {
                match effect {
                    Effect::OrePacked { delivery_due, .. } => assert_eq!(delivery_due, Some(25)),
                    Effect::OreReturnStarted {
                        at, reason, waited, ..
                    } => assert_eq!(
                        (tick, at, reason, waited),
                        (26, 0, HoldReason::DeliveryExpired, 8)
                    ),
                    Effect::LogisticsDeparted {
                        from,
                        to,
                        phase: FreightPhase::Return,
                        arrives,
                        emergency,
                        ..
                    } => legs.push((tick, from, to, arrives, emergency)),
                    _ => {}
                }
            }
            assert_eq!(freight.summary().returned, if tick == 37 { 2 } else { 0 });
        }
        assert_eq!(legs, vec![(27, 0, 1, 31, false), (32, 1, 2, 36, false)]);
        assert_eq!(settlement(&ports[0]).unwrap().ore, ORE_LIMIT);
        assert_eq!(ports[2].stock, 10);
        assert_eq!(freight.summary().received, 0);
        assert_eq!(heat, 16);
        Ok(())
    }

    #[test]
    fn cross_galaxy_buyer_uses_a_paid_return_report_to_select_a_faster_alternate() -> Result<()> {
        let mut ports = stations(10).to_vec();
        for distance in [20, 6] {
            ports.push(Planet {
                distance,
                ..ports[2].clone()
            });
        }
        let mut freight = Logistics::new(ports.len());
        freight.enable_returns(&ports, 0);
        freight.supply_enabled = true;
        let total = mass(&ports, &freight);
        let mut heat = 0;
        for tick in 1..=49 {
            if tick == 18 {
                ports[0].stock -= ORE_LIMIT;
                ports[0]
                    .surface
                    .as_mut()
                    .unwrap()
                    .settlement
                    .as_mut()
                    .unwrap()
                    .ore = ORE_LIMIT;
            }
            if tick == 40 {
                ports[0].stock += ORE_LIMIT;
                ports[0]
                    .surface
                    .as_mut()
                    .unwrap()
                    .settlement
                    .as_mut()
                    .unwrap()
                    .ore = 0;
            }
            let mut effects = vec![];
            for (site, planet) in ports.iter().enumerate() {
                freight.observe_supply(site, planet, tick, &mut effects);
            }
            freight.step(&mut ports, tick, &mut heat, &mut effects);
            freight.validate(&ports, tick)?;
            assert_eq!(mass(&ports, &freight), total);
            assert_eq!(
                ports.iter().map(|p| u64::from(p.charge)).sum::<u64>() + heat,
                100
            );
            assert_eq!(
                freight.stations[0].supply.mode == SupplyMode::Reroute,
                tick >= 42
            );
            match tick {
                37 => assert!(effects.iter().any(|e| matches!(e,
                    Effect::SupplyReturnReported { buyer: 0, supplier: 2, shipment: 1, arrives: 42, work: 1 }))),
                42 => assert!(effects.iter().any(|e| matches!(e,
                    Effect::SupplyPlanChanged { planet: 0, mode: SupplyMode::Reroute,
                        report: Some(ReturnReport { shipment: 1, supplier: 2, heard: 42 }), .. }))),
                49 => assert!(effects.iter().any(|e| matches!(e,
                    Effect::SupplyRouteChanged { planet: 0, shipment: 2, avoided_supplier: 2, route }
                        if route == &[0, 1, 4]))),
                _ => {}
            }
        }
        assert_eq!(freight.summary().returned, 2);
        assert_eq!(freight.shipments[0].route, [0, 1, 4]);
        assert_eq!(heat, 17);
        Ok(())
    }

    #[test]
    fn sustained_shortage_preserves_substrate_and_defers_trial_until_recovery() -> Result<()> {
        let mut ports = stations(10);
        let mut freight = Logistics::new(ports.len());
        freight.enable_returns(&ports, 0);
        freight.supply_enabled = true;
        let buyer = &mut ports[0];
        buyer.stock = 10;
        buyer.organization = Some(crate::evolution::Organization {
            founded_by: [1, 2],
            members: vec![1, 2],
            archive: 8,
            facility: false,
        });
        let shop = buyer.surface.as_mut().unwrap().settlement.as_mut().unwrap();
        shop.parts = 2;
        shop.blueprint_from = Some(1);
        let total = mass(&ports, &freight);
        let mut heat = 0;
        let mut next_id = 3;
        for tick in 1..=20 {
            let mut effects = vec![];
            let mode = freight.observe_supply(0, &ports[0], tick, &mut effects);
            assert_eq!(mode.restricted(), (6..20).contains(&tick));
            if (6..20).contains(&tick) {
                crate::planetary::step(
                    &mut ports[0],
                    0,
                    tick,
                    mode,
                    &mut next_id,
                    &mut heat,
                    &mut effects,
                );
            }
            assert_eq!(mass(&ports, &freight), total);
            assert_eq!(u64::from(ports[0].charge) + heat, 20);
            assert!(ports[0].stock >= 6);
            assert!(!ports[0].organization.as_ref().unwrap().facility);
            assert_eq!(settlement(&ports[0]).unwrap().blueprint_trials, 0);
        }
        assert_eq!(settlement(&ports[0]).unwrap().parts, 4);
        assert_eq!(settlement(&ports[0]).unwrap().ore, 2);
        assert_eq!(ports[0].stock, 6);
        assert_eq!(heat, 18);
        Ok(())
    }

    #[test]
    fn a_refusal_travels_back_without_creating_material_or_closing_early() -> Result<()> {
        let mut ports = stations(5);
        let mut freight = Logistics::new(ports.len());
        let total = mass(&ports, &freight);
        let mut heat = 0;
        let mut decision = None;
        let mut closed = None;
        for tick in 1..=70 {
            let mut effects = vec![];
            freight.step(&mut ports, tick, &mut heat, &mut effects);
            freight.validate(&ports, tick)?;
            assert_eq!(freight.material(), (0, 0));
            assert_eq!(mass(&ports, &freight), total);
            for effect in effects {
                match effect {
                    Effect::OreUnavailable { .. } => decision = Some(tick),
                    Effect::OreRequestClosed { .. } => closed = Some(tick),
                    _ => {}
                }
            }
        }
        assert_eq!((decision, closed), (Some(43), Some(50)));
        assert_eq!(freight.stations[0].refused, 1);
        assert_eq!(freight.stations[0].received, 0);
        assert_eq!(heat, 4);
        Ok(())
    }
}
