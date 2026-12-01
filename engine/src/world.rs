use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const WORLD: &str = "world.pool";
pub const BRANCH: &str = "branch.engineering";
pub const RULES: &str =
    "pool.v1;stock=12;rate=1..4;tick=min(rate,pool);edit_cost=2;experiment=2ticks";
pub const BUILD: &str = env!("EE_BUILD");

pub fn hash(bytes: impl AsRef<[u8]>) -> String {
    format!("{:x}", Sha256::digest(bytes.as_ref()))
}

pub fn genome(rate: u8) -> String {
    hash(format!("abstract.genome.v1/uptake={rate}"))
}

// Quantities cross the save/query boundary as canonical decimal strings.
pub(crate) mod decimal {
    use serde::{Deserialize, Deserializer, Serializer, de::Error};
    pub fn serialize<S: Serializer>(value: &u128, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&value.to_string())
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<u128, D::Error> {
        let raw = String::deserialize(d)?;
        let value = raw.parse::<u128>().map_err(D::Error::custom)?;
        if value > i128::MAX as u128 || value.to_string() != raw {
            return Err(D::Error::custom("invalid resource quantity"));
        }
        Ok(value)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Snapshot {
    pub revision: u64,
    #[serde(with = "decimal")]
    pub pool: u128,
    #[serde(with = "decimal")]
    pub biomass: u128,
    #[serde(with = "decimal")]
    pub spent: u128,
    pub uptake_rate: u8,
}

impl Snapshot {
    pub fn genesis() -> Self {
        Self {
            revision: 0,
            pool: 12,
            biomass: 0,
            spent: 0,
            uptake_rate: 1,
        }
    }
    pub fn digest(&self) -> String {
        hash(serde_json::to_vec(&(WORLD, BRANCH, hash(RULES), self)).unwrap())
    }
    pub fn tick(&self) -> Delta {
        Delta::Uptake {
            amount: self.pool.min(self.uptake_rate.into()),
        }
    }
    pub fn apply(&self, d: &Delta) -> Result<Self> {
        let mut next = self.clone();
        let (amount, destination) = match d {
            Delta::Ecology { .. }
            | Delta::Regions { .. }
            | Delta::Challenge { .. }
            | Delta::Body { .. }
            | Delta::Commons { .. }
            | Delta::Evolution { .. }
            | Delta::Workshop { .. } => {
                anyhow::bail!("delta does not match pool rules")
            }
            Delta::Uptake { amount } => (*amount, &mut next.biomass),
            Delta::Edit {
                amount,
                parent,
                child,
                rate,
                grant,
                ..
            } => {
                ensure!(
                    *amount == 2 && grant == "local-player.engineer.v1",
                    "invalid engineering grant or cost"
                );
                ensure!(
                    (1..=4).contains(rate)
                        && *parent == genome(self.uptake_rate)
                        && *child == genome(*rate),
                    "invalid lineage"
                );
                next.uptake_rate = *rate;
                (*amount, &mut next.spent)
            }
        };
        next.pool = next
            .pool
            .checked_sub(amount)
            .ok_or_else(|| anyhow::anyhow!("insufficient pool"))?;
        *destination = destination
            .checked_add(amount)
            .filter(|v| *v <= i128::MAX as u128)
            .ok_or_else(|| anyhow::anyhow!("stock overflow"))?;
        next.revision = self
            .revision
            .checked_add(1)
            .ok_or_else(|| anyhow::anyhow!("revision overflow"))?;
        Ok(next)
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Delta {
    Evolution {
        turn: crate::evolution::Turn,
    },
    Workshop {
        turn: crate::workshop::Turn,
    },
    Commons {
        turn: crate::commons::Turn,
    },
    Body {
        turn: crate::body::Turn,
    },
    Challenge {
        turn: crate::challenge::Turn,
    },
    Regions {
        tick: crate::regions::Tick,
    },
    Ecology {
        tick: crate::ecology::Tick,
    },
    Uptake {
        #[serde(with = "decimal")]
        amount: u128,
    },
    Edit {
        #[serde(with = "decimal")]
        amount: u128,
        parent: String,
        child: String,
        rate: u8,
        candidate: String,
        grant: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum State {
    Evolution(crate::evolution::World),
    Workshop(crate::workshop::Scenario),
    Commons(crate::commons::Scenario),
    Body(crate::body::Scenario),
    Challenge(crate::challenge::Challenge),
    Pool(Snapshot),
    Ecology(crate::ecology::Ecology),
    Regions(crate::regions::RegionalWorld),
}

impl State {
    pub fn revision(&self) -> u64 {
        match self {
            Self::Evolution(w) => w.tick,
            Self::Pool(w) => w.revision,
            Self::Ecology(w) => w.revision,
            Self::Regions(w) => w.revision,
            Self::Challenge(w) => w.world.revision,
            Self::Body(w) => u64::from(w.turn),
            Self::Commons(w) => u64::from(w.day),
            Self::Workshop(w) => u64::from(w.shift),
        }
    }

    pub fn rules(&self) -> &'static str {
        match self {
            Self::Evolution(_) => crate::evolution::RULES,
            Self::Pool(_) => RULES,
            Self::Ecology(_) => crate::ecology::RULES,
            Self::Regions(_) => crate::regions::RULES,
            Self::Challenge(_) => crate::challenge::rules(),
            Self::Body(_) => crate::body::RULES,
            Self::Commons(_) => crate::commons::RULES,
            Self::Workshop(_) => crate::workshop::RULES,
        }
    }

    pub fn digest(&self) -> String {
        match self {
            Self::Evolution(w) => w.digest(),
            Self::Pool(w) => w.digest(),
            Self::Ecology(w) => hash(serde_json::to_vec(&(hash(self.rules()), w)).unwrap()),
            Self::Regions(w) => hash(serde_json::to_vec(&(hash(self.rules()), w)).unwrap()),
            Self::Challenge(w) => hash(serde_json::to_vec(&(hash(self.rules()), w)).unwrap()),
            Self::Body(w) => hash(serde_json::to_vec(&(hash(self.rules()), w)).unwrap()),
            Self::Commons(w) => hash(serde_json::to_vec(&(hash(self.rules()), w)).unwrap()),
            Self::Workshop(w) => hash(serde_json::to_vec(&(hash(self.rules()), w)).unwrap()),
        }
    }

    pub(crate) fn pool(self) -> Result<Snapshot> {
        match self {
            Self::Pool(w) => Ok(w),
            _ => anyhow::bail!("E_POOL_MODE_REQUIRED"),
        }
    }

    pub(crate) fn tick(&self) -> Result<Delta> {
        match self {
            Self::Evolution(w) => Ok(Delta::Evolution {
                turn: w.plan(None)?,
            }),
            Self::Pool(w) => Ok(w.tick()),
            Self::Ecology(w) => Ok(Delta::Ecology { tick: w.plan()? }),
            Self::Regions(w) => Ok(Delta::Regions { tick: w.plan()? }),
            Self::Challenge(_) | Self::Body(_) | Self::Commons(_) | Self::Workshop(_) => {
                anyhow::bail!("E_CHALLENGE_CHOICE_REQUIRED")
            }
        }
    }

    pub(crate) fn apply(&self, delta: &Delta) -> Result<Self> {
        match (self, delta) {
            (Self::Evolution(w), Delta::Evolution { turn }) => Ok(Self::Evolution(w.apply(turn)?)),
            (Self::Workshop(w), Delta::Workshop { turn }) => Ok(Self::Workshop(w.apply(turn)?)),
            (Self::Commons(w), Delta::Commons { turn }) => Ok(Self::Commons(w.apply(turn)?)),
            (Self::Body(w), Delta::Body { turn }) => Ok(Self::Body(w.apply(turn)?)),
            (Self::Ecology(w), Delta::Ecology { tick }) => Ok(Self::Ecology(w.apply(tick)?)),
            (Self::Regions(w), Delta::Regions { tick }) => Ok(Self::Regions(w.apply(tick)?)),
            (Self::Challenge(w), Delta::Challenge { turn }) => Ok(Self::Challenge(
                w.simulate(turn.choice, Some(&turn.tick))?.0,
            )),
            (Self::Pool(w), _) => Ok(Self::Pool(w.apply(delta)?)),
            _ => anyhow::bail!("delta does not match world rules"),
        }
    }
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Experiment {
    pub ticks: u8,
    pub control_gain: String,
    pub treatment_gain: String,
    pub snapshot: String,
    pub build: String,
}

pub fn experiment(world: &Snapshot, rate: u8) -> Result<Experiment> {
    let mut control = world.clone();
    let mut treatment = world.clone();
    treatment.uptake_rate = rate;
    for _ in 0..2 {
        control = control.apply(&control.tick())?;
        treatment = treatment.apply(&treatment.tick())?;
    }
    Ok(Experiment {
        ticks: 2,
        control_gain: (control.biomass - world.biomass).to_string(),
        treatment_gain: (treatment.biomass - world.biomass).to_string(),
        snapshot: world.digest(),
        build: BUILD.into(),
    })
}
