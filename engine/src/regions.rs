//! Two adjacent habitats in a closed, fictional game world.
use crate::{
    ecology::{self, Birth, Cell},
    world::decimal,
};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const RULES: &str = "regions.v1;topology=west<->east;founder=west,1,2,0;per_region=16s,12w,0h;body=4;reaction=2s+1w->1r+1h;birth=2r+1w->1body+1h;heat>=4:rate-1;order=local_reaction,local_birth,migrate;allocation=largest-remainder-rotate.v1;link=1oldcell/tick,1sourcework->1sourceheat,hotter_source_with_less_substrate;birth_rng=sha256-counter.v1;mutation=byte&3==0,rate-cycle-1..4";
const SUBSTRATE: u128 = 16;
const WORK: u128 = 12;
const HEAT_THRESHOLD: u128 = 4;
const ORDER: [RegionId; 2] = [RegionId::West, RegionId::East];

#[derive(Default)]
pub(crate) struct Controls {
    pub shield: Option<RegionId>,
    pub close_link: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RegionId {
    West,
    East,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Region {
    #[serde(with = "decimal")]
    pub substrate: u128,
    #[serde(with = "decimal")]
    pub usable_work: u128,
    #[serde(with = "decimal")]
    pub heat: u128,
    pub cells: BTreeMap<u64, Cell>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RegionalWorld {
    #[serde(with = "decimal")]
    pub seed: u128,
    pub revision: u64,
    pub regions: BTreeMap<RegionId, Region>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tick {
    pub regions: Vec<LocalStep>,
    pub migration: Option<Migration>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LocalStep {
    pub region: RegionId,
    pub uptake_penalty: u8,
    #[serde(deserialize_with = "ecology::decode_assimilations")]
    pub assimilations: BTreeMap<u64, u8>,
    pub births: Vec<Birth>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Migration {
    pub cell_id: u64,
    pub from: RegionId,
    pub to: RegionId,
    #[serde(with = "decimal")]
    pub material: u128,
}

impl RegionalWorld {
    pub fn genesis(seed: u64) -> Self {
        let empty = Region {
            substrate: SUBSTRATE,
            usable_work: WORK,
            heat: 0,
            cells: BTreeMap::new(),
        };
        let mut west = empty.clone();
        west.cells.insert(
            1,
            Cell {
                uptake_rate: 2,
                reserve: 0,
            },
        );
        Self {
            seed: seed.into(),
            revision: 0,
            regions: BTreeMap::from([(RegionId::West, west), (RegionId::East, empty)]),
        }
    }

    pub(crate) fn validate(&self) -> Result<()> {
        ensure!(self.seed <= u64::MAX.into(), "invalid seed");
        ensure!(
            ORDER.iter().all(|id| self.regions.contains_key(id)),
            "incomplete region topology"
        );
        let mut ids = BTreeSet::new();
        let mut material = 0;
        for region in self.regions.values() {
            ensure!(
                region.substrate <= SUBSTRATE && region.cells.len() <= 9,
                "invalid regional inventory"
            );
            ensure!(
                region.usable_work <= WORK
                    && region.heat <= WORK
                    && region.usable_work + region.heat == WORK,
                "regional energy conservation violation"
            );
            material += region.substrate;
            for (&id, cell) in &region.cells {
                ensure!(
                    ids.insert(id)
                        && (1..=4).contains(&cell.uptake_rate)
                        && cell.reserve <= SUBSTRATE,
                    "invalid regional cell"
                );
                material += cell_material(cell);
            }
        }
        ensure!(
            !ids.is_empty() && ids.iter().copied().eq(1..=ids.len() as u64),
            "invalid world cell IDs"
        );
        ensure!(
            material == 2 * SUBSTRATE + 4,
            "cross-region material conservation violation"
        );
        Ok(())
    }

    fn migration(&self, after: &Self) -> Option<Migration> {
        let [west, east] = ORDER;
        [(west, east), (east, west)]
            .into_iter()
            .find_map(|(from, to)| {
                let source = &after.regions[&from];
                let destination = &after.regions[&to];
                let residents = &self.regions[&from].cells;
                if residents.is_empty()
                    || source.usable_work == 0
                    || source.heat < HEAT_THRESHOLD
                    || source.heat <= destination.heat
                    || source.substrate >= destination.substrate
                {
                    return None;
                }
                // Rotate among starting residents and exclude births from this step.
                let slot = (self.revision % residents.len() as u64) as usize;
                let cell_id = *residents.keys().nth(slot).unwrap();
                Some(Migration {
                    cell_id,
                    from,
                    to,
                    material: cell_material(&source.cells[&cell_id]),
                })
            })
    }

    pub(crate) fn plan(&self) -> Result<Tick> {
        Ok(self.resolve(None, &Controls::default())?.1)
    }

    pub(crate) fn apply(&self, tick: &Tick) -> Result<Self> {
        Ok(self.resolve(Some(tick), &Controls::default())?.0)
    }

    pub(crate) fn resolve(
        &self,
        recorded: Option<&Tick>,
        controls: &Controls,
    ) -> Result<(Self, Tick)> {
        self.validate()?;
        if let Some(tick) = recorded {
            ensure!(
                tick.regions.len() == ORDER.len(),
                "invalid region step count"
            );
        }
        let mut next = self.clone();
        let mut child_ids =
            (self.regions.values().map(|r| r.cells.len()).sum::<usize>() as u64 + 1)..;
        let mut regions = Vec::with_capacity(ORDER.len());
        for (index, id) in ORDER.into_iter().enumerate() {
            let region = next.regions.get_mut(&id).unwrap();
            let uptake_penalty =
                u8::from(region.heat >= HEAT_THRESHOLD && controls.shield != Some(id));
            let assimilations = ecology::assimilation_plan(
                &region.cells,
                region.usable_work,
                region.substrate,
                self.revision,
                uptake_penalty,
            );
            let local = recorded.map(|tick| &tick.regions[index]);
            if let Some(local) = local {
                ensure!(
                    local.region == id
                        && local.uptake_penalty == uptake_penalty
                        && local.assimilations == assimilations,
                    "invalid local feedback or reaction allocation"
                );
            }
            ecology::settle_assimilation(
                &mut region.cells,
                &mut region.usable_work,
                &mut region.substrate,
                &mut region.heat,
                &assimilations,
            );
            let parents: Vec<_> =
                ecology::budgeted_parents(&region.cells, region.usable_work, self.revision)
                    .collect();
            if let Some(local) = local {
                ensure!(
                    parents.len() == local.births.len(),
                    "invalid regional birth count"
                );
            }
            let mut births = Vec::with_capacity(parents.len());
            for (index, parent) in parents.into_iter().enumerate() {
                let child = child_ids.next().unwrap();
                let birth = if let Some(local) = local {
                    local.births[index].clone()
                } else {
                    let draw = ecology::mutation_draw(
                        b"ee/regions.v1/main/copy/uptake-mutation/0",
                        self.seed as u64,
                        self.revision,
                        parent,
                    );
                    Birth::from_draw(parent, child, region.cells[&parent].uptake_rate, draw)
                };
                ecology::settle_birth(
                    &mut region.cells,
                    &mut region.usable_work,
                    &mut region.heat,
                    parent,
                    child,
                    &birth,
                )?;
                births.push(birth);
            }
            regions.push(LocalStep {
                region: id,
                uptake_penalty,
                assimilations,
                births,
            });
        }
        let migration = if controls.close_link {
            None
        } else {
            self.migration(&next)
        };
        if let Some(tick) = recorded {
            ensure!(tick.migration == migration, "invalid regional migration");
        }
        if let Some(movement) = &migration {
            let source = next.regions.get_mut(&movement.from).unwrap();
            let cell = source.cells.remove(&movement.cell_id).unwrap();
            source.usable_work -= 1;
            source.heat += 1;
            next.regions
                .get_mut(&movement.to)
                .unwrap()
                .cells
                .insert(movement.cell_id, cell);
        }
        next.revision = self
            .revision
            .checked_add(1)
            .ok_or_else(|| anyhow::anyhow!("revision overflow"))?;
        next.validate()?;
        Ok((next, Tick { regions, migration }))
    }
}

fn cell_material(cell: &Cell) -> u128 {
    4 + 2 * cell.reserve
}
