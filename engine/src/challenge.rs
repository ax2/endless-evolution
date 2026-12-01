use crate::regions::{Controls, RegionId, RegionalWorld, Tick};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

pub const RULES: &str = "challenge.v1;scenario=two-bays;seed=6;turns=4;credits=2;cost=1;shield=one-region-one-turn;close=one-turn;goal=2cells-per-region,4-east-substrate;engine=";
pub const TURNS: u64 = 4;
pub const CREDITS: u8 = 2;
pub const MIN_CELLS: usize = 2;
pub const MIN_EAST_SUBSTRATE: u128 = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Observe,
    ShieldWest,
    ShieldEast,
    CloseLink,
}

impl Action {
    fn cost(self) -> u8 {
        u8::from(self != Self::Observe)
    }

    fn controls(self) -> Controls {
        Controls {
            shield: match self {
                Self::ShieldWest => Some(RegionId::West),
                Self::ShieldEast => Some(RegionId::East),
                _ => None,
            },
            close_link: self == Self::CloseLink,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Challenge {
    pub world: RegionalWorld,
    pub credits: u8,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Turn {
    pub choice: Action,
    pub tick: Tick,
}

#[derive(Serialize)]
pub struct Goals {
    pub west_population: bool,
    pub east_population: bool,
    pub east_substrate: bool,
}

impl Challenge {
    pub fn genesis() -> Self {
        Self {
            world: RegionalWorld::genesis(6),
            credits: CREDITS,
        }
    }

    pub fn goals(&self) -> Goals {
        let west = &self.world.regions[&RegionId::West];
        let east = &self.world.regions[&RegionId::East];
        Goals {
            west_population: west.cells.len() >= MIN_CELLS,
            east_population: east.cells.len() >= MIN_CELLS,
            east_substrate: east.substrate >= MIN_EAST_SUBSTRATE,
        }
    }

    pub(crate) fn validate(&self) -> Result<()> {
        self.world.validate()?;
        ensure!(
            self.world.seed == 6
                && self.world.revision <= TURNS
                && self.credits <= CREDITS
                && u64::from(CREDITS - self.credits) <= self.world.revision,
            "invalid challenge state"
        );
        Ok(())
    }

    pub fn outcome(&self) -> &'static str {
        let goals = self.goals();
        if self.world.revision < TURNS {
            "running"
        } else if goals.west_population && goals.east_population && goals.east_substrate {
            "won"
        } else {
            "lost"
        }
    }

    pub fn preview(&self, choice: Action) -> Result<(Self, Turn)> {
        self.simulate(choice, None)
    }

    pub(crate) fn simulate(&self, choice: Action, tick: Option<&Tick>) -> Result<(Self, Turn)> {
        self.validate()?;
        ensure!(self.world.revision < TURNS, "E_CHALLENGE_COMPLETE");
        let credits = self
            .credits
            .checked_sub(choice.cost())
            .ok_or_else(|| anyhow::anyhow!("E_NO_CREDITS"))?;
        let (world, tick) = self.world.resolve(tick, &choice.controls())?;
        Ok((Self { world, credits }, Turn { choice, tick }))
    }
}

pub fn rules() -> &'static str {
    static RULESET: std::sync::LazyLock<String> =
        std::sync::LazyLock::new(|| format!("{RULES}{}", crate::regions::RULES));
    &RULESET
}
