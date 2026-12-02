//! Staged reclamation of local infrastructure and worn workshop stock.
use crate::{
    evolution::{Effect, Planet},
    planetary::{PART_LIMIT, Season, Surface, settlement},
};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

pub const OUTAGE_STEPS: u8 = 18;
pub(crate) const SCRAP_RESERVE: u16 = 2;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecoverySource {
    Launchpad,
    WornParts,
}

impl RecoverySource {
    fn units(self) -> u16 {
        match self {
            Self::Launchpad => 3,
            Self::WornParts => SCRAP_RESERVE,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum RecoveryStage {
    Sorting,
    Remanufacturing,
    Inspection,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Batch {
    pub source: RecoverySource,
    pub stage: RecoveryStage,
    pub started: u64,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Recovery {
    pub outage: u8,
    pub dismantled: u64,
    pub reconditioned: u64,
    pub produced: u64,
    pub batch: Option<Batch>,
}

impl Recovery {
    pub fn material(&self) -> u64 {
        self.batch
            .map_or(0, |batch| u64::from(batch.source.units()))
    }

    pub(crate) fn validate(&self, planet: &Planet, tick: u64) -> Result<()> {
        ensure!(
            self.outage <= OUTAGE_STEPS
                && self.dismantled <= tick
                && self.reconditioned <= tick
                && self.batch.is_none_or(|batch| {
                    batch.started > 0
                        && batch.started <= tick
                        && tick - batch.started >= u64::from(batch.stage as u8)
                }),
            "invalid recovery batch"
        );
        let pad_reserved = self
            .batch
            .is_some_and(|batch| batch.source == RecoverySource::Launchpad);
        if pad_reserved {
            ensure!(
                planet
                    .organization
                    .as_ref()
                    .is_some_and(|org| !org.facility),
                "dismantled equipment is still installed"
            );
        }
        let pads = self.dismantled.checked_sub(u64::from(pad_reserved));
        ensure!(
            pads.is_some_and(|count| 2 * count + self.reconditioned == self.produced)
                && (settlement(planet).is_some_and(|s| s.workshop) || *self == Self::default()),
            "invalid recovery production total"
        );
        Ok(())
    }
}

pub(crate) fn step(
    planet: &mut Planet,
    surface: &mut Surface,
    site: u8,
    tick: u64,
    heat: &mut u64,
    effects: &mut Vec<Effect>,
) {
    let (Some(recovery), Some(maintenance), Some(shop), Some(org)) = (
        &mut planet.recovery,
        &mut planet.maintenance,
        &mut surface.settlement,
        &mut planet.organization,
    ) else {
        return;
    };
    if !shop.workshop {
        return;
    }
    let aid = planet.council.as_ref().unwrap();
    let needs_parts = shop.parts + shop.dock == 0 && aid.reserve.is_none();
    let stalled = maintenance.wear >= Planet::WEAR_LIMIT && needs_parts && shop.ore == 0;
    recovery.outage = if stalled {
        (recovery.outage + 1).min(OUTAGE_STEPS)
    } else {
        0
    };

    if surface.season == Season::Storm || (surface.bodies.is_empty() && org.members.len() < 2) {
        return;
    }
    if let Some(batch) = recovery.batch {
        let parts = batch.source.units() - 1;
        let (stage, work) = match batch.stage {
            RecoveryStage::Sorting => (Some(RecoveryStage::Remanufacturing), 3),
            RecoveryStage::Remanufacturing => (Some(RecoveryStage::Inspection), 4),
            RecoveryStage::Inspection if shop.parts + parts <= PART_LIMIT => (None, 2),
            RecoveryStage::Inspection => return,
        };
        if planet.charge < work {
            return;
        }
        planet.charge -= work;
        *heat += u64::from(work);
        if let Some(stage) = stage {
            recovery.batch = Some(Batch { stage, ..batch });
            effects.push(Effect::RecoveryProgress {
                planet: site,
                source: batch.source,
                stage,
                work,
            });
        } else {
            shop.parts += parts;
            planet.stock += 1;
            recovery.batch = None;
            recovery.produced += u64::from(parts);
            if batch.source == RecoverySource::WornParts {
                recovery.reconditioned += 1;
            }
            effects.push(Effect::RecoveryCompleted {
                planet: site,
                source: batch.source,
                parts,
                residue: 1,
                work,
            });
        }
        return;
    }

    if planet.charge < 2 || aid.pending.as_ref().is_some_and(|request| request.approved) {
        return;
    }
    let source = if maintenance.scrap >= SCRAP_RESERVE
        && shop.parts + shop.dock <= 1
        && aid.reserve.is_none()
    {
        maintenance.scrap -= SCRAP_RESERVE;
        RecoverySource::WornParts
    } else if recovery.outage == OUTAGE_STEPS && org.facility {
        org.facility = false;
        recovery.dismantled += 1;
        RecoverySource::Launchpad
    } else {
        return;
    };
    planet.charge -= 2;
    *heat += 2;
    recovery.batch = Some(Batch {
        source,
        stage: RecoveryStage::Sorting,
        started: tick,
    });
    effects.push(Effect::RecoveryStarted {
        planet: site,
        source,
        material: source.units(),
        work: 2,
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        evolution::{Maintenance, Organization, RuleUpgrade, World},
        planetary::{self, Settlement},
        relief::Council,
    };

    #[test]
    fn new_world_can_still_reach_the_second_galaxy() -> Result<()> {
        let mut world = World::inhabited();
        for _ in 0..3200 {
            let turn = world.plan_with_upgrade(None, RuleUpgrade::Latest)?;
            world = world.apply(&turn)?;
            if world.scale() == "intergalactic" {
                return Ok(());
            }
        }
        anyhow::bail!("new world stopped short of the second galaxy");
    }

    #[test]
    fn recovery_reserves_real_material_pauses_and_repairs_an_offline_workshop() -> Result<()> {
        let mut p = Planet {
            charge: 40,
            organization: Some(Organization {
                facility: true,
                archive: 8,
                founded_by: [1, 2],
                members: vec![1, 2],
            }),
            maintenance: Some(Maintenance {
                wear: Planet::WEAR_LIMIT,
                scrap: 0,
            }),
            council: Some(Council::default()),
            recovery: Some(Recovery {
                outage: OUTAGE_STEPS - 1,
                ..Recovery::default()
            }),
            surface: Some(Surface {
                settlement: Some(Settlement {
                    founder: 1,
                    ore: 0,
                    parts: 0,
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
        };
        let material = |p: &Planet| {
            u64::from(p.stock + p.maintenance.as_ref().unwrap().scrap)
                + p.surface.as_ref().unwrap().material()
                + p.recovery.as_ref().unwrap().material()
                + if p.organization.as_ref().unwrap().facility {
                    3
                } else {
                    0
                }
        };
        let original = material(&p);
        let mut heat = 0;
        let mut effects = Vec::new();
        let mut next_id = 3;
        for tick in 18..=23 {
            p.surface.as_mut().unwrap().season = if tick == 19 {
                Season::Storm
            } else {
                Season::Mild
            };
            planetary::step(
                &mut p,
                0,
                tick,
                crate::supply::SupplyMode::Routine,
                &mut next_id,
                &mut heat,
                &mut effects,
            );
            assert_eq!(material(&p), original);
            assert_eq!(u64::from(p.charge) + heat, 40);
            let recovery = p.recovery.as_ref().unwrap();
            recovery.validate(&p, tick)?;
            assert!(!p.organization.as_ref().unwrap().facility);
            if tick < 22 {
                assert_eq!(settlement(&p).unwrap().parts, 0);
                assert_eq!(recovery.material(), 3);
                if tick <= 19 {
                    assert_eq!(recovery.batch.unwrap().stage, RecoveryStage::Sorting);
                    assert_eq!(heat, 2);
                }
            }
            if tick == 22 {
                assert_eq!(recovery.produced, 2);
                assert_eq!(settlement(&p).unwrap().parts, 2);
                assert_eq!(p.stock, 1);
                assert_eq!(heat, 11);
            }
        }
        assert!(p.operational());
        assert_eq!(settlement(&p).unwrap().parts, 1);
        assert!(
            effects
                .iter()
                .any(|effect| matches!(effect, Effect::EquipmentServiced { .. }))
        );

        // A later outage wears out the second reclaimed part. The shop uses both worn parts.
        p.maintenance.as_mut().unwrap().wear = Planet::WEAR_LIMIT;
        for tick in 24..=27 {
            planetary::step(
                &mut p,
                0,
                tick,
                crate::supply::SupplyMode::Routine,
                &mut next_id,
                &mut heat,
                &mut effects,
            );
            assert_eq!(material(&p), original);
            assert_eq!(u64::from(p.charge) + heat, 40);
            p.recovery.as_ref().unwrap().validate(&p, tick)?;
        }
        let recovery = p.recovery.as_ref().unwrap();
        assert_eq!(recovery.reconditioned, 1);
        assert_eq!(recovery.produced, 3);
        assert_eq!(settlement(&p).unwrap().parts, 1);
        assert_eq!(p.stock, 2);
        Ok(())
    }
}
