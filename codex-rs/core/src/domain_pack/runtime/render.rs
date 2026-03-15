use std::collections::BTreeMap;

use crate::domain_pack::model::CollateralSpec;
use crate::domain_pack::model::DomainPack;
use crate::domain_pack::model::RunbookSpec;
use crate::domain_pack::model::ValidatorSpec;
use crate::domain_pack::runtime::state::AnchorState;
use crate::domain_pack::runtime::state::CapabilityStatus;
use crate::domain_pack::runtime::state::DomainTurnState;
use crate::domain_pack::runtime::state::ResolvedAnchor;
use crate::domain_pack::runtime::state::RuntimeCapability;
use crate::domain_pack::runtime::state::SelectedArchetype;
use crate::domain_pack::runtime::state::ValidatorState;

pub(crate) fn render_context_message(
    pack: &DomainPack,
    branch_name: &str,
    branch_profile_name: &str,
    capabilities: &BTreeMap<String, RuntimeCapability>,
    selected: &[SelectedArchetype],
) -> String {
    let mut sections = vec![
        format!(
            "Bundled Ansible domain pack `{}` is active for this turn (schema v{}, generated {}, source {}).",
            pack.manifest.pack_id,
            pack.manifest.schema_version,
            pack.manifest.generated_at,
            pack.manifest.source_revision
        ),
        format!(
            "Treat the pack as a {} only. code_wins_on_conflict={}.",
            pack.manifest.pack_strength,
            pack.manifest.code_wins_on_conflict
        ),
        format!("Pack generator version: `{}`.", pack.manifest.generator_version),
        "Live repo code, current symbol resolution, and current tool output always override pack metadata.".to_string(),
        format!("Branch policy: `{branch_name}` resolved to `{branch_profile_name}`."),
    ];
    let branch_guidance = pack
        .branch_policy
        .get(branch_profile_name)
        .map(|profile| profile.guidance.clone())
        .unwrap_or_default();
    if !branch_guidance.is_empty() {
        sections.push(format!(
            "Branch guidance:\n{}",
            bullet_lines(&branch_guidance)
        ));
    }

    let referenced_capabilities = capability_ids_for_selected(selected, pack);
    if !referenced_capabilities.is_empty() {
        let capability_lines = referenced_capabilities
            .iter()
            .filter_map(|capability_id| {
                capabilities
                    .get(capability_id)
                    .map(|capability| (capability_id, capability))
            })
            .map(|(capability_id, capability)| {
                format!(
                    "- `{capability_id}`: {} [{}] ({})",
                    match capability.status {
                        CapabilityStatus::Runnable => "runnable",
                        CapabilityStatus::Unavailable => "unavailable",
                    },
                    capability.description,
                    capability.detail
                )
            })
            .collect::<Vec<_>>();
        if !capability_lines.is_empty() {
            sections.push(format!(
                "Environment capabilities:\n{}",
                capability_lines.join("\n")
            ));
        }
    }

    for archetype in selected {
        sections.push(render_archetype_message(pack, archetype));
    }

    sections.join("\n\n")
}

pub(crate) fn render_completion_prompt(
    state: &DomainTurnState,
    missing_runnable: &[String],
    blocked: &[String],
) -> String {
    let mut prompt = vec![
        "Before finishing, satisfy the Ansible domain-pack validation expectations for this turn.".to_string(),
        "The pack is only a strong default. If live repo code or current tool output disagrees, trust the repo and tool output.".to_string(),
        format!("Active branch policy: `{}`.", state.branch_profile_name),
    ];
    if !state.branch_profile.guidance.is_empty() {
        prompt.push(format!(
            "Branch guidance:\n{}",
            bullet_lines(&state.branch_profile.guidance)
        ));
    }
    if !missing_runnable.is_empty() {
        let lines = missing_runnable
            .iter()
            .filter_map(|validator_id| {
                state
                    .validator_states
                    .get(validator_id)
                    .map(|validator| format_missing_validator_line(validator_id, validator))
            })
            .collect::<Vec<_>>();
        prompt.push(format!(
            "Required runnable validators not yet observed:\n{}",
            lines.join("\n")
        ));
    }
    if !blocked.is_empty() {
        let lines = blocked
            .iter()
            .filter_map(|validator_id| {
                state.validator_states.get(validator_id).map(|validator| {
                    format_blocked_validator_line(validator_id, validator, &state.capabilities)
                })
            })
            .collect::<Vec<_>>();
        prompt.push(format!(
            "Blocked validators need an explicit waiver grounded in the environment capability map:\n{}",
            lines.join("\n")
        ));
    }
    prompt.join("\n\n")
}

pub(crate) fn render_runbook_prompt(
    runbook_id: &str,
    runbook: &RunbookSpec,
    command: &str,
) -> String {
    format!(
        "Ansible recovery runbook `{runbook_id}` matched the failed command `{command}`.\nReason: {}\nDebug next:\n{}",
        runbook.description,
        bullet_lines(&runbook.next_steps)
    )
}

fn render_archetype_message(pack: &DomainPack, archetype: &SelectedArchetype) -> String {
    let mut section = vec![format!(
        "Selected archetype `{}` with score {}.",
        archetype.id, archetype.score
    )];
    if !archetype.file_matches.is_empty() {
        section.push(format!(
            "Matched files:\n{}",
            bullet_lines(&archetype.file_matches)
        ));
    }
    if !archetype.symbol_matches.is_empty() {
        section.push(format!(
            "Matched symbols:\n{}",
            bullet_lines(&archetype.symbol_matches)
        ));
    }
    if !archetype.keyword_matches.is_empty() {
        section.push(format!(
            "Matched keywords:\n{}",
            bullet_lines(&archetype.keyword_matches)
        ));
    }
    if !archetype.hotspots.is_empty() {
        section.push(format!("Hotspots:\n{}", bullet_lines(&archetype.hotspots)));
    }
    if !archetype.read_first.is_empty() {
        let anchors = archetype
            .read_first
            .iter()
            .map(format_anchor_line)
            .collect::<Vec<_>>();
        section.push(format!("Read first:\n{}", anchors.join("\n")));
    }
    if !archetype.invariants.is_empty() {
        section.push(format!(
            "Subsystem invariants:\n{}",
            bullet_lines(&archetype.invariants)
        ));
    }

    let collateral_lines = archetype
        .collateral_ids
        .iter()
        .filter_map(|collateral_id| {
            pack.collateral
                .get(collateral_id)
                .map(|collateral| (collateral_id, collateral))
        })
        .map(|(collateral_id, collateral)| format_collateral_line(collateral_id, collateral))
        .collect::<Vec<_>>();
    if !collateral_lines.is_empty() {
        section.push(format!(
            "Required collateral:\n{}",
            collateral_lines.join("\n")
        ));
    }

    let validator_lines = archetype
        .validator_ids
        .iter()
        .filter_map(|validator_id| {
            pack.validators
                .get(validator_id)
                .map(|validator| (validator_id, validator))
        })
        .map(|(validator_id, validator)| format_validator_line(validator_id, validator))
        .collect::<Vec<_>>();
    if !validator_lines.is_empty() {
        section.push(format!(
            "Minimum validators:\n{}",
            validator_lines.join("\n")
        ));
    }

    let runbook_lines = archetype
        .runbook_ids
        .iter()
        .filter_map(|runbook_id| {
            pack.runbooks
                .get(runbook_id)
                .map(|runbook| (runbook_id, runbook))
        })
        .map(|(runbook_id, runbook)| format!("- `{runbook_id}`: {}", runbook.description))
        .collect::<Vec<_>>();
    if !runbook_lines.is_empty() {
        section.push(format!("Failure runbooks:\n{}", runbook_lines.join("\n")));
    }

    section.join("\n")
}

fn capability_ids_for_selected(selected: &[SelectedArchetype], pack: &DomainPack) -> Vec<String> {
    let mut ids = std::collections::HashSet::new();
    for archetype in selected {
        for validator_id in &archetype.validator_ids {
            if let Some(validator) = pack.validators.get(validator_id) {
                ids.extend(validator.required_capabilities.iter().cloned());
            }
        }
    }
    let mut ordered = ids.into_iter().collect::<Vec<_>>();
    ordered.sort_unstable();
    ordered
}

fn format_anchor_line(anchor: &ResolvedAnchor) -> String {
    let anchor_suffix = match anchor.state {
        AnchorState::Valid => "valid",
        AnchorState::Drifted => "drifted; search the live repo before trusting line numbers",
        AnchorState::Missing => "missing from the live repo; search the current code instead",
    };
    let symbol = anchor
        .symbol
        .as_ref()
        .map(|value| format!(" :: {value}"))
        .unwrap_or_default();
    let line = anchor
        .line
        .map(|line| format!(":{line}"))
        .unwrap_or_default();
    format!(
        "- `{}` -> `{}`{}{} ({anchor_suffix})",
        anchor.id, anchor.path, symbol, line
    )
}

fn format_collateral_line(collateral_id: &str, collateral: &CollateralSpec) -> String {
    let mut fragments = vec![format!("- `{collateral_id}`")];
    if let Some(description) = &collateral.description {
        fragments.push(description.clone());
    }
    if !collateral.paths.is_empty() {
        fragments.push(format!("paths: {}", collateral.paths.join(", ")));
    }
    if !collateral.notes.is_empty() {
        fragments.push(format!("notes: {}", collateral.notes.join("; ")));
    }
    fragments.join(" - ")
}

fn format_validator_line(validator_id: &str, validator: &ValidatorSpec) -> String {
    let commands = if validator.command_patterns.is_empty() {
        String::new()
    } else {
        format!("; commands: {}", validator.command_patterns.join(" | "))
    };
    format!("- `{validator_id}`: {}{commands}", validator.description)
}

fn format_missing_validator_line(validator_id: &str, validator: &ValidatorState) -> String {
    let commands = if validator.command_patterns.is_empty() {
        String::new()
    } else {
        format!(
            "; expected commands: {}",
            validator.command_patterns.join(" | ")
        )
    };
    format!("- `{validator_id}`: {}{commands}", validator.description)
}

fn format_blocked_validator_line(
    validator_id: &str,
    validator: &ValidatorState,
    capabilities: &BTreeMap<String, RuntimeCapability>,
) -> String {
    let capability_notes = validator
        .required_capabilities
        .iter()
        .filter_map(|capability_id| {
            capabilities.get(capability_id).map(|capability| {
                format!(
                    "{capability_id}={} ({})",
                    match capability.status {
                        CapabilityStatus::Runnable => "runnable",
                        CapabilityStatus::Unavailable => "unavailable",
                    },
                    capability.detail
                )
            })
        })
        .collect::<Vec<_>>();
    let waiver_hint = validator
        .waiver_hint
        .clone()
        .unwrap_or_else(|| "record a concrete waiver in the final response".to_string());
    format!(
        "- `{validator_id}`: {}; capabilities: {}; waiver: {}",
        validator.description,
        capability_notes.join(", "),
        waiver_hint
    )
}

fn bullet_lines(lines: &[String]) -> String {
    lines
        .iter()
        .map(|line| format!("- {line}"))
        .collect::<Vec<_>>()
        .join("\n")
}
