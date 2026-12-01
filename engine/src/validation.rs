//! Validate the trusted gateway envelope against the bound, read-only context.
use crate::gateway::validate_envelope;
use anyhow::{Result, bail, ensure};
use serde_json::Value;
use std::collections::BTreeSet;

fn listed(list: &Value, item: &Value) -> bool {
    list.as_array().is_some_and(|values| values.contains(item))
}

fn intervention(body: &Value, context: &Value) -> Result<()> {
    ensure!(
        listed(&context["intervention_targets"], &body["target"]),
        "E_UNKNOWN_TARGET"
    );
    ensure!(
        listed(&context["allowed_interventions"], &body["command"]),
        "E_COMMAND_NOT_ALLOWED"
    );
    Ok(())
}

/// Context is supplied by the engine. Success describes the next review gate.
pub fn proposal(value: &Value, ctx: &Value) -> Result<&'static str> {
    validate_envelope(value)?;
    for (field, code) in [
        ("world_id", "E_WORLD_MISMATCH"),
        ("branch_id", "E_BRANCH_MISMATCH"),
        ("ruleset_hash", "E_RULESET_MISMATCH"),
        ("snapshot_revision", "E_STALE_REVISION"),
        ("snapshot_hash", "E_STALE_SNAPSHOT"),
    ] {
        ensure!(value[field] == ctx[field], "{code}");
    }
    for source in value["provenance"]["source_refs"].as_array().unwrap() {
        ensure!(listed(&ctx["source_refs"], source), "E_UNKNOWN_SOURCE");
    }
    let body = &value["body"];
    match value["kind"].as_str() {
        Some("mutation_candidate") => {
            ensure!(
                listed(&ctx["genome_hashes"], &body["parent_genome_hash"]),
                "E_UNKNOWN_GENOME"
            );
            let op = &ctx["operators"][body["operator_id"].as_str().unwrap()];
            ensure!(op.is_object(), "E_UNREGISTERED_OPERATOR");
            let mut seen = BTreeSet::new();
            for edit in body["edits"].as_array().unwrap() {
                let target = edit["target"].as_str().unwrap();
                ensure!(seen.insert(target), "E_DUPLICATE_EDIT");
                let bounds = &op["parameter_bounds"][target];
                let (Some(min), Some(max)) = (bounds[0].as_i64(), bounds[1].as_i64()) else {
                    bail!("E_UNREGISTERED_TARGET")
                };
                ensure!(
                    edit["value"]
                        .as_i64()
                        .is_some_and(|v| (min..=max).contains(&v)),
                    "E_PARAMETER_BOUND"
                );
            }
            Ok("candidate_requires_simulation_and_event_admission")
        }
        Some("intervention_draft") => {
            intervention(body, ctx)?;
            Ok("draft_requires_player_authorization")
        }
        Some("experiment_plan") => {
            ensure!(
                body["control_snapshot_hash"] == ctx["snapshot_hash"],
                "E_EXPERIMENT_CONTROL"
            );
            for action in body["treatment"].as_array().unwrap() {
                intervention(action, ctx)?;
            }
            Ok("plan_requires_isolated_branch_and_authorization")
        }
        Some("explanation") => {
            for event in body["event_refs"].as_array().unwrap() {
                ensure!(listed(&ctx["event_refs"], event), "E_UNKNOWN_EVENT");
            }
            Ok("text_requires_evidence_review")
        }
        _ => bail!("E_SCHEMA"),
    }
}
