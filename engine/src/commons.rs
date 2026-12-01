//! Deterministic governance and logistics in two fictional settlements.
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

pub const DAYS: u8 = 6;
pub const RULES: &str = "commons.v1;seeded=two-settlements;days=6;fields=30,16;homes=8,3;order=delivery,vote,work,relief,meals,report;road=1day;lesson=1courier;practice=1workday;harvest=3,1,flood0,trained2;flood=day3+;charter=2votes,3ridge;relief=2for-stock<2,gift=2+1courier;meals=2each;material=57";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Observe,
    Teach,
    Charter,
    Gift,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Village {
    Ridge,
    River,
}

impl Village {
    fn index(self) -> usize {
        match self {
            Self::Ridge => 0,
            Self::River => 1,
        }
    }
}

const VILLAGES: [Village; 2] = [Village::Ridge, Village::River];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Knowledge {
    Unknown,
    Received,
    Practiced,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settlement {
    pub field: u8,
    pub grain: u8,
    pub knowledge: Knowledge,
    pub missed: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Cargo {
    Lesson,
    StockReport,
    Gift,
    Relief,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Shipment {
    pub kind: Cargo,
    pub from: Village,
    pub to: Village,
    pub sent_day: u8,
    pub due_day: u8,
    // Grain for Gift and Relief. Observed inventory for a StockReport.
    pub amount: u8,
}

impl Shipment {
    fn material(&self) -> u16 {
        if matches!(self.kind, Cargo::Relief | Cargo::Gift) {
            u16::from(self.amount)
        } else {
            0
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Report {
    pub observed_day: u8,
    pub grain: u8,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scenario {
    pub day: u8,
    pub villages: [Settlement; 2],
    pub charter: bool,
    pub granary: u8,
    pub consumed: u8,
    pub delivered_relief: u8,
    pub report: Option<Report>,
    pub in_transit: Vec<Shipment>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    Consent,
    RetainGrain,
    NeedReport,
    AlreadyLearned,
    AlreadyRatified,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Effect {
    Vote {
        member: Village,
        motion: Action,
        reason: Reason,
    },
    Declined {
        motion: Action,
    },
    CharterRatified {
        levy: u8,
    },
    CourierProvision {
        village: Village,
        grain: u8,
    },
    Dispatch {
        shipment: Shipment,
    },
    Arrival {
        shipment: Shipment,
    },
    Practice,
    Harvest {
        village: Village,
        grain: u8,
    },
    Meals {
        village: Village,
        served: u8,
        missed: u8,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Turn {
    pub choice: Action,
    pub effects: Vec<Effect>,
}

#[derive(Serialize)]
pub struct Goals {
    pub meals: bool,
    pub practiced: bool,
    pub relief: bool,
}

impl Scenario {
    pub fn genesis() -> Self {
        Self {
            day: 0,
            villages: [
                Settlement {
                    field: 30,
                    grain: 8,
                    knowledge: Knowledge::Practiced,
                    missed: 0,
                },
                Settlement {
                    field: 16,
                    grain: 3,
                    knowledge: Knowledge::Unknown,
                    missed: 0,
                },
            ],
            charter: false,
            granary: 0,
            consumed: 0,
            delivered_relief: 0,
            report: None,
            in_transit: Vec::new(),
        }
    }

    pub fn goals(&self) -> Goals {
        Goals {
            meals: self.villages.iter().all(|v| v.missed == 0),
            practiced: self.villages[1].knowledge == Knowledge::Practiced,
            relief: self.charter && self.delivered_relief >= 2,
        }
    }

    pub fn outcome(&self) -> &'static str {
        let g = self.goals();
        if self.day < DAYS {
            "running"
        } else if g.meals && g.practiced && g.relief {
            "won"
        } else {
            "lost"
        }
    }

    pub(crate) fn validate(&self) -> Result<()> {
        ensure!(
            self.day <= DAYS
                && self.villages[0].knowledge == Knowledge::Practiced
                && self.villages.iter().all(|v| v.missed <= 2 * self.day),
            "invalid commons state"
        );
        ensure!(
            self.report
                .is_none_or(|r| r.observed_day < self.day && r.grain <= 57),
            "invalid stock report"
        );
        ensure!(self.in_transit.len() <= 3, "invalid route capacity");
        for cargo in &self.in_transit {
            ensure!(
                cargo.sent_day == self.day && cargo.due_day == self.day + 1,
                "invalid transit schedule"
            );
            let valid = match cargo.kind {
                Cargo::StockReport => {
                    cargo.from == Village::River && cargo.to == Village::Ridge && cargo.amount <= 57
                }
                Cargo::Lesson => {
                    cargo.from == Village::Ridge && cargo.to == Village::River && cargo.amount == 0
                }
                Cargo::Gift | Cargo::Relief => {
                    cargo.from == Village::Ridge && cargo.to == Village::River && cargo.amount == 2
                }
            };
            ensure!(valid, "invalid cargo");
        }
        let home = self
            .villages
            .iter()
            .map(|v| u16::from(v.field) + u16::from(v.grain))
            .sum::<u16>();
        let cargo = self.in_transit.iter().map(Shipment::material).sum::<u16>();
        let public_cargo = self
            .in_transit
            .iter()
            .filter(|c| c.kind == Cargo::Relief)
            .map(Shipment::material)
            .sum::<u16>();
        ensure!(
            u16::from(self.granary) + u16::from(self.delivered_relief) + public_cargo
                == 3 * u16::from(self.charter),
            "public granary ledger imbalance"
        );
        ensure!(
            home + cargo + u16::from(self.granary) + u16::from(self.consumed) == 57,
            "grain conservation violation"
        );
        Ok(())
    }

    pub fn preview(&self, choice: Action) -> Result<(Self, Turn)> {
        self.validate()?;
        ensure!(self.day < DAYS, "E_CHALLENGE_COMPLETE");
        let mut next = self.clone();
        let mut effects = Vec::new();
        next.day += 1;
        next.arrive(&mut effects);
        next.motion(choice, &mut effects);
        next.harvest(&mut effects);
        if next.charter && next.granary >= 2 && next.report.is_some_and(|r| r.grain < 2) {
            next.granary -= 2;
            next.send(
                Cargo::Relief,
                Village::Ridge,
                Village::River,
                2,
                &mut effects,
            );
        }
        for village in VILLAGES {
            let v = &mut next.villages[village.index()];
            let served = v.grain.min(2);
            v.grain -= served;
            v.missed += 2 - served;
            next.consumed += served;
            effects.push(Effect::Meals {
                village,
                served,
                missed: 2 - served,
            });
        }
        next.send(
            Cargo::StockReport,
            Village::River,
            Village::Ridge,
            next.villages[1].grain,
            &mut effects,
        );
        next.validate()?;
        Ok((next, Turn { choice, effects }))
    }

    pub(crate) fn apply(&self, turn: &Turn) -> Result<Self> {
        let (next, checked) = self.preview(turn.choice)?;
        ensure!(
            &checked == turn,
            "commons events disagree with the committed decision"
        );
        Ok(next)
    }

    fn send(
        &mut self,
        kind: Cargo,
        from: Village,
        to: Village,
        amount: u8,
        events: &mut Vec<Effect>,
    ) {
        let shipment = Shipment {
            kind,
            from,
            to,
            sent_day: self.day,
            due_day: self.day + 1,
            amount,
        };
        self.in_transit.push(shipment.clone());
        events.push(Effect::Dispatch { shipment });
    }

    fn arrive(&mut self, events: &mut Vec<Effect>) {
        for shipment in std::mem::take(&mut self.in_transit) {
            match shipment.kind {
                Cargo::Lesson => self.villages[1].knowledge = Knowledge::Received,
                Cargo::StockReport => {
                    self.report = Some(Report {
                        observed_day: shipment.sent_day,
                        grain: shipment.amount,
                    })
                }
                Cargo::Gift | Cargo::Relief => {
                    self.villages[1].grain += shipment.amount;
                    if shipment.kind == Cargo::Relief {
                        self.delivered_relief += shipment.amount;
                    }
                }
            }
            events.push(Effect::Arrival { shipment });
        }
    }

    fn motion(&mut self, choice: Action, effects: &mut Vec<Effect>) {
        if choice == Action::Observe {
            return;
        }
        let ridge = &self.villages[0];
        let river = &self.villages[1];
        let (yes_ridge, yes_river) = match choice {
            Action::Teach => (
                if ridge.grain >= 4 {
                    Reason::Consent
                } else {
                    Reason::RetainGrain
                },
                if river.knowledge == Knowledge::Unknown {
                    Reason::Consent
                } else {
                    Reason::AlreadyLearned
                },
            ),
            Action::Charter => (
                if self.charter {
                    Reason::AlreadyRatified
                } else if self.report.is_none() {
                    Reason::NeedReport
                } else if ridge.grain < 6 {
                    Reason::RetainGrain
                } else {
                    Reason::Consent
                },
                if self.charter {
                    Reason::AlreadyRatified
                } else {
                    Reason::Consent
                },
            ),
            Action::Gift => (
                if ridge.grain >= 6 {
                    Reason::Consent
                } else {
                    Reason::RetainGrain
                },
                Reason::Consent,
            ),
            Action::Observe => unreachable!(),
        };
        for (member, reason) in [(Village::Ridge, yes_ridge), (Village::River, yes_river)] {
            effects.push(Effect::Vote {
                member,
                motion: choice,
                reason,
            });
        }
        if yes_ridge != Reason::Consent || yes_river != Reason::Consent {
            effects.push(Effect::Declined { motion: choice });
            return;
        }
        match choice {
            Action::Charter => {
                self.charter = true;
                self.villages[0].grain -= 3;
                self.granary += 3;
                effects.push(Effect::CharterRatified { levy: 3 });
            }
            Action::Teach | Action::Gift => {
                let (kind, grain) = if choice == Action::Teach {
                    (Cargo::Lesson, 0)
                } else {
                    (Cargo::Gift, 2)
                };
                self.villages[0].grain -= 1 + grain;
                self.consumed += 1;
                effects.push(Effect::CourierProvision {
                    village: Village::Ridge,
                    grain: 1,
                });
                self.send(kind, Village::Ridge, Village::River, grain, effects);
            }
            Action::Observe => unreachable!(),
        }
    }

    fn harvest(&mut self, effects: &mut Vec<Effect>) {
        for village in VILLAGES {
            let v = &mut self.villages[village.index()];
            let capacity = match (village, v.knowledge) {
                (Village::Ridge, _) => 3,
                (Village::River, Knowledge::Received) => {
                    v.knowledge = Knowledge::Practiced;
                    effects.push(Effect::Practice);
                    0
                }
                (Village::River, Knowledge::Practiced) => 2,
                (Village::River, Knowledge::Unknown) => u8::from(self.day < 3),
            };
            let grain = v.field.min(capacity);
            v.field -= grain;
            v.grain += grain;
            effects.push(Effect::Harvest { village, grain });
        }
    }
}
