//! A continuous, bounded sandbox with fictional heritable traits and conserved material.
use crate::{
    ecology,
    gateway::{self, Tape},
    industry::{self, Benchmark, DesignSignal, Technique, WorkshopLab},
    logistics::{FreightPhase, HoldReason, Logistics},
    planetary::{self, Policy, Season, Surface, Transfer},
    recovery::{Recovery, RecoverySource, RecoveryStage},
    relief::{self, Council, Petition, ReliefDecision},
    supply::{ReturnReport, SupplyMode},
    world::hash,
};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub const RULES: &str = "evolution.v1;sites=20;body=2;facility=3;hull=4;capacity=12;maxage=13..19;survey=seeded-ledger;model=local-or-validated";
pub const SURFACE_RULES: &str = "evolution.v2;sites=20;climate=18;organs=core,shell;multiple-generations;workshop,launcher,relay;two-trials;message-orders,delayed-freight";
pub const INDUSTRY_RULES: &str = "evolution.v3;surface=v2;equipment-wear=12;repair-and-recycle;freight-requires-operational-stations";
pub const RELIEF_RULES: &str =
    "evolution.v4;industry=v3;delayed-relief;local-reserve-decision;emergency-dock";
pub const RECOVERY_RULES: &str =
    "evolution.v5;relief=v4;industrial-recovery;reserved-material;staged-inspection";
pub const LOGISTICS_RULES: &str =
    "evolution.v6;recovery=v5;local-ore-procurement;multi-leg-custody;paid-station-handoffs";
pub const RETURN_RULES: &str = "evolution.v7;logistics=v6;ore-dock-timeout=24;delivery-margin=6;reverse-custody;manual-return-work=4";
pub const SUPPLY_RULES: &str =
    "evolution.v8;returns=v7;local-stock-hysteresis;delayed-return-reports;adaptive-procurement";
pub const LEARNING_RULES: &str =
    "evolution.v9;supply=v8;local-workshop-selection;paid-bench-trials;delayed-design-exchange";
const SITE_LIMIT: usize = 20;
const BACKGROUND: u16 = 80 * (SITE_LIMIT as u16 - 3);
const SURFACE_MATERIAL: u16 = 60;
const DOMAIN: &[u8] = b"ee/evolution.v1/copy";
const CAPACITY: usize = 12;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Genome {
    pub uptake: u8,
    pub adhesion: u8,
    pub signal: u8,
}

impl Genome {
    pub fn digest(self) -> String {
        hash([b'E', 1, self.uptake, self.adhesion, self.signal])
    }

    fn valid(self) -> bool {
        (1..=3).contains(&self.uptake) && self.adhesion <= 2 && self.signal <= 2
    }

    fn changed(self, edit: Edit) -> Option<Self> {
        let mut result = self;
        let value = match edit.trait_name {
            Trait::Uptake => &mut result.uptake,
            Trait::Adhesion => &mut result.adhesion,
            Trait::Signal => &mut result.signal,
        };
        if !matches!(edit.delta, -1 | 1) {
            return None;
        }
        *value = value.checked_add_signed(edit.delta)?;
        result.valid().then_some(result)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Trait {
    Uptake,
    Adhesion,
    Signal,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Edit {
    #[serde(rename = "trait")]
    pub trait_name: Trait,
    pub delta: i8,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cell {
    pub id: u64,
    pub parent: Option<u64>,
    pub genome: Genome,
    pub reserve: u8,
    pub age: u8,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Planet {
    pub stock: u16,
    pub charge: u16,
    pub cells: Vec<Cell>,
    pub organization: Option<Organization>,
    pub solar: u8,
    pub star: u8,
    pub galaxy: u8,
    pub route_from: Option<u8>,
    pub distance: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub surface: Option<Surface>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub maintenance: Option<Maintenance>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub council: Option<Council>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovery: Option<Recovery>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lab: Option<WorkshopLab>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Maintenance {
    pub wear: u8,
    pub scrap: u16,
}

impl Planet {
    pub const WEAR_LIMIT: u8 = 12;

    pub fn operational(&self) -> bool {
        self.maintenance
            .as_ref()
            .is_none_or(|m| m.wear < Self::WEAR_LIMIT)
    }

    fn inhabited(&self) -> bool {
        !self.cells.is_empty() || self.surface.as_ref().is_some_and(|s| !s.bodies.is_empty())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Organization {
    pub founded_by: [u64; 2],
    pub members: Vec<u64>,
    pub archive: u16,
    pub facility: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Transit {
    pub from: u8,
    pub to: u8,
    pub arrives: u64,
    pub cell: Cell,
    pub hull: u16,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct World {
    pub tick: u64,
    pub seed: u64,
    pub next_id: u64,
    pub input: u64,
    pub heat: u64,
    pub planets: Vec<Planet>,
    pub background: u16,
    pub in_transit: Vec<Transit>,
    pending: Option<Pending>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub traffic: Option<Vec<Transfer>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub logistics: Option<Logistics>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub design_signals: Option<Vec<DesignSignal>>,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Ledger {
    pub substrate: u64,
    pub surface_and_life: u64,
    pub in_transit: u64,
    pub undiscovered: u64,
    pub expected_material: u64,
    pub stored_work: u64,
    pub received_work: u64,
    pub dissipated_work: u64,
}

impl Ledger {
    pub fn material(self) -> u64 {
        self.substrate + self.surface_and_life + self.in_transit + self.undiscovered
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Pending {
    planet: u8,
    parent: Genome,
    candidate: Genome,
    response_hash: String,
    expires: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Context {
    pub observed_tick: u64,
    pub planet: u8,
    pub parent: Genome,
    pub snapshot: String,
    pub stock: u16,
    pub population: usize,
    pub archive: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub surface: Option<ResearchSurface>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResearchSurface {
    pub season: Season,
    pub organisms: usize,
    pub offspring: u64,
    pub industry: bool,
}

impl Context {
    pub fn prompt(&self) -> String {
        let mut prompt = format!(
            "Propose one heritable change for a fictional game simulation. State: {}. +Uptake 1..3 governs how quickly cells acquire material for reproduction. +Adhesion 0..2 allows two or more adhesive cells to organize. +Signal 0..2 allows two signaling adhesive members to accumulate a durable knowledge archive and build. +Optimize sustained reproduction first, then cooperation. Do not repeat a trait that is already at its maximum. +Reply with JSON containing exactly trait (uptake, adhesion, or signal) and delta (-1 or 1).",
            serde_json::to_string(self).unwrap()
        );
        if self.surface.is_some() {
            prompt.push_str(" Adhesion also enables core/shell body formation and armor. Core uptake supplies shell repair and budding. +                Evaluate the local season and favor heritable changes that help sustained reproduction and development.");
        }
        prompt
    }

    pub fn schema(&self) -> Value {
        let traits = [Trait::Uptake, Trait::Adhesion, Trait::Signal];
        let variants: Vec<_> = traits
            .into_iter()
            .map(|trait_name| {
                let deltas: Vec<_> = [-1, 1]
                    .into_iter()
                    .filter(|&delta| self.parent.changed(Edit { trait_name, delta }).is_some())
                    .collect();
                json!({"type":"object","additionalProperties":false,"required":["trait","delta"],
                    "properties":{"trait":{"const":trait_name},"delta":{"enum":deltas}}})
            })
            .collect();
        json!({"anyOf":variants})
    }

    pub fn openai_prompt(&self) -> String {
        format!(
            "Return the required edit inside the root edit field. {}",
            self.prompt()
        )
    }

    pub fn openai_schema(&self) -> Value {
        let mut edit = self.schema();
        for variant in edit["anyOf"].as_array_mut().unwrap() {
            let name = variant["properties"]["trait"]["const"].take();
            variant["properties"]["trait"] = json!({"type":"string","enum":[name]});
            variant["properties"]["delta"]["type"] = json!("integer");
        }
        json!({"type":"object","properties":{"edit":edit},
            "required":["edit"],"additionalProperties":false})
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Proposal {
    pub context: Context,
    pub tape: Tape,
}

impl Proposal {
    pub fn read(&self) -> Result<(String, Edit)> {
        let prompt = self.context.prompt();
        let reply = match self.tape.provider.as_str() {
            "ollama" => gateway::receive(&self.tape, &prompt)?,
            "llama.cpp" => gateway::receive_llama(&self.tape, &prompt)?,
            "openai" => gateway::receive_openai(&self.tape, &self.context.openai_prompt(), 1024)?,
            _ => anyhow::bail!("E_EVOLUTION_PROVIDER"),
        };
        ensure!(reply.model.len() <= 128, "E_PROVIDER_MODEL");
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct OpenAiEdit {
            edit: Edit,
        }
        let edit = if self.tape.provider == "openai" {
            serde_json::from_str::<OpenAiEdit>(&reply.content)?.edit
        } else {
            serde_json::from_str::<Edit>(&reply.content)?
        };
        ensure!(matches!(edit.delta, -1 | 1), "E_EVOLUTION_EDIT");
        Ok((reply.model, edit))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Effect {
    IndustryLearningIntroduced,
    IndustryTrialStarted {
        planet: u8,
        technique: Technique,
        source: Option<u8>,
        parts: u8,
        servicing: u8,
        required: u8,
        work: u16,
    },
    IndustryTrialStopped {
        planet: u8,
        technique: Technique,
    },
    IndustryBenchmark {
        planet: u8,
        technique: Technique,
        pass: u8,
        result: Benchmark,
    },
    IndustryAdopted {
        planet: u8,
        previous: Option<Technique>,
        technique: Technique,
        source: Option<u8>,
    },
    IndustryDesignSent {
        signal: DesignSignal,
        work: u16,
    },
    IndustryDesignReceived {
        signal: DesignSignal,
    },
    SupplyPlanningIntroduced,
    SupplyPlanChanged {
        planet: u8,
        previous: SupplyMode,
        mode: SupplyMode,
        ore: u16,
        service_parts: u16,
        substrate: u16,
        report: Option<ReturnReport>,
    },
    SupplyOreExtracted {
        planet: u8,
        substrate_after: u16,
        work: u16,
    },
    SupplyRouteChanged {
        planet: u8,
        shipment: u64,
        avoided_supplier: u8,
        route: Vec<u8>,
    },
    SupplyReturnReported {
        buyer: u8,
        supplier: u8,
        shipment: u64,
        arrives: u64,
        work: u16,
    },
    FreightReturnsIntroduced,
    LogisticsIntroduced,
    OreRequested {
        shipment: u64,
        route: Vec<u8>,
    },
    LogisticsDeparted {
        shipment: u64,
        from: u8,
        to: u8,
        phase: FreightPhase,
        arrives: u64,
        work: u16,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        emergency: bool,
    },
    LogisticsArrived {
        shipment: u64,
        from: u8,
        to: u8,
        phase: FreightPhase,
    },
    OrePacked {
        shipment: u64,
        supplier: u8,
        buyer: u8,
        units: u16,
        stock_before: u16,
        work: u16,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        delivery_due: Option<u64>,
    },
    OreUnavailable {
        shipment: u64,
        supplier: u8,
        buyer: u8,
    },
    OreDelivered {
        shipment: u64,
        buyer: u8,
        supplier: u8,
        units: u16,
        hops: u8,
        cross_galaxy: bool,
    },
    OreRequestClosed {
        shipment: u64,
        buyer: u8,
        supplier: u8,
    },
    OreReturnStarted {
        shipment: u64,
        buyer: u8,
        at: u8,
        supplier: u8,
        reason: HoldReason,
        waited: u64,
    },
    OreReturned {
        shipment: u64,
        buyer: u8,
        supplier: u8,
        units: u16,
    },
    RecoveryIntroduced,
    RecoveryStarted {
        planet: u8,
        source: RecoverySource,
        material: u16,
        work: u16,
    },
    RecoveryProgress {
        planet: u8,
        source: RecoverySource,
        stage: RecoveryStage,
        work: u16,
    },
    RecoveryCompleted {
        planet: u8,
        source: RecoverySource,
        parts: u16,
        residue: u16,
        work: u16,
    },
    LaunchpadRebuilt {
        planet: u8,
    },
    ReliefIntroduced,
    ReliefDecided {
        planet: u8,
        petition: Petition,
        decision: ReliefDecision,
        available_parts: u16,
        wear: u8,
    },
    ReliefUsed {
        planet: u8,
        petition: Petition,
        wear: u8,
    },
    MaintenanceIntroduced,
    DistrictOffline {
        planet: u8,
    },
    EquipmentServiced {
        planet: u8,
        wear: u8,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        technique: Option<Technique>,
    },
    ScrapRecycled {
        planet: u8,
    },
    SeasonChanged {
        planet: u8,
        season: Season,
    },
    BodyFormed {
        planet: u8,
        id: u64,
        cells: [u64; 2],
    },
    BodyBudded {
        planet: u8,
        id: u64,
        parent: u64,
        cell_parents: [u64; 2],
        cells: [u64; 2],
    },
    BodyRepaired {
        planet: u8,
        id: u64,
        armor: u8,
    },
    BodyWeathered {
        planet: u8,
        id: u64,
        armor: u8,
    },
    BodyDied {
        planet: u8,
        id: u64,
    },
    SettlementFounded {
        planet: u8,
        body: u64,
    },
    PolicyChanged {
        planet: u8,
        policy: Policy,
    },
    PartMade {
        planet: u8,
        work: u16,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        technique: Option<Technique>,
    },
    WorkshopBuilt {
        planet: u8,
    },
    RelayBuilt {
        planet: u8,
    },
    BlueprintTrial {
        planet: u8,
        pass: u8,
    },
    TransferSent {
        transfer: Transfer,
    },
    TransferArrived {
        transfer: Transfer,
    },
    Survey {
        from: u8,
        to: u8,
        distance: u8,
        galaxy: u8,
    },
    Birth {
        planet: u8,
        id: u64,
        parent: u64,
        genome: Genome,
        model_assisted: bool,
        response_hash: Option<String>,
    },
    Death {
        planet: u8,
        id: u64,
    },
    Organized {
        planet: u8,
        founders: [u64; 2],
    },
    Facility {
        planet: u8,
    },
    Departure {
        from: u8,
        to: u8,
        id: u64,
        arrives: u64,
    },
    Arrival {
        from: u8,
        to: u8,
        id: u64,
    },
    Assessed {
        planet: u8,
        model: String,
        edit: Edit,
        control: u16,
        treatment: u16,
        improves: bool,
    },
    ProposalExpired {
        planet: u8,
    },
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Turn {
    pub proposal: Option<Proposal>,
    pub effects: Vec<Effect>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    enable_maintenance: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    enable_relief: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    enable_recovery: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    enable_logistics: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    enable_returns: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    enable_supply: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    enable_learning: bool,
}

#[derive(Clone, Copy)]
pub(crate) enum RuleUpgrade {
    Hold,
    Industry,
    Latest,
}

#[derive(Clone, Copy)]
enum Migration {
    None,
    Maintenance,
    Relief,
    Recovery,
    Logistics,
    FreightReturns,
    Supply,
    Learning,
}

impl World {
    pub fn genesis() -> Self {
        let mut near = Planet {
            stock: 70,
            solar: 18,
            ..Planet::default()
        };
        near.cells.push(Cell {
            id: 1,
            parent: None,
            genome: Genome {
                uptake: 1,
                adhesion: 0,
                signal: 0,
            },
            reserve: 0,
            age: 0,
        });
        Self {
            tick: 0,
            seed: 6,
            next_id: 2,
            input: 0,
            heat: 0,
            planets: vec![
                near,
                Planet {
                    stock: 60,
                    solar: 16,
                    route_from: Some(0),
                    distance: 5,
                    ..Planet::default()
                },
                Planet {
                    stock: 70,
                    solar: 15,
                    star: 1,
                    route_from: Some(1),
                    distance: 12,
                    ..Planet::default()
                },
            ],
            background: BACKGROUND,
            in_transit: Vec::new(),
            pending: None,
            traffic: None,
            logistics: None,
            design_signals: None,
        }
    }

    pub fn inhabited() -> Self {
        let mut w = Self::genesis();
        w.traffic = Some(Vec::new());
        w.background += SURFACE_MATERIAL * (SITE_LIMIT as u16 - 3);
        for p in &mut w.planets {
            p.surface = Some(Surface::default());
            p.stock += SURFACE_MATERIAL;
        }
        w
    }

    pub fn rules(&self) -> &'static str {
        if self.design_signals.is_some() {
            LEARNING_RULES
        } else if let Some(logistics) = &self.logistics {
            if logistics.supply_enabled {
                SUPPLY_RULES
            } else if logistics.returns_enabled {
                RETURN_RULES
            } else {
                LOGISTICS_RULES
            }
        } else if self.planets.first().is_some_and(|p| p.recovery.is_some()) {
            RECOVERY_RULES
        } else if self.planets.first().is_some_and(|p| p.council.is_some()) {
            RELIEF_RULES
        } else if self
            .planets
            .first()
            .is_some_and(|p| p.maintenance.is_some())
        {
            INDUSTRY_RULES
        } else if self.traffic.is_some() {
            SURFACE_RULES
        } else {
            RULES
        }
    }

    pub fn research(&self) -> Option<Context> {
        if self.pending.is_some() {
            return None;
        }
        self.planets
            .iter()
            .enumerate()
            .filter(|(_, p)| !p.cells.is_empty())
            .min_by_key(|(index, p)| (p.organization.as_ref().is_some_and(|g| g.facility), *index))
            .map(|(planet, p)| {
                let mut counts = std::collections::BTreeMap::<Genome, usize>::new();
                for cell in &p.cells {
                    *counts.entry(cell.genome).or_default() += 1;
                }
                let parent = counts
                    .into_iter()
                    .max_by_key(|(g, n)| (*n, g.signal + g.adhesion, *g))
                    .unwrap()
                    .0;
                Context {
                    observed_tick: self.tick,
                    planet: planet as u8,
                    parent,
                    snapshot: self.digest(),
                    stock: p.stock,
                    population: p.cells.len(),
                    archive: p.organization.as_ref().map_or(0, |o| o.archive),
                    surface: p.surface.as_ref().map(|s| ResearchSurface {
                        season: s.season,
                        organisms: s.bodies.len(),
                        offspring: s.buds,
                        industry: s.settlement.is_some(),
                    }),
                }
            })
    }

    pub fn awaiting_birth(&self) -> bool {
        self.pending.is_some()
    }

    pub fn digest(&self) -> String {
        hash(serde_json::to_vec(&(hash(self.rules()), self)).unwrap())
    }

    pub fn scale(&self) -> &'static str {
        if self.planets.iter().any(|p| p.galaxy > 0 && p.inhabited()) {
            "intergalactic"
        } else if self.planets.iter().any(|p| p.star > 0 && p.inhabited()) {
            "interstellar"
        } else if self.planets[1].inhabited() || !self.in_transit.is_empty() {
            "space"
        } else if self
            .planets
            .iter()
            .any(|p| p.organization.as_ref().is_some_and(|o| o.facility))
        {
            "industry"
        } else if self
            .planets
            .iter()
            .any(|p| p.surface.as_ref().is_some_and(|s| s.settlement.is_some()))
        {
            "settlement"
        } else if self
            .planets
            .iter()
            .any(|p| p.surface.as_ref().is_some_and(|s| !s.bodies.is_empty()))
        {
            "organism"
        } else if self.planets.iter().any(|p| {
            p.organization
                .as_ref()
                .is_some_and(|o| !o.members.is_empty())
        }) {
            "organization"
        } else {
            "cell"
        }
    }

    pub fn ledger(&self) -> Ledger {
        let mut ledger = Ledger {
            substrate: 0,
            surface_and_life: 0,
            in_transit: 0,
            undiscovered: u64::from(self.background),
            expected_material: 202
                + u64::from(BACKGROUND)
                + if self.traffic.is_some() {
                    u64::from(SURFACE_MATERIAL) * SITE_LIMIT as u64
                } else {
                    0
                },
            stored_work: 0,
            received_work: self.input,
            dissipated_work: self.heat,
        };
        for p in &self.planets {
            ledger.substrate += u64::from(p.stock);
            ledger.stored_work += u64::from(p.charge);
            ledger.surface_and_life += p
                .cells
                .iter()
                .map(|c| 2 + u64::from(c.reserve))
                .sum::<u64>()
                + p.surface.as_ref().map_or(0, Surface::material)
                + p.maintenance.as_ref().map_or(0, |m| u64::from(m.scrap))
                + p.council.as_ref().map_or(0, Council::material)
                + p.recovery.as_ref().map_or(0, Recovery::material)
                + p.lab.as_ref().map_or(0, WorkshopLab::material)
                + p.organization
                    .as_ref()
                    .map_or(0, |o| 3 * u64::from(o.facility));
        }
        ledger.in_transit = self
            .in_transit
            .iter()
            .map(|ship| u64::from(ship.hull) + 2 + u64::from(ship.cell.reserve))
            .sum::<u64>()
            + self
                .traffic
                .iter()
                .flatten()
                .map(|trip| u64::from(trip.units))
                .sum::<u64>();
        if let Some(logistics) = &self.logistics {
            let (held, in_transit) = logistics.material();
            ledger.surface_and_life += held;
            ledger.in_transit += in_transit;
        }
        ledger
    }

    pub(crate) fn validate(&self) -> Result<()> {
        ensure!(self.tick < u64::MAX / 1024, "simulation time limit");
        ensure!(
            (3..=SITE_LIMIT).contains(&self.planets.len()),
            "invalid world size"
        );
        let mut ids = std::collections::BTreeSet::new();
        let mut bodies = std::collections::BTreeSet::new();
        let mut check_cell = |c: &Cell| -> Result<()> {
            ensure!(
                c.id > 0
                    && c.id < self.next_id
                    && ids.insert(c.id)
                    && c.genome.valid()
                    && c.reserve <= 8
                    && c.age <= 19
                    && c.parent.is_none_or(|parent| parent > 0 && parent < c.id),
                "invalid cell lineage"
            );
            Ok(())
        };
        let rules = self.rules();
        let recovery_enabled = rules == RECOVERY_RULES || self.logistics.is_some();
        let relief_enabled = rules == RELIEF_RULES || recovery_enabled;
        let maintenance_enabled = rules == INDUSTRY_RULES || relief_enabled;
        let learning = self.design_signals.is_some();
        ensure!(
            !learning || self.logistics.as_ref().is_some_and(|l| l.supply_enabled),
            "learning before adaptive supply"
        );
        for (index, p) in self.planets.iter().enumerate() {
            ensure!(
                p.maintenance.is_some() == maintenance_enabled
                    && p.council.is_some() == relief_enabled
                    && p.recovery.is_some() == recovery_enabled
                    && p.maintenance
                        .as_ref()
                        .is_none_or(|m| self.traffic.is_some() && m.wear <= Planet::WEAR_LIMIT),
                "invalid industrial state"
            );
            if let Some(recovery) = &p.recovery {
                recovery.validate(p, self.tick)?;
            }
            if let Some(lab) = &p.lab {
                ensure!(
                    learning && planetary::settlement(p).is_some_and(|s| s.relay && s.workshop),
                    "research without a workshop relay"
                );
                lab.validate(index, &self.planets, self.tick)?;
            }
            ensure!(
                p.cells.len() <= CAPACITY
                    && p.charge <= 40
                    && (12..=20).contains(&p.solar)
                    && p.galaxy <= 1
                    && usize::from(p.star) < SITE_LIMIT
                    && (index == 0 && p.route_from.is_none() && p.distance == 0
                        || p.route_from.is_some_and(|from| usize::from(from) < index)
                            && p.distance > 0),
                "invalid planet"
            );
            for c in &p.cells {
                check_cell(c)?;
            }
            ensure!(
                p.surface.is_some() == self.traffic.is_some(),
                "surface rules are inconsistent"
            );
            if let Some(surface) = &p.surface {
                surface.check(
                    self.tick,
                    index as u8,
                    self.next_id,
                    self.planets.len(),
                    &mut check_cell,
                    &mut bodies,
                )?;
            }
            if let Some(o) = &p.organization {
                ensure!(
                    o.founded_by[0] != o.founded_by[1]
                        && o.founded_by.iter().all(|id| *id > 0 && *id < self.next_id)
                        && o.members.windows(2).all(|pair| pair[0] < pair[1])
                        && o.members
                            .iter()
                            .all(|id| p.cells.iter().any(|c| c.id == *id && c.genome.adhesion > 0)),
                    "invalid organization"
                );
            }
        }
        let mut destinations = std::collections::BTreeSet::new();
        if let Some(pending) = &self.pending {
            ensure!(
                usize::from(pending.planet) < self.planets.len()
                    && pending.expires >= self.tick
                    && pending.parent.valid()
                    && pending.candidate.valid()
                    && pending.parent != pending.candidate
                    && pending.response_hash.len() == 64,
                "invalid queued variant"
            );
        }
        for ship in &self.in_transit {
            ensure!(
                self.planets
                    .get(usize::from(ship.to))
                    .is_some_and(|p| p.route_from == Some(ship.from) && !p.inhabited())
                    && destinations.insert(ship.to)
                    && ship.arrives > self.tick
                    && ship.hull == 4,
                "invalid transit"
            );
            check_cell(&ship.cell)?;
        }
        ensure!(bodies.is_disjoint(&ids), "entity id collision");
        if let Some(traffic) = &self.traffic {
            planetary::validate_transit(traffic, &self.planets, self.tick)?;
            if relief_enabled {
                relief::validate(traffic, &self.planets, self.tick)?;
            } else {
                ensure!(
                    traffic.iter().all(|trip| !trip.freight.is_relief()),
                    "relief before charter"
                );
            }
        }
        if let Some(logistics) = &self.logistics {
            logistics.validate(&self.planets, self.tick)?;
        }
        if let Some(signals) = &self.design_signals {
            industry::validate_signals(signals, &self.planets, self.tick)?;
        }
        let ledger = self.ledger();
        ensure!(
            ledger.material() == ledger.expected_material,
            "material ledger imbalance"
        );
        ensure!(
            ledger.received_work.checked_sub(ledger.dissipated_work) == Some(ledger.stored_work),
            "energy ledger imbalance"
        );
        Ok(())
    }

    pub fn plan(&self, proposal: Option<Proposal>) -> Result<Turn> {
        self.plan_with_upgrade(proposal, RuleUpgrade::Hold)
    }

    pub(crate) fn plan_with_upgrade(
        &self,
        proposal: Option<Proposal>,
        upgrade: RuleUpgrade,
    ) -> Result<Turn> {
        let migration = match (self.rules(), upgrade) {
            (SURFACE_RULES, RuleUpgrade::Industry | RuleUpgrade::Latest) => Migration::Maintenance,
            (INDUSTRY_RULES, RuleUpgrade::Latest) => Migration::Relief,
            (RELIEF_RULES, RuleUpgrade::Latest) => Migration::Recovery,
            (RECOVERY_RULES, RuleUpgrade::Latest) => Migration::Logistics,
            (LOGISTICS_RULES, RuleUpgrade::Latest) => Migration::FreightReturns,
            (RETURN_RULES, RuleUpgrade::Latest) => Migration::Supply,
            (SUPPLY_RULES, RuleUpgrade::Latest) => Migration::Learning,
            _ => Migration::None,
        };
        Ok(self.simulate(proposal, migration)?.1)
    }

    pub(crate) fn apply(&self, turn: &Turn) -> Result<Self> {
        let migration = match (
            turn.enable_maintenance,
            turn.enable_relief,
            turn.enable_recovery,
            turn.enable_logistics,
            turn.enable_returns,
            turn.enable_supply,
            turn.enable_learning,
        ) {
            (false, false, false, false, false, false, false) => Migration::None,
            (true, false, false, false, false, false, false) => Migration::Maintenance,
            (false, true, false, false, false, false, false) => Migration::Relief,
            (false, false, true, false, false, false, false) => Migration::Recovery,
            (false, false, false, true, false, false, false) => Migration::Logistics,
            (false, false, false, false, true, false, false) => Migration::FreightReturns,
            (false, false, false, false, false, true, false) => Migration::Supply,
            (false, false, false, false, false, false, true) => Migration::Learning,
            _ => anyhow::bail!("conflicting evolution migrations"),
        };
        let (next, verified) = self.simulate(turn.proposal.clone(), migration)?;
        ensure!(
            &verified == turn,
            "evolution event differs from verified commit"
        );
        Ok(next)
    }

    fn simulate(&self, proposal: Option<Proposal>, migration: Migration) -> Result<(Self, Turn)> {
        self.validate()?;
        let mut next = self.clone();
        next.tick = next
            .tick
            .checked_add(1)
            .ok_or_else(|| anyhow::anyhow!("tick overflow"))?;
        ensure!(next.tick < u64::MAX / 1024, "simulation time limit");
        let t = next.tick;
        let mut effects = Vec::new();
        if matches!(migration, Migration::Maintenance) {
            ensure!(
                self.rules() == SURFACE_RULES,
                "invalid maintenance transition"
            );
            for planet in &mut next.planets {
                planet.maintenance = Some(Maintenance::default());
            }
            effects.push(Effect::MaintenanceIntroduced);
        }
        if matches!(migration, Migration::Relief) {
            ensure!(self.rules() == INDUSTRY_RULES, "invalid relief transition");
            for planet in &mut next.planets {
                planet.council = Some(Council::default());
            }
            effects.push(Effect::ReliefIntroduced);
        }
        if matches!(migration, Migration::Recovery) {
            ensure!(self.rules() == RELIEF_RULES, "invalid recovery transition");
            for planet in &mut next.planets {
                planet.recovery = Some(Recovery::default());
            }
            effects.push(Effect::RecoveryIntroduced);
        }
        if matches!(migration, Migration::Logistics) {
            ensure!(
                self.rules() == RECOVERY_RULES,
                "invalid logistics transition"
            );
            next.logistics = Some(Logistics::new(next.planets.len()));
            effects.push(Effect::LogisticsIntroduced);
        }
        if matches!(migration, Migration::FreightReturns) {
            ensure!(
                self.rules() == LOGISTICS_RULES,
                "invalid freight returns transition"
            );
            next.logistics
                .as_mut()
                .unwrap()
                .enable_returns(&next.planets, t);
            effects.push(Effect::FreightReturnsIntroduced);
        }
        if matches!(migration, Migration::Supply) {
            ensure!(
                self.rules() == RETURN_RULES,
                "invalid adaptive supply transition"
            );
            next.logistics.as_mut().unwrap().supply_enabled = true;
            effects.push(Effect::SupplyPlanningIntroduced);
        }
        if matches!(migration, Migration::Learning) {
            ensure!(
                self.rules() == SUPPLY_RULES,
                "invalid industrial learning transition"
            );
            next.design_signals = Some(Vec::new());
            effects.push(Effect::IndustryLearningIntroduced);
        }
        if next.pending.as_ref().is_some_and(|p| p.expires < t) {
            let expired = next.pending.take().unwrap();
            effects.push(Effect::ProposalExpired {
                planet: expired.planet,
            });
        }
        if let Some(p) = &proposal {
            let site = p.context.planet;
            if let Some((model, edit, control, treatment, genome)) = self.assess(p) {
                let improves = treatment > control && next.pending.is_none();
                effects.push(Effect::Assessed {
                    planet: site,
                    model,
                    edit,
                    control,
                    treatment,
                    improves,
                });
                if improves {
                    next.pending = Some(Pending {
                        planet: site,
                        parent: p.context.parent,
                        candidate: genome,
                        response_hash: p.tape.response_hash.clone(),
                        expires: t + 16,
                    });
                }
            } else {
                effects.push(Effect::ProposalExpired { planet: site });
            }
        }
        for ship in std::mem::take(&mut next.in_transit) {
            if ship.arrives == t {
                let target = &mut next.planets[usize::from(ship.to)];
                target.stock += ship.hull;
                effects.push(Effect::Arrival {
                    from: ship.from,
                    to: ship.to,
                    id: ship.cell.id,
                });
                target.cells.push(ship.cell);
            } else {
                next.in_transit.push(ship);
            }
        }
        if let Some(traffic) = &mut next.traffic {
            planetary::arrive(traffic, &mut next.planets, t, &mut effects);
        }
        if let Some(signals) = &mut next.design_signals {
            industry::receive(signals, &mut next.planets, t, &mut effects);
        }
        for (i, p) in next.planets.iter_mut().enumerate() {
            let solar = if let Some(surface) = &mut p.surface {
                let season = Season::at(t, i as u8);
                if surface.season != season && (!p.cells.is_empty() || !surface.bodies.is_empty()) {
                    effects.push(Effect::SeasonChanged {
                        planet: i as u8,
                        season,
                    });
                }
                surface.season = season;
                season.solar(p.solar)
            } else {
                p.solar
            };
            let received = u16::from(solar).min(40 - p.charge);
            p.charge += received;
            next.input += u64::from(received);
            ecology_step(
                p,
                t,
                next.seed,
                i as u8,
                &mut next.next_id,
                &mut next.heat,
                &mut next.pending,
                &mut effects,
            );
            organize(p, i as u8, &mut next.heat, &mut effects);
            let supply = next
                .logistics
                .as_mut()
                .map_or(SupplyMode::Routine, |network| {
                    network.observe_supply(i, p, t, &mut effects)
                });
            let industrial_events = effects.len();
            planetary::step(
                p,
                i as u8,
                t,
                supply,
                &mut next.next_id,
                &mut next.heat,
                &mut effects,
            );
            if next.design_signals.is_some() {
                industry::observe(
                    p,
                    i as u8,
                    t,
                    industrial_events,
                    &mut next.heat,
                    &mut effects,
                );
            }
        }
        next.survey(&mut effects);
        for to in 1..next.planets.len() {
            let destination = &next.planets[to];
            let from = destination.route_from.unwrap();
            let distance = u64::from(destination.distance);
            let work = 4 + u16::from(destination.distance / 4);
            if destination.inhabited() || next.in_transit.iter().any(|ship| ship.to == to as u8) {
                continue;
            }
            let origin = &mut next.planets[usize::from(from)];
            if !origin.operational()
                || !origin
                    .organization
                    .as_ref()
                    .is_some_and(|o| o.facility && o.archive >= 8)
                || origin.cells.len() < 4
                || origin.stock < 4
                || origin.charge < work
            {
                continue;
            }
            if let Some(index) = origin
                .cells
                .iter()
                .position(|c| c.genome.adhesion > 0 && c.genome.signal > 0 && c.age <= 8)
            {
                let cell = origin.cells.remove(index);
                origin
                    .organization
                    .as_mut()
                    .unwrap()
                    .members
                    .retain(|id| *id != cell.id);
                origin.stock -= 4;
                origin.charge -= work;
                next.heat += u64::from(work);
                let arrives = t + distance;
                effects.push(Effect::Departure {
                    from,
                    to: to as u8,
                    id: cell.id,
                    arrives,
                });
                next.in_transit.push(Transit {
                    from,
                    to: to as u8,
                    cell,
                    hull: 4,
                    arrives,
                });
            }
        }
        if let Some(traffic) = &mut next.traffic {
            if next.planets[0].council.is_some() {
                relief::dispatch(traffic, &mut next.planets, t, &mut next.heat, &mut effects);
            }
            planetary::dispatch(
                traffic,
                &mut next.planets,
                next.logistics.as_ref(),
                t,
                &mut next.heat,
                &mut effects,
            );
        }
        if let Some(logistics) = &mut next.logistics {
            logistics.step(&mut next.planets, t, &mut next.heat, &mut effects);
        }
        if let Some(signals) = &mut next.design_signals {
            industry::share(signals, &mut next.planets, t, &mut next.heat, &mut effects);
        }
        next.validate()?;
        Ok((
            next,
            Turn {
                proposal,
                effects,
                enable_maintenance: matches!(migration, Migration::Maintenance),
                enable_relief: matches!(migration, Migration::Relief),
                enable_recovery: matches!(migration, Migration::Recovery),
                enable_logistics: matches!(migration, Migration::Logistics),
                enable_returns: matches!(migration, Migration::FreightReturns),
                enable_supply: matches!(migration, Migration::Supply),
                enable_learning: matches!(migration, Migration::Learning),
            },
        ))
    }

    fn survey(&mut self, effects: &mut Vec<Effect>) {
        // One survey per origin. A descendant site must build its own facility to extend the frontier.
        let Some(index) = (2..self.planets.len()).find(|&index| {
            let origin = &self.planets[index];
            origin.cells.len() >= 5
                && origin.operational()
                && origin.charge >= 4
                && origin
                    .organization
                    .as_ref()
                    .is_some_and(|org| org.facility && org.archive >= 12)
                && !self
                    .planets
                    .iter()
                    .any(|p| p.route_from == Some(index as u8))
        }) else {
            return;
        };
        if self.planets.len() >= SITE_LIMIT {
            return;
        }
        let to = self.planets.len() as u8;
        let draw = ecology::mutation_draw(
            b"ee/evolution.v1/survey",
            self.seed,
            u64::from(to),
            index as u64,
        );
        let origin = &mut self.planets[index];
        let star = origin.star + 1;
        let galaxy = u8::from(star >= 4);
        let distance = 10 + draw % 6 + if galaxy > origin.galaxy { 16 } else { 0 };
        let surface = self.traffic.as_ref().map(|_| Surface {
            season: Season::at(self.tick, to),
            ..Surface::default()
        });
        let stock = 64
            + u16::from(draw % 17)
            + if surface.is_some() {
                SURFACE_MATERIAL
            } else {
                0
            };
        origin.charge -= 4;
        let maintenance = origin.maintenance.as_ref().map(|_| Maintenance::default());
        let council = origin.council.as_ref().map(|_| Council::default());
        let recovery = origin.recovery.as_ref().map(|_| Recovery::default());
        self.heat += 4;
        self.background -= stock;
        self.planets.push(Planet {
            stock,
            solar: 14 + draw % 7,
            route_from: Some(index as u8),
            distance,
            star,
            galaxy,
            surface,
            maintenance,
            council,
            recovery,
            ..Planet::default()
        });
        if let Some(logistics) = &mut self.logistics {
            logistics.add_station();
        }
        effects.push(Effect::Survey {
            from: index as u8,
            to,
            distance,
            galaxy,
        });
    }

    fn assess(&self, p: &Proposal) -> Option<(String, Edit, u16, u16, Genome)> {
        let site = self.planets.get(usize::from(p.context.planet))?;
        if p.context.observed_tick > self.tick
            || self.tick - p.context.observed_tick > 128
            || !site
                .cells
                .iter()
                .any(|cell| cell.genome == p.context.parent)
        {
            return None;
        }
        let (model, edit) = p.read().ok()?;
        let candidate = p.context.parent.changed(edit)?;
        let control = assay(p.context.parent, p.context.planet, site);
        let treatment = assay(candidate, p.context.planet, site);
        Some((model, edit, control, treatment, candidate))
    }
}

fn assay(genome: Genome, site: u8, environment: &Planet) -> u16 {
    let solar = environment
        .surface
        .as_ref()
        .map_or(environment.solar, |s| s.season.solar(environment.solar));
    let mut p = Planet {
        stock: environment.stock.min(if environment.surface.is_some() {
            48
        } else {
            24
        }),
        charge: u16::from(solar),
        surface: environment.surface.as_ref().map(|s| Surface {
            season: s.season,
            ..Surface::default()
        }),
        ..Planet::default()
    };
    p.cells.push(Cell {
        id: 1,
        parent: None,
        genome,
        reserve: 0,
        age: 0,
    });
    let mut next = 2;
    let mut heat = 0;
    let mut pending = None;
    let mut effects = Vec::new();
    let duration = if p.surface.is_some() { 12 } else { 6 };
    for t in 1..=duration {
        p.charge = (p.charge + u16::from(solar)).min(40);
        // Both isolates use the same rule and fixed genome to measure the proposed change.
        ecology_step(
            &mut p,
            t,
            u64::MAX,
            site,
            &mut next,
            &mut heat,
            &mut pending,
            &mut effects,
        );
        organize(&mut p, site, &mut heat, &mut effects);
        planetary::step(
            &mut p,
            site,
            t,
            SupplyMode::Routine,
            &mut next,
            &mut heat,
            &mut effects,
        );
    }
    let cooperative = p
        .organization
        .as_ref()
        .map_or(0, |o| o.members.len() as u16 + 2 * o.archive);
    let development = p
        .surface
        .as_ref()
        .map_or(0, |s| 9 * s.bodies.len() as u16 + 4 * s.buds as u16);
    p.cells.len() as u16 * 3 + cooperative + development
}

fn ecology_step(
    p: &mut Planet,
    t: u64,
    seed: u64,
    site: u8,
    next_id: &mut u64,
    heat: &mut u64,
    pending: &mut Option<Pending>,
    effects: &mut Vec<Effect>,
) {
    p.cells.sort_unstable_by_key(|c| c.id);
    p.cells.retain_mut(|cell| {
        cell.age += 1;
        if cell.age <= 13 + 2 * cell.genome.uptake {
            return true;
        }
        p.stock += 2 + u16::from(cell.reserve);
        effects.push(Effect::Death {
            planet: site,
            id: cell.id,
        });
        false
    });
    let feeders: Vec<_> = p
        .cells
        .iter_mut()
        .chain(
            p.surface
                .iter_mut()
                .flat_map(|s| s.bodies.iter_mut())
                .map(|body| &mut body.core),
        )
        .collect();
    let demands = feeders
        .iter()
        .filter(|c| c.reserve < 8)
        .map(|c| (c.id, c.genome.uptake.min(8 - c.reserve)))
        .collect();
    let uptake = ecology::allocate(demands, u128::from(p.stock.min(p.charge)), t);
    for cell in feeders {
        let amount = uptake.get(&cell.id).copied().unwrap_or(0);
        cell.reserve += amount;
        p.stock -= u16::from(amount);
        p.charge -= u16::from(amount);
        *heat += u64::from(amount);
    }
    let n = p.cells.len();
    let mut births = Vec::new();
    for offset in 0..n {
        if p.charge == 0 || n + births.len() >= CAPACITY {
            break;
        }
        let cell = &mut p.cells[(offset + (t % n as u64) as usize) % n];
        if cell.reserve < 3 {
            continue;
        }
        let rand = ecology::mutation_draw(DOMAIN, seed, t, cell.id);
        let assisted = if pending
            .as_ref()
            .is_some_and(|p| p.planet == site && p.parent == cell.genome)
        {
            pending.take()
        } else {
            None
        };
        let genome = if let Some(p) = &assisted {
            p.candidate
        } else if seed != u64::MAX && rand & 3 == 0 {
            let trait_name =
                [Trait::Uptake, Trait::Adhesion, Trait::Signal][usize::from((rand >> 2) % 3)];
            let delta = if rand & 32 == 0 { 1 } else { -1 };
            cell.genome
                .changed(Edit { trait_name, delta })
                .unwrap_or(cell.genome)
        } else {
            cell.genome
        };
        cell.reserve -= 2;
        p.charge -= 1;
        *heat += 1;
        let id = *next_id;
        *next_id += 1;
        births.push(Cell {
            id,
            parent: Some(cell.id),
            genome,
            reserve: 0,
            age: 0,
        });
        effects.push(Effect::Birth {
            planet: site,
            id,
            parent: cell.id,
            genome,
            model_assisted: assisted.is_some(),
            response_hash: assisted.map(|p| p.response_hash),
        });
    }
    p.cells.extend(births);
}

fn organize(p: &mut Planet, site: u8, heat: &mut u64, effects: &mut Vec<Effect>) {
    let members: Vec<_> = p
        .cells
        .iter()
        .filter(|cell| cell.genome.adhesion > 0)
        .map(|c| c.id)
        .collect();
    if p.organization.is_none() && members.len() >= 2 && p.charge >= 2 {
        let founders = [members[0], members[1]];
        p.charge -= 2;
        *heat += 2;
        p.organization = Some(Organization {
            founded_by: founders,
            members: Vec::new(),
            archive: 0,
            facility: false,
        });
        effects.push(Effect::Organized {
            planet: site,
            founders,
        });
    }
    if let Some(org) = &mut p.organization {
        org.members = members;
        let body_signals = p.surface.as_ref().map_or(0, |s| {
            s.bodies
                .iter()
                .flat_map(|b| [&b.core, &b.shell])
                .filter(|cell| cell.genome.signal > 0)
                .count()
        });
        let signals = body_signals
            + p.cells
                .iter()
                .filter(|c| c.genome.adhesion > 0 && c.genome.signal > 0)
                .count();
        if signals >= 2 && p.charge > 0 && org.archive < 24 {
            p.charge -= 1;
            *heat += 1;
            org.archive += 1;
        }
        if p.surface.is_none()
            && !org.facility
            && org.archive >= 6
            && signals >= 2
            && p.stock >= 3
            && p.charge >= 3
        {
            p.stock -= 3;
            p.charge -= 3;
            *heat += 3;
            org.facility = true;
            effects.push(Effect::Facility { planet: site });
        }
    }
}
