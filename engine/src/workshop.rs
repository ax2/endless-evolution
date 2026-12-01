//! A bounded research and production scenario using fictional game resources.
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

pub const LIMIT: u8 = 13;
pub const RULES: &str = "workshop.v1;limit=13;stock=5p,1b;depot=6p,2b;energy=24;delivery=2;dry=8,5,6;wet=9,6,5;threshold=2;trial=1p,2w;calibrate=1p,2w;freight=2w;reserve=pulse4p2b,buffer6p1b;assembly=two-shifts-2w-each-scrap1p;qc=1w;isolated-patrol=pulse2w,buffer1w;two-stations";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Design {
    Pulse,
    Buffer,
}

impl Design {
    fn index(self) -> usize {
        match self {
            Self::Pulse => 0,
            Self::Buffer => 1,
        }
    }

    fn input(self) -> Stock {
        match self {
            Self::Pulse => Stock {
                plates: 4,
                boards: 2,
            },
            Self::Buffer => Stock {
                plates: 6,
                boards: 1,
            },
        }
    }

    fn patrol_cost(self) -> u8 {
        match self {
            Self::Pulse => 2,
            Self::Buffer => 1,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    content = "design",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum Action {
    Observe,
    Trial(Design),
    Replicate(Design),
    Calibrate(Design),
    Order,
    Reserve(Design),
    Cancel,
    Inspect,
    Launch,
    LaunchLean,
}

impl Action {
    pub const ALL: [Self; 14] = [
        Self::Observe,
        Self::Trial(Design::Pulse),
        Self::Trial(Design::Buffer),
        Self::Replicate(Design::Pulse),
        Self::Replicate(Design::Buffer),
        Self::Calibrate(Design::Pulse),
        Self::Calibrate(Design::Buffer),
        Self::Order,
        Self::Reserve(Design::Pulse),
        Self::Reserve(Design::Buffer),
        Self::Cancel,
        Self::Inspect,
        Self::Launch,
        Self::LaunchLean,
    ];
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stock {
    pub plates: u8,
    pub boards: u8,
}

impl Stock {
    fn take(&mut self, input: Self) -> Result<()> {
        ensure!(
            self.plates >= input.plates && self.boards >= input.boards,
            "E_MATERIAL"
        );
        self.plates -= input.plates;
        self.boards -= input.boards;
        Ok(())
    }

    fn add(&mut self, stock: Self) {
        self.plates += stock.plates;
        self.boards += stock.boards;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Bench {
    Dry,
    Wet,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Measurement {
    pub bench: Bench,
    pub control_error: u8,
    pub candidate_error: u8,
    pub shift: u8,
}

impl Measurement {
    fn measure(design: Design, bench: Bench, shift: u8) -> Self {
        // The two benches are separate, deterministic scenario fixtures.
        let (control_error, candidate_error) = match (design, bench) {
            (Design::Pulse, Bench::Dry) => (8, 5),
            (Design::Buffer, Bench::Dry) => (8, 6),
            (Design::Pulse, Bench::Wet) => (9, 6),
            (Design::Buffer, Bench::Wet) => (9, 5),
        };
        Self {
            bench,
            control_error,
            candidate_error,
            shift,
        }
    }

    fn supported(self) -> bool {
        self.control_error.saturating_sub(self.candidate_error) >= 2
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Evidence {
    pub trial: Option<Measurement>,
    pub replication: Option<Measurement>,
    pub qualified: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    Reserved,
    Assembling,
    AwaitingQc,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Job {
    pub design: Design,
    pub stage: Stage,
    pub material: Stock,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Transit {
    pub stock: Stock,
    pub due: u8,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Device {
    pub design: Design,
    pub material: Stock,
    pub deployed: bool,
    pub charge: u8,
    pub readings: u8,
    pub stalled: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scenario {
    pub shift: u8,
    pub stock: Stock,
    pub depot: Stock,
    pub transit: Option<Transit>,
    pub scrap: u8,
    pub work: u8,
    pub heat: u8,
    pub evidence: [Evidence; 2],
    pub job: Option<Job>,
    pub device: Option<Device>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Effect {
    Dispatch {
        due: u8,
        stock: Stock,
    },
    Arrival {
        stock: Stock,
    },
    Tested {
        design: Design,
        measurement: Measurement,
    },
    Qualified {
        design: Design,
    },
    Reserved {
        design: Design,
        stock: Stock,
    },
    Cancelled {
        returned: Stock,
    },
    Assembly {
        stage: Stage,
    },
    QcPassed {
        design: Design,
    },
    Launched {
        charge: u8,
    },
    Reading {
        station: u8,
        cost: u8,
    },
    Stalled,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Turn {
    pub choice: Action,
    pub effects: Vec<Effect>,
}

#[derive(Serialize)]
pub struct Goals {
    pub qualified: bool,
    pub inspected: bool,
    pub independent: bool,
}

impl Scenario {
    pub fn genesis() -> Self {
        Self {
            shift: 0,
            stock: Stock {
                plates: 5,
                boards: 1,
            },
            depot: Stock {
                plates: 6,
                boards: 2,
            },
            transit: None,
            scrap: 0,
            work: 24,
            heat: 0,
            evidence: Default::default(),
            job: None,
            device: None,
        }
    }

    pub fn goals(&self) -> Goals {
        Goals {
            qualified: self.evidence.iter().any(|item| item.qualified),
            inspected: self.device.is_some(),
            independent: self.device.as_ref().is_some_and(|d| d.readings == 2),
        }
    }

    pub fn outcome(&self) -> &'static str {
        if self.goals().independent {
            "won"
        } else if self.shift == LIMIT || self.device.as_ref().is_some_and(|d| d.stalled) {
            "lost"
        } else {
            "running"
        }
    }

    pub(crate) fn validate(&self) -> Result<()> {
        ensure!(
            self.shift <= LIMIT && !(self.job.is_some() && self.device.is_some()),
            "invalid workshop state"
        );
        let materials = [
            self.stock,
            self.depot,
            self.transit.as_ref().map(|t| t.stock).unwrap_or_default(),
            self.job.as_ref().map(|j| j.material).unwrap_or_default(),
            self.device.as_ref().map(|d| d.material).unwrap_or_default(),
        ];
        ensure!(
            materials.iter().map(|s| u16::from(s.plates)).sum::<u16>() + u16::from(self.scrap)
                == 11
                && materials.iter().map(|s| u16::from(s.boards)).sum::<u16>() == 3,
            "workshop material imbalance"
        );
        let charge = self.device.as_ref().map_or(0, |d| d.charge);
        ensure!(
            u16::from(self.work) + u16::from(self.heat) + u16::from(charge) == 24,
            "workshop energy imbalance"
        );
        if let Some(cargo) = &self.transit {
            ensure!(
                cargo.due > self.shift
                    && cargo.due <= self.shift + 2
                    && cargo.stock
                        == Stock {
                            plates: 6,
                            boards: 2
                        },
                "invalid transit"
            );
        }
        for (design, item) in [Design::Pulse, Design::Buffer]
            .into_iter()
            .zip(&self.evidence)
        {
            if let Some(sample) = item.trial {
                ensure!(
                    (1..=self.shift).contains(&sample.shift)
                        && sample == Measurement::measure(design, Bench::Dry, sample.shift),
                    "invalid trial"
                );
            }
            if let Some(sample) = item.replication {
                ensure!(
                    item.trial.is_some_and(|trial| trial.shift < sample.shift)
                        && sample.shift <= self.shift
                        && sample == Measurement::measure(design, Bench::Wet, sample.shift),
                    "invalid replication"
                );
            }
            ensure!(
                !item.qualified
                    || (item.trial.is_some_and(Measurement::supported)
                        && item.replication.is_some_and(Measurement::supported)),
                "unqualified process"
            );
        }
        if let Some(job) = &self.job {
            let mut required = job.design.input();
            if job.stage == Stage::AwaitingQc {
                required.plates -= 1;
            }
            ensure!(
                self.evidence[job.design.index()].qualified && job.material == required,
                "invalid job"
            );
        }
        if let Some(device) = &self.device {
            let mut required = device.design.input();
            required.plates -= 1;
            ensure!(
                self.evidence[device.design.index()].qualified
                    && device.material == required
                    && device.readings <= 2
                    && (device.deployed || (device.readings == 0 && device.charge == 0))
                    && (!device.stalled
                        || (device.deployed
                            && device.readings < 2
                            && device.charge < device.design.patrol_cost())),
                "invalid patrol state"
            );
        }
        Ok(())
    }

    pub fn preview(&self, choice: Action) -> Result<(Self, Turn)> {
        self.validate()?;
        ensure!(self.outcome() == "running", "E_CHALLENGE_COMPLETE");
        let mut next = self.clone();
        next.shift += 1;
        let mut effects = Vec::new();
        if next.transit.as_ref().is_some_and(|t| t.due == next.shift) {
            let transit = next.transit.take().unwrap();
            next.stock.add(transit.stock);
            effects.push(Effect::Arrival {
                stock: transit.stock,
            });
        }
        next.patrol(&mut effects);
        next.perform(choice, &mut effects)?;
        next.validate()?;
        Ok((next, Turn { choice, effects }))
    }

    pub(crate) fn apply(&self, turn: &Turn) -> Result<Self> {
        let (state, checked) = self.preview(turn.choice)?;
        ensure!(
            &checked == turn,
            "workshop events disagree with committed production"
        );
        Ok(state)
    }

    fn spend(&mut self, units: u8) -> Result<()> {
        ensure!(self.work >= units, "E_WORK");
        self.work -= units;
        self.heat += units;
        Ok(())
    }

    fn patrol(&mut self, effects: &mut Vec<Effect>) {
        if let Some(device) = self
            .device
            .as_mut()
            .filter(|d| d.deployed && d.readings < 2)
        {
            let cost = device.design.patrol_cost();
            if device.charge < cost {
                device.stalled = true;
                effects.push(Effect::Stalled);
            } else {
                device.charge -= cost;
                self.heat += cost;
                device.readings += 1;
                effects.push(Effect::Reading {
                    station: device.readings,
                    cost,
                });
            }
        }
    }

    fn test(&mut self, design: Design, bench: Bench, effects: &mut Vec<Effect>) -> Result<()> {
        let entry = &self.evidence[design.index()];
        match bench {
            Bench::Dry => ensure!(entry.trial.is_none(), "E_TEST_COMPLETED"),
            Bench::Wet => ensure!(
                entry.trial.is_some() && entry.replication.is_none(),
                "E_TRIAL_REQUIRED"
            ),
        }
        self.stock.take(Stock {
            plates: 1,
            boards: 0,
        })?;
        self.spend(2)?;
        self.scrap += 1;
        let measurement = Measurement::measure(design, bench, self.shift);
        let entry = &mut self.evidence[design.index()];
        match bench {
            Bench::Dry => entry.trial = Some(measurement),
            Bench::Wet => entry.replication = Some(measurement),
        }
        effects.push(Effect::Tested {
            design,
            measurement,
        });
        Ok(())
    }

    fn perform(&mut self, choice: Action, effects: &mut Vec<Effect>) -> Result<()> {
        if let Some(stage) = self.job.as_ref().map(|job| job.stage)
            && stage != Stage::AwaitingQc
            && choice != Action::Cancel
        {
            ensure!(choice == Action::Observe, "E_STATION_BUSY");
            self.spend(2)?;
            let job = self.job.as_mut().unwrap();
            job.stage = match stage {
                Stage::Reserved => Stage::Assembling,
                _ => {
                    self.scrap += 1;
                    job.material.plates -= 1;
                    Stage::AwaitingQc
                }
            };
            effects.push(Effect::Assembly { stage: job.stage });
            return Ok(());
        }
        match choice {
            Action::Observe => {}
            Action::Trial(design) => self.test(design, Bench::Dry, effects)?,
            Action::Replicate(design) => self.test(design, Bench::Wet, effects)?,
            Action::Calibrate(design) => {
                let entry = &self.evidence[design.index()];
                ensure!(
                    !entry.qualified
                        && entry.trial.is_some_and(Measurement::supported)
                        && entry.replication.is_some_and(Measurement::supported),
                    "E_REPLICATION_REQUIRED"
                );
                self.stock.take(Stock {
                    plates: 1,
                    boards: 0,
                })?;
                self.spend(2)?;
                self.scrap += 1;
                self.evidence[design.index()].qualified = true;
                effects.push(Effect::Qualified { design });
            }
            Action::Order => {
                ensure!(
                    self.depot.plates != 0 && self.transit.is_none(),
                    "E_SUPPLIER_EMPTY"
                );
                self.spend(2)?;
                let stock = std::mem::take(&mut self.depot);
                let due = self.shift + 2;
                self.transit = Some(Transit { stock, due });
                effects.push(Effect::Dispatch { due, stock });
            }
            Action::Reserve(design) => {
                ensure!(
                    self.evidence[design.index()].qualified,
                    "E_PROCESS_REQUIRED"
                );
                ensure!(
                    self.job.is_none() && self.device.is_none(),
                    "E_STATION_BUSY"
                );
                let stock = design.input();
                self.stock.take(stock)?;
                self.job = Some(Job {
                    design,
                    stage: Stage::Reserved,
                    material: stock,
                });
                effects.push(Effect::Reserved { design, stock });
            }
            Action::Cancel => {
                ensure!(
                    self.job
                        .as_ref()
                        .is_some_and(|j| j.stage == Stage::Reserved),
                    "E_RESERVED_ONLY"
                );
                let returned = self.job.take().unwrap().material;
                self.stock.add(returned);
                effects.push(Effect::Cancelled { returned });
            }
            Action::Inspect => {
                ensure!(
                    self.job
                        .as_ref()
                        .is_some_and(|j| j.stage == Stage::AwaitingQc),
                    "E_QC_REQUIRED"
                );
                self.spend(1)?;
                let job = self.job.take().unwrap();
                self.device = Some(Device {
                    design: job.design,
                    material: job.material,
                    deployed: false,
                    charge: 0,
                    readings: 0,
                    stalled: false,
                });
                effects.push(Effect::QcPassed { design: job.design });
            }
            Action::Launch | Action::LaunchLean => {
                let device = self
                    .device
                    .as_mut()
                    .filter(|d| !d.deployed)
                    .ok_or_else(|| anyhow::anyhow!("E_QC_REQUIRED"))?;
                let unit = device.design.patrol_cost();
                let charge = if choice == Action::LaunchLean {
                    unit
                } else {
                    2 * unit + 1
                };
                ensure!(self.work >= charge, "E_WORK");
                self.work -= charge;
                device.charge = charge;
                device.deployed = true;
                effects.push(Effect::Launched { charge });
            }
        }
        Ok(())
    }
}
