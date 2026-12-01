//! A closed, abstract game pool. All units are fictional game quanta.
use crate::world::{decimal, hash};
use anyhow::{Result, ensure};
use serde::{Deserialize, Deserializer, Serialize, de::Error};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

pub const RULES: &str = "ecology.v1;founder=1,2,0;substrate=32;work=24;body=4;reaction=2s+1w->1r+1h;birth=2r+1w->1body+1h;order=reaction,birth;allocation=largest-remainder-rotate.v1;rng=sha256-counter.v1;mutation=byte&3==0,rate-cycle-1..4";
const SUBSTRATE: u128 = 32;
const WORK: u128 = 24;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ecology {
    #[serde(with = "decimal")]
    pub seed: u128,
    pub revision: u64,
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
pub struct Cell {
    pub uptake_rate: u8,
    #[serde(with = "decimal")]
    pub reserve: u128,
}

fn genome(rate: u8) -> String {
    hash(format!("ecology.genome.v1/uptake={rate}"))
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tick {
    #[serde(deserialize_with = "decode_assimilations")]
    pub assimilations: BTreeMap<u64, u8>,
    pub births: Vec<Birth>,
}

pub(crate) fn decode_assimilations<'de, D: Deserializer<'de>>(
    d: D,
) -> Result<BTreeMap<u64, u8>, D::Error> {
    // JSON object keys enter the tagged event decoder as strings.
    BTreeMap::<String, u8>::deserialize(d)?
        .into_iter()
        .map(|(key, extent)| {
            let id = key.parse::<u64>().map_err(D::Error::custom)?;
            if id.to_string() != key {
                return Err(D::Error::custom("invalid cell ID"));
            }
            Ok((id, extent))
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Birth {
    pub parent_id: u64,
    pub child_id: u64,
    pub parent_genome: String,
    pub child_genome: String,
    pub child_rate: u8,
    pub mutation_draw: u8,
}

impl Birth {
    pub(crate) fn from_draw(parent_id: u64, child_id: u64, rate: u8, mutation_draw: u8) -> Self {
        let child_rate = if mutation_draw & 3 == 0 {
            rate % 4 + 1
        } else {
            rate
        };
        Self {
            parent_id,
            child_id,
            parent_genome: genome(rate),
            child_genome: genome(child_rate),
            child_rate,
            mutation_draw,
        }
    }
}

impl Ecology {
    pub fn genesis(seed: u64) -> Self {
        Self {
            seed: seed.into(),
            revision: 0,
            substrate: SUBSTRATE,
            usable_work: WORK,
            heat: 0,
            cells: BTreeMap::from([(
                1,
                Cell {
                    uptake_rate: 2,
                    reserve: 0,
                },
            )]),
        }
    }

    fn validate(&self) -> Result<()> {
        ensure!(self.seed <= u64::MAX.into(), "invalid seed");
        ensure!(
            !self.cells.is_empty() && self.cells.len() <= 9 && self.substrate <= SUBSTRATE,
            "invalid material inventory"
        );
        ensure!(
            self.usable_work <= WORK && self.heat <= WORK && self.usable_work + self.heat == WORK,
            "energy conservation violation"
        );
        let mut carbon = self.substrate;
        for ((&id, cell), expected) in self.cells.iter().zip(1..) {
            ensure!(
                id == expected
                    && cell.reserve <= SUBSTRATE / 2
                    && (1..=4).contains(&cell.uptake_rate),
                "invalid cell state"
            );
            carbon += 4 + 2 * cell.reserve;
        }
        ensure!(carbon == SUBSTRATE + 4, "material conservation violation");
        Ok(())
    }

    fn assimilations(&self) -> BTreeMap<u64, u8> {
        assimilation_plan(
            &self.cells,
            self.usable_work,
            self.substrate,
            self.revision,
            0,
        )
    }

    fn after_assimilation(&self, extents: &BTreeMap<u64, u8>) -> Self {
        let mut next = self.clone();
        settle_assimilation(
            &mut next.cells,
            &mut next.usable_work,
            &mut next.substrate,
            &mut next.heat,
            extents,
        );
        next
    }

    fn birth_slots(&self) -> impl Iterator<Item = (u64, u64)> + use<> {
        let first_child = self.cells.len() as u64 + 1;
        budgeted_parents(&self.cells, self.usable_work, self.revision).zip(first_child..)
    }

    fn mutation_draw(&self, parent: u64) -> u8 {
        mutation_draw(
            b"ee/ecology.v1/main/copy/uptake-mutation/0",
            self.seed as u64,
            self.revision,
            parent,
        )
    }

    pub(crate) fn plan(&self) -> Result<Tick> {
        self.validate()?;
        let assimilations = self.assimilations();
        let after = self.after_assimilation(&assimilations);
        let births = after
            .birth_slots()
            .map(|(parent, child)| {
                Birth::from_draw(
                    parent,
                    child,
                    self.cells[&parent].uptake_rate,
                    self.mutation_draw(parent),
                )
            })
            .collect();
        Ok(Tick {
            assimilations,
            births,
        })
    }

    pub(crate) fn apply(&self, tick: &Tick) -> Result<Self> {
        self.validate()?;
        ensure!(
            tick.assimilations == self.assimilations(),
            "invalid reaction allocation"
        );
        let mut next = self.after_assimilation(&tick.assimilations);
        let slots: Vec<_> = next.birth_slots().collect();
        ensure!(slots.len() == tick.births.len(), "invalid birth count");
        for ((parent, child), birth) in slots.into_iter().zip(&tick.births) {
            settle_birth(
                &mut next.cells,
                &mut next.usable_work,
                &mut next.heat,
                parent,
                child,
                birth,
            )?;
        }
        next.revision = self
            .revision
            .checked_add(1)
            .ok_or_else(|| anyhow::anyhow!("revision overflow"))?;
        next.validate()?;
        Ok(next)
    }
}

pub(crate) fn assimilation_plan(
    cells: &BTreeMap<u64, Cell>,
    work: u128,
    substrate: u128,
    revision: u64,
    penalty: u8,
) -> BTreeMap<u64, u8> {
    let demands = cells
        .iter()
        .filter_map(|(&id, cell)| {
            let rate = cell.uptake_rate.saturating_sub(penalty);
            (rate > 0).then_some((id, rate))
        })
        .collect();
    allocate(demands, work.min(substrate / 2), revision)
}

pub(crate) fn settle_assimilation(
    cells: &mut BTreeMap<u64, Cell>,
    work: &mut u128,
    substrate: &mut u128,
    heat: &mut u128,
    extents: &BTreeMap<u64, u8>,
) {
    for (&id, &extent) in extents {
        // The allocator caps aggregate substrate and work before settling.
        let extent = u128::from(extent);
        *substrate -= 2 * extent;
        *work -= extent;
        *heat += extent;
        cells.get_mut(&id).unwrap().reserve += extent;
    }
}

pub(crate) fn budgeted_parents(
    cells: &BTreeMap<u64, Cell>,
    work: u128,
    revision: u64,
) -> impl Iterator<Item = u64> + use<> {
    let eligible = cells
        .iter()
        .filter(|(_, cell)| cell.reserve >= 2)
        .map(|(&id, _)| (id, 1))
        .collect();
    allocate(eligible, work, revision).into_keys()
}

pub(crate) fn settle_birth(
    cells: &mut BTreeMap<u64, Cell>,
    work: &mut u128,
    heat: &mut u128,
    parent: u64,
    child: u64,
    birth: &Birth,
) -> Result<()> {
    let cell = cells.get_mut(&parent).unwrap();
    // Fact replay checks the saved draw and child outcome without drawing again.
    ensure!(
        *birth == Birth::from_draw(parent, child, cell.uptake_rate, birth.mutation_draw),
        "invalid birth lineage or recorded mutation"
    );
    cell.reserve -= 2;
    *work -= 1;
    *heat += 1;
    cells.insert(
        child,
        Cell {
            uptake_rate: birth.child_rate,
            reserve: 0,
        },
    );
    Ok(())
}

pub(crate) fn mutation_draw(domain: &[u8], seed: u64, revision: u64, parent: u64) -> u8 {
    // Domain pins version/branch/kernel/channel and invocation 0.
    // The remaining logical address fields are eight-byte big-endian values.
    let mut rng = Sha256::new();
    rng.update(domain);
    rng.update(seed.to_be_bytes());
    rng.update(revision.to_be_bytes());
    rng.update(parent.to_be_bytes());
    rng.finalize()[0]
}

// Divide a capped budget proportionally in integer extents. Equal remainders
// rotate through the eligible set across ticks instead of favoring the first ID.
pub(crate) fn allocate(demands: Vec<(u64, u8)>, budget: u128, revision: u64) -> BTreeMap<u64, u8> {
    let total: u128 = demands.iter().map(|&(_, demand)| u128::from(demand)).sum();
    if total <= budget {
        return demands.into_iter().collect();
    }
    let n = demands.len();
    let first = (revision % n as u64) as usize;
    let mut remaining = budget;
    let mut shares: Vec<_> = demands
        .into_iter()
        .enumerate()
        .map(|(index, (id, demand))| {
            let weighted = u128::from(demand) * budget;
            let whole = weighted / total;
            remaining -= whole;
            (id, whole as u8, weighted % total, (index + n - first) % n)
        })
        .collect();
    shares.sort_unstable_by_key(|&(_, _, remainder, tie)| (std::cmp::Reverse(remainder), tie));
    shares
        .into_iter()
        .enumerate()
        .filter_map(|(i, (id, whole, _, _))| {
            let extent = whole + u8::from((i as u128) < remaining);
            (extent > 0).then_some((id, extent))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limited_inputs_are_shared_with_rotating_ties() {
        let demands = vec![(1, 2), (2, 2), (3, 4)];
        assert_eq!(
            allocate(demands.clone(), 2, 0),
            BTreeMap::from([(1, 1), (3, 1)])
        );
        assert_eq!(
            allocate(demands.clone(), 2, 1),
            BTreeMap::from([(2, 1), (3, 1)])
        );
        assert!(allocate(demands, 0, 2).is_empty());
    }

    #[test]
    fn reserves_without_usable_work_do_not_create_births() -> Result<()> {
        let mut world = Ecology::genesis(2);
        world.substrate = 28;
        world.usable_work = 0;
        world.heat = 24;
        world.cells.get_mut(&1).unwrap().reserve = 2;
        let tick = world.plan()?;
        assert!(tick.assimilations.is_empty());
        assert!(tick.births.is_empty());
        let next = world.apply(&tick)?;
        assert_eq!(next.cells[&1].reserve, 2);
        assert_eq!(next.heat, 24);
        Ok(())
    }
}
