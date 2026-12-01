//! A bounded, fictional tissue graph for the second playable scenario.
use crate::{ecology::allocate, world::hash};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

pub const RULES: &str = "body.v1;origin=seeded-body-prototype;turns=6;food=24,20;work=48,40;core=2;links=core-conduit-shell;conduit=2;whole-shell=2;uptake=3+1work-per-unit;flow=2+1work;maintenance=1core-to-debris;shock=turn3-exposed-shell-1;move=whole-shell+2work;repair=1distal+1work;release=3distal+2work;offspring=2core+1reserve;conserve=46material,88energy";
pub const TURNS: u8 = 6;
const PATCHES: [Site; 2] = [Site::Shelf, Site::Cove];
const FOUNDER_GENOME: Genome = Genome { uptake: 3, flow: 2 };

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Site {
    Shelf,
    Cove,
}

impl Site {
    fn index(self) -> usize {
        match self {
            Self::Shelf => 0,
            Self::Cove => 1,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Observe,
    Shelter,
    Repair,
    Release,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Patch {
    pub food: u8,
    pub work: u8,
    pub heat: u8,
    pub debris: u8,
}

impl Patch {
    fn spend(&mut self, amount: u8) {
        self.work -= amount;
        self.heat += amount;
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Body {
    pub genome: Genome,
    pub site: Site,
    pub age: u8,
    pub core: u8,
    pub distal: u8,
    pub conduit: bool,
    pub shell: u8,
    pub maintained: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Genome {
    pub uptake: u8,
    pub flow: u8,
}

impl Genome {
    fn digest(self) -> String {
        hash(format!(
            "body.genome.v1/core:{}/conduit:{}",
            self.uptake, self.flow
        ))
    }
}

impl Body {
    fn initial(site: Site, core: u8, genome: Genome) -> Self {
        Self {
            genome,
            site,
            core,
            age: 0,
            distal: 0,
            conduit: false,
            shell: 0,
            maintained: false,
        }
    }

    fn material(&self) -> u16 {
        2 + u16::from(self.core)
            + u16::from(self.distal)
            + 2 * u16::from(self.conduit)
            + u16::from(self.shell)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scenario {
    pub turn: u8,
    pub patches: [Patch; 2],
    // Index 0 is the seeded parent. Index 1 is a detached offspring.
    pub bodies: Vec<Body>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Effect {
    Moved {
        from: Site,
        to: Site,
        material: u16,
    },
    Damage {
        body: u8,
        site: Site,
    },
    Uptake {
        body: u8,
        amount: u8,
    },
    Supply {
        body: u8,
        amount: u8,
    },
    Conduit {
        body: u8,
    },
    Shell {
        body: u8,
    },
    Maintenance {
        body: u8,
        paid: bool,
    },
    Repaired {
        body: u8,
    },
    Released {
        parent: u8,
        child: u8,
        site: Site,
        genome: String,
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
    pub conduit: bool,
    pub shell: bool,
    pub offspring: bool,
}

impl Scenario {
    pub fn genesis() -> Self {
        Self {
            turn: 0,
            patches: [
                Patch {
                    food: 24,
                    work: 48,
                    heat: 0,
                    debris: 0,
                },
                Patch {
                    food: 20,
                    work: 40,
                    heat: 0,
                    debris: 0,
                },
            ],
            bodies: vec![Body::initial(Site::Shelf, 0, FOUNDER_GENOME)],
        }
    }

    pub fn goals(&self) -> Goals {
        Goals {
            conduit: self.bodies[0].conduit,
            shell: self.bodies[0].shell == 2 && self.bodies[0].maintained,
            offspring: self
                .bodies
                .get(1)
                .is_some_and(|child| child.conduit && child.maintained && child.core > 0),
        }
    }

    pub fn outcome(&self) -> &'static str {
        let goals = self.goals();
        if self.turn < TURNS {
            "running"
        } else if goals.conduit && goals.shell && goals.offspring {
            "won"
        } else {
            "lost"
        }
    }

    pub(crate) fn validate(&self) -> Result<()> {
        ensure!(
            self.turn <= TURNS && (1..=2).contains(&self.bodies.len()),
            "invalid body scenario"
        );
        ensure!(
            self.bodies[0].age == self.turn
                && self.bodies.iter().all(|b| b.age <= self.turn
                    && b.genome == FOUNDER_GENOME
                    && b.core <= 6
                    && b.distal <= 5
                    && b.shell <= 2
                    && (b.conduit || (b.distal == 0 && b.shell == 0))
                    && (b.age > 0 || !b.maintained)),
            "invalid tissue state"
        );
        let mut material = self.bodies.iter().map(Body::material).sum::<u16>();
        for (patch, budget) in self.patches.iter().zip([48, 40]) {
            ensure!(
                u16::from(patch.work) + u16::from(patch.heat) == budget,
                "patch energy imbalance"
            );
            material += u16::from(patch.food) + u16::from(patch.debris);
        }
        ensure!(material == 46, "body material imbalance");
        Ok(())
    }

    pub fn preview(&self, choice: Action) -> Result<(Self, Turn)> {
        self.validate()?;
        ensure!(self.turn < TURNS, "E_CHALLENGE_COMPLETE");
        let mut next = self.clone();
        let mut effects = Vec::new();
        next.turn += 1;
        if choice == Action::Shelter {
            let parent = &mut next.bodies[0];
            ensure!(
                parent.site == Site::Shelf && parent.shell == 2 && parent.maintained,
                "E_MOVE_NEEDS_SHELL"
            );
            let source = &mut next.patches[Site::Shelf.index()];
            ensure!(source.work >= 2, "E_WORK");
            source.spend(2);
            effects.push(Effect::Moved {
                from: Site::Shelf,
                to: Site::Cove,
                material: parent.material(),
            });
            parent.site = Site::Cove;
        }
        if next.turn == 3 {
            for (index, body) in next.bodies.iter_mut().enumerate() {
                if body.site == Site::Shelf && body.shell > 0 {
                    body.shell -= 1;
                    next.patches[Site::Shelf.index()].debris += 1;
                    effects.push(Effect::Damage {
                        body: index as u8 + 1,
                        site: body.site,
                    });
                }
            }
        }
        for site in PATCHES {
            let patch = &mut next.patches[site.index()];
            let requests = next
                .bodies
                .iter()
                .enumerate()
                .filter(|(_, body)| body.site == site && body.core < 6)
                .map(|(i, body)| (i as u64, body.genome.uptake.min(6 - body.core)))
                .collect();
            let budget = u128::from(patch.food.min(patch.work));
            for (index, amount) in allocate(requests, budget, u64::from(self.turn)) {
                next.bodies[index as usize].core += amount;
                patch.food -= amount;
                patch.spend(amount);
                effects.push(Effect::Uptake {
                    body: index as u8 + 1,
                    amount,
                });
            }
        }
        // Same-patch residents alternate first access to post-uptake work.
        let count = next.bodies.len();
        for offset in 0..count {
            let index = (offset + usize::from(self.turn)) % count;
            let body = &mut next.bodies[index];
            develop(
                index as u8 + 1,
                body,
                &mut next.patches[body.site.index()],
                &mut effects,
            );
        }
        let parent = &mut next.bodies[0];
        let patch = &mut next.patches[parent.site.index()];
        match choice {
            Action::Repair => {
                ensure!(
                    parent.shell == 1 && self.bodies[0].shell == 1,
                    "E_REPAIR_NEEDS_DAMAGE"
                );
                ensure!(parent.distal >= 1, "E_REPAIR_NEEDS_SUPPLY");
                ensure!(patch.work >= 1, "E_WORK");
                parent.shell = 2;
                parent.distal -= 1;
                patch.spend(1);
                effects.push(Effect::Repaired { body: 1 });
            }
            Action::Release => {
                ensure!(self.bodies.len() == 1, "E_OFFSPRING_EXISTS");
                ensure!(
                    self.bodies[0].shell == 2 && parent.shell == 2 && parent.maintained,
                    "E_RELEASE_NEEDS_SHELL"
                );
                ensure!(parent.distal >= 3, "E_RELEASE_NEEDS_SUPPLY");
                ensure!(patch.work >= 2, "E_WORK");
                patch.spend(2);
                parent.distal -= 3;
                let site = parent.site;
                let genome = parent.genome;
                next.bodies.push(Body::initial(site, 1, genome));
                effects.push(Effect::Released {
                    parent: 1,
                    child: 2,
                    site,
                    genome: genome.digest(),
                });
            }
            Action::Observe | Action::Shelter => {}
        }
        next.validate()?;
        Ok((next, Turn { choice, effects }))
    }

    pub(crate) fn apply(&self, turn: &Turn) -> Result<Self> {
        let (state, verified) = self.preview(turn.choice)?;
        ensure!(
            &verified == turn,
            "body event does not match committed tissue transitions"
        );
        Ok(state)
    }
}

fn develop(id: u8, body: &mut Body, patch: &mut Patch, effects: &mut Vec<Effect>) {
    body.age += 1;
    if body.conduit {
        let amount = body
            .core
            .saturating_sub(1)
            .min(5 - body.distal)
            .min(body.genome.flow);
        if amount > 0 && patch.work > 0 {
            body.core -= amount;
            body.distal += amount;
            patch.spend(1);
            effects.push(Effect::Supply { body: id, amount });
        }
        if body.shell == 0 && body.distal >= 2 && patch.work > 0 {
            body.distal -= 2;
            body.shell = 2;
            patch.spend(1);
            effects.push(Effect::Shell { body: id });
        }
    } else if body.core >= 3 && patch.work > 0 {
        body.core -= 2;
        body.conduit = true;
        patch.spend(1);
        effects.push(Effect::Conduit { body: id });
    }
    body.maintained = body.core > 0;
    if body.maintained {
        body.core -= 1;
        patch.debris += 1;
    }
    effects.push(Effect::Maintenance {
        body: id,
        paid: body.maintained,
    });
}
