//! Settlement decisions based on local stock and received freight reports.
use crate::{evolution::Effect, planetary::Settlement};
use serde::{Deserialize, Serialize};

const SHORTAGE_STEPS: u8 = 6;
const RECOVERY_STEPS: u8 = 12;
const REROUTE_STEPS: u64 = 72;
pub(crate) const PRIORITY_RETRY: u64 = 12;
pub(crate) const RESERVE_PARTS: u16 = 4;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SupplyMode {
    #[default]
    Routine,
    Reserve,
    Reroute,
}

impl SupplyMode {
    pub fn restricted(self) -> bool {
        self != Self::Routine
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReturnReport {
    pub shipment: u64,
    pub supplier: u8,
    pub heard: u64,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SupplyPlan {
    pub mode: SupplyMode,
    pub since: u64,
    pub low_steps: u8,
    pub stable_steps: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub report: Option<ReturnReport>,
}

impl SupplyPlan {
    pub(crate) fn is_default(&self) -> bool {
        *self == Self::default()
    }

    pub(crate) fn validate(
        &self,
        sites: usize,
        buyer: usize,
        next_shipment: u64,
        tick: u64,
    ) -> bool {
        self.since <= tick
            && self.low_steps <= SHORTAGE_STEPS
            && self.stable_steps <= RECOVERY_STEPS
            && (self.mode == SupplyMode::Reroute) == self.report.is_some()
            && (!self.mode.restricted() || self.since > 0)
            && self.report.is_none_or(|r| {
                usize::from(r.supplier) < sites
                    && usize::from(r.supplier) != buyer
                    && (1..next_shipment).contains(&r.shipment)
                    && (self.since..=tick).contains(&r.heard)
                    && tick - r.heard < REROUTE_STEPS
            })
    }

    pub(crate) fn observe(
        &mut self,
        planet: u8,
        stock: u16,
        shop: &Settlement,
        tick: u64,
        report: Option<ReturnReport>,
        effects: &mut Vec<Effect>,
    ) {
        let parts = shop.parts + shop.dock;
        let short = shop.ore == 0 && parts <= 2 && stock <= 12;
        let stable = parts >= RESERVE_PARTS || stock > 12 || (shop.ore >= 2 && stock >= 8);
        self.low_steps = if short {
            (self.low_steps + 1).min(SHORTAGE_STEPS)
        } else {
            0
        };
        self.stable_steps = if self.mode.restricted() && stable {
            (self.stable_steps + 1).min(RECOVERY_STEPS)
        } else {
            0
        };
        if let Some(report) = report {
            self.report = Some(report);
        } else if self.report.is_some_and(|r| tick - r.heard >= REROUTE_STEPS) {
            self.report = None;
        }
        let mode = if self.report.is_some() {
            SupplyMode::Reroute
        } else if (self.mode.restricted() && self.stable_steps < RECOVERY_STEPS)
            || self.low_steps == SHORTAGE_STEPS
        {
            SupplyMode::Reserve
        } else {
            SupplyMode::Routine
        };
        if mode != self.mode || report.is_some() {
            effects.push(Effect::SupplyPlanChanged {
                planet,
                previous: self.mode,
                mode,
                ore: shop.ore,
                service_parts: parts,
                substrate: stock,
                report: self.report,
            });
            self.mode = mode;
            self.since = tick;
            if mode == SupplyMode::Routine {
                self.stable_steps = 0;
            }
        }
    }
}
