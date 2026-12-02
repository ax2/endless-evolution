//! Local mutual-aid rules. A council sees neighboring requests only after their signal arrives.
use crate::{
    evolution::{Effect, Planet},
    planetary::{Freight, Season, Transfer, settlement},
};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub const SHORTAGE_STEPS: u8 = 6;
pub const RESERVE_FLOOR: u16 = 3;
const APPEAL_INTERVAL: u64 = 48;
pub(crate) const LOAD: u16 = 2;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Petition {
    pub issued: u64,
    pub requester: u8,
    pub donor: u8,
    pub wear: u8,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pending {
    pub petition: Petition,
    pub approved: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stock {
    pub petition: Petition,
    pub units: u16,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Council {
    pub shortage: u8,
    pub next_appeal: u64,
    pub last_peer: Option<u8>,
    pub pending: Option<Pending>,
    pub inbox: Vec<Petition>,
    pub reserve: Option<Stock>,
    pub sent: u64,
    pub received: u64,
    pub spent: u64,
    pub declined: u64,
}

impl Council {
    pub fn material(&self) -> u64 {
        self.reserve
            .as_ref()
            .map_or(0, |stock| u64::from(stock.units))
    }

    pub(crate) fn use_part(&mut self) -> Option<Petition> {
        let stock = self.reserve.as_mut()?;
        let petition = stock.petition;
        stock.units -= 1;
        self.spent += 1;
        if stock.units == 0 {
            self.reserve = None;
        }
        Some(petition)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReliefDecision {
    Approve,
    ProtectReserve,
    ProtectWorkshop,
    Storm,
    InsufficientWork,
}

fn connected_distance(planets: &[Planet], a: u8, b: u8) -> Option<u64> {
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

fn relay(planet: &Planet) -> bool {
    settlement(planet).is_some_and(|s| s.relay)
}

pub(crate) fn validate(traffic: &[Transfer], planets: &[Planet], tick: u64) -> Result<()> {
    let valid_petition = |petition: Petition| {
        petition.issued > 0
            && petition.issued <= tick
            && (8..=Planet::WEAR_LIMIT).contains(&petition.wear)
            && connected_distance(planets, petition.requester, petition.donor)
                .is_some_and(|d| d >= 2)
            && relay(&planets[usize::from(petition.requester)])
            && relay(&planets[usize::from(petition.donor)])
    };
    let mut carried = 0;
    for trip in traffic.iter().filter(|t| t.freight.is_relief()) {
        let petition = trip
            .petition
            .expect("relief payload checked in freight validation");
        ensure!(valid_petition(petition), "invalid relief ticket");
        let distance = connected_distance(planets, petition.requester, petition.donor).unwrap();
        let signal_time = distance.div_ceil(2);
        let timing = match trip.freight {
            Freight::ReliefPetition => trip.arrives == petition.issued + signal_time,
            Freight::ReliefParts => {
                (petition.issued + signal_time + distance..=tick + distance).contains(&trip.arrives)
            }
            _ => (petition.issued + 2 * signal_time..=tick + signal_time).contains(&trip.arrives),
        };
        carried += u64::from(trip.units);
        let endpoints = if trip.freight == Freight::ReliefPetition {
            (petition.requester, petition.donor)
        } else {
            (petition.donor, petition.requester)
        };
        ensure!(
            timing
                && (trip.from, trip.to) == endpoints
                && planets[usize::from(petition.requester)]
                    .council
                    .as_ref()
                    .unwrap()
                    .pending
                    .as_ref()
                    .is_some_and(|pending| pending.petition == petition),
            "relief trip does not match petition"
        );
    }
    let mut sent = 0;
    let mut received = 0;
    for (i, planet) in planets.iter().enumerate() {
        let site = i as u8;
        let council = planet.council.as_ref().unwrap();
        if !relay(planet) {
            ensure!(*council == Council::default(), "relief requires a relay");
            continue;
        }
        ensure!(
            council.shortage <= SHORTAGE_STEPS
                && council.next_appeal <= tick + APPEAL_INTERVAL
                && council.sent <= tick * u64::from(LOAD)
                && council.received <= tick * u64::from(LOAD)
                && council.declined <= tick
                && council.spent.checked_add(council.material()) == Some(council.received)
                && council
                    .last_peer
                    .is_none_or(|peer| connected_distance(planets, site, peer).is_some())
                && council.reserve.as_ref().is_none_or(|stock| {
                    (1..=LOAD).contains(&stock.units)
                        && stock.petition.requester == site
                        && valid_petition(stock.petition)
                }),
            "invalid relief reserve"
        );
        sent += council.sent;
        received += council.received;
        let mut requests = BTreeSet::new();
        for &petition in &council.inbox {
            ensure!(
                petition.donor == site
                    && valid_petition(petition)
                    && requests.insert(petition)
                    && planets[usize::from(petition.requester)]
                        .council
                        .as_ref()
                        .unwrap()
                        .pending
                        .as_ref()
                        .is_some_and(|pending| !pending.approved && pending.petition == petition),
                "invalid relief inbox"
            );
        }
        let Some(pending) = &council.pending else {
            continue;
        };
        let petition = pending.petition;
        ensure!(
            council.reserve.is_none()
                && petition.requester == site
                && council.last_peer == Some(petition.donor)
                && valid_petition(petition),
            "invalid outgoing relief petition"
        );
        let inbox = &planets[usize::from(petition.donor)]
            .council
            .as_ref()
            .unwrap()
            .inbox;
        let mut traffic_for_ticket = traffic.iter().filter(|t| t.petition == Some(petition));
        let first = traffic_for_ticket.next();
        let second = traffic_for_ticket.next();
        let valid = match (pending.approved, inbox.contains(&petition), first, second) {
            (false, true, None, None) => true,
            (false, false, Some(signal), None) => matches!(
                signal.freight,
                Freight::ReliefPetition | Freight::ReliefRejected
            ),
            (false, false, Some(signal), Some(cargo)) => {
                let distance =
                    connected_distance(planets, petition.requester, petition.donor).unwrap();
                signal.freight == Freight::ReliefApproved
                    && cargo.freight == Freight::ReliefParts
                    && signal.arrives + distance / 2 == cargo.arrives
            }
            (true, false, Some(cargo), None) => cargo.freight == Freight::ReliefParts,
            _ => false,
        };
        ensure!(
            valid && traffic_for_ticket.next().is_none(),
            "invalid relief itinerary"
        );
    }
    ensure!(
        sent == received + carried,
        "relief delivery ledger imbalance"
    );
    Ok(())
}

pub(crate) fn receive(planet: &mut Planet, trip: &Transfer, tick: u64) {
    let petition = trip.petition.unwrap();
    let council = planet.council.as_mut().unwrap();
    match trip.freight {
        Freight::ReliefPetition => council.inbox.push(petition),
        Freight::ReliefApproved => council.pending.as_mut().unwrap().approved = true,
        Freight::ReliefRejected => {
            council.pending = None;
            council.next_appeal = tick + APPEAL_INTERVAL;
        }
        Freight::ReliefParts => {
            council.pending = None;
            council.next_appeal = tick + APPEAL_INTERVAL;
            council.received += u64::from(trip.units);
            council.reserve = Some(Stock {
                petition,
                units: trip.units,
            });
        }
        _ => unreachable!("ordinary freight does not enter the relief system"),
    }
}

pub(crate) fn dispatch(
    traffic: &mut Vec<Transfer>,
    planets: &mut [Planet],
    tick: u64,
    heat: &mut u64,
    effects: &mut Vec<Effect>,
) {
    for donor in 0..planets.len() {
        let origin = &planets[donor];
        if origin.charge == 0 || !relay(origin) {
            continue;
        }
        // Oldest petition first. At equal age the requester index settles the tie.
        let Some((index, &petition)) = origin
            .council
            .as_ref()
            .unwrap()
            .inbox
            .iter()
            .enumerate()
            .min_by_key(|(_, petition)| **petition)
        else {
            continue;
        };
        let distance = connected_distance(planets, petition.requester, petition.donor).unwrap();
        let wear = origin.maintenance.as_ref().unwrap().wear;
        let parts = settlement(origin).unwrap().parts;
        let decision = if parts < RESERVE_FLOOR + LOAD {
            ReliefDecision::ProtectReserve
        } else if wear >= 8 {
            ReliefDecision::ProtectWorkshop
        } else if origin.surface.as_ref().unwrap().season == Season::Storm {
            ReliefDecision::Storm
        } else if origin.charge < 5 {
            ReliefDecision::InsufficientWork
        } else {
            ReliefDecision::Approve
        };
        let origin = &mut planets[donor];
        let council = origin.council.as_mut().unwrap();
        council.inbox.remove(index);
        effects.push(Effect::ReliefDecided {
            planet: donor as u8,
            petition,
            decision,
            available_parts: parts,
            wear,
        });
        origin.charge -= 1;
        *heat += 1;
        let approved = decision == ReliefDecision::Approve;
        send(
            traffic,
            effects,
            Transfer {
                from: donor as u8,
                to: petition.requester,
                freight: if approved {
                    Freight::ReliefApproved
                } else {
                    Freight::ReliefRejected
                },
                units: 0,
                arrives: tick + distance.div_ceil(2),
                petition: Some(petition),
            },
        );
        if approved {
            origin.charge -= 4;
            *heat += 4;
            origin
                .surface
                .as_mut()
                .unwrap()
                .settlement
                .as_mut()
                .unwrap()
                .parts -= LOAD;
            council.sent += u64::from(LOAD);
            send(
                traffic,
                effects,
                Transfer {
                    from: donor as u8,
                    to: petition.requester,
                    freight: Freight::ReliefParts,
                    units: LOAD,
                    arrives: tick + distance,
                    petition: Some(petition),
                },
            );
        } else {
            council.declined += 1;
        }
    }
    for requester in 0..planets.len() {
        let Some(s) = settlement(&planets[requester]).filter(|s| s.relay) else {
            continue;
        };
        let p = &planets[requester];
        let wear = p.maintenance.as_ref().unwrap().wear;
        let council = p.council.as_ref().unwrap();
        let shortage = if wear >= 8 && s.parts + s.dock == 0 && council.reserve.is_none() {
            (council.shortage + 1).min(SHORTAGE_STEPS)
        } else {
            0
        };
        let ready = shortage == SHORTAGE_STEPS
            && p.charge > 0
            && council.pending.is_none()
            && tick >= council.next_appeal;
        let peer = if ready {
            let peers = planets.iter().enumerate().filter_map(|(i, candidate)| {
                let distance = connected_distance(planets, requester as u8, i as u8)?;
                (relay(candidate) && distance >= 2).then_some((i as u8, distance))
            });
            peers.min_by_key(|(peer, _)| {
                (council.last_peer.is_some_and(|last| *peer <= last), *peer)
            })
        } else {
            None
        };
        let origin = &mut planets[requester];
        let council = origin.council.as_mut().unwrap();
        council.shortage = shortage;
        if let Some((donor, distance)) = peer {
            let petition = Petition {
                issued: tick,
                requester: requester as u8,
                donor,
                wear,
            };
            council.pending = Some(Pending {
                petition,
                approved: false,
            });
            council.last_peer = Some(donor);
            origin.charge -= 1;
            *heat += 1;
            send(
                traffic,
                effects,
                Transfer {
                    from: requester as u8,
                    to: donor,
                    freight: Freight::ReliefPetition,
                    units: 0,
                    arrives: tick + distance.div_ceil(2),
                    petition: Some(petition),
                },
            );
        }
    }
}

fn send(traffic: &mut Vec<Transfer>, effects: &mut Vec<Effect>, transfer: Transfer) {
    effects.push(Effect::TransferSent {
        transfer: transfer.clone(),
    });
    traffic.push(transfer);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        evolution::Maintenance,
        planetary::{self, Policy, Settlement, Surface},
    };

    #[test]
    fn delayed_petitions_compete_for_local_reserve_and_cargo_repairs_offline_equipment()
    -> Result<()> {
        let planet = |route: Option<u8>, parts, wear| Planet {
            charge: 40,
            route_from: route,
            distance: route.map_or(0, |_| 8),
            maintenance: Some(Maintenance { wear, scrap: 0 }),
            council: Some(Council::default()),
            surface: Some(Surface {
                settlement: Some(Settlement {
                    founder: 1,
                    ore: 0,
                    parts,
                    dock: 0,
                    workshop: true,
                    relay: true,
                    policy: Policy::Balance,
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
        };
        let mut worlds = [
            planet(None, 0, 12),
            planet(Some(0), 6, 0),
            planet(Some(1), 0, 12),
        ];
        let mut traffic = Vec::new();
        let mut heat = 0;
        let mut sequence = 2;
        for tick in 1..=18 {
            let mut effects = Vec::new();
            planetary::arrive(&mut traffic, &mut worlds, tick, &mut effects);
            for (i, p) in worlds.iter_mut().enumerate() {
                planetary::step(
                    p,
                    i as u8,
                    tick,
                    crate::supply::SupplyMode::Routine,
                    &mut sequence,
                    &mut heat,
                    &mut effects,
                );
            }
            dispatch(&mut traffic, &mut worlds, tick, &mut heat, &mut effects);
            planetary::validate_transit(&traffic, &worlds, tick)?;
            validate(&traffic, &worlds, tick)?;
            let total_parts: u64 = worlds
                .iter()
                .map(|p| {
                    u64::from(
                        p.stock
                            + settlement(p).unwrap().parts
                            + p.maintenance.as_ref().unwrap().scrap,
                    ) + p.council.as_ref().unwrap().material()
                })
                .sum::<u64>()
                + traffic
                    .iter()
                    .map(|trip| u64::from(trip.units))
                    .sum::<u64>();
            assert_eq!(total_parts, 6);
            assert_eq!(
                heat + worlds.iter().map(|p| u64::from(p.charge)).sum::<u64>(),
                120
            );
            if tick < 10 {
                assert!(
                    !effects
                        .iter()
                        .any(|e| matches!(e, Effect::ReliefDecided { .. }))
                );
                assert_eq!(settlement(&worlds[1]).unwrap().parts, 6);
            }
            if (10..18).contains(&tick) {
                assert!(!worlds[0].operational());
                let pending = worlds[0]
                    .council
                    .as_ref()
                    .unwrap()
                    .pending
                    .as_ref()
                    .unwrap();
                assert_eq!(pending.approved, tick >= 14);
                assert_eq!(worlds[0].council.as_ref().unwrap().received, 0);
            }
            if tick == 11 {
                assert!(effects.iter().any(|e| matches!(
                    e,
                    Effect::ReliefDecided {
                        decision: ReliefDecision::ProtectReserve,
                        available_parts: 4,
                        ..
                    }
                )));
            }
            if tick == 18 {
                assert!(
                    effects
                        .iter()
                        .any(|e| matches!(e, Effect::ReliefUsed { planet: 0, .. }))
                );
            }
        }
        assert!(worlds[0].operational());
        assert_eq!(worlds[0].council.as_ref().unwrap().material(), 1);
        assert_eq!(worlds[2].council.as_ref().unwrap().received, 0);
        assert!(worlds[2].council.as_ref().unwrap().pending.is_none());
        assert_eq!(settlement(&worlds[1]).unwrap().parts, 4);
        Ok(())
    }
}
