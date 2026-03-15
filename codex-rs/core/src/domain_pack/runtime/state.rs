use std::collections::BTreeMap;
use std::collections::HashSet;

use codex_protocol::models::ResponseItem;

use crate::domain_pack::model::BranchPolicyProfile;

pub(crate) const CLASSIFIER_FILE_WEIGHT: usize = 100;
pub(crate) const CLASSIFIER_SYMBOL_WEIGHT: usize = 35;
pub(crate) const CLASSIFIER_KEYWORD_WEIGHT: usize = 10;
pub(crate) const HIGH_CONFIDENCE_THRESHOLD: usize = 100;

#[derive(Debug, Clone)]
pub(crate) struct DomainTurnBootstrap {
    pub(crate) developer_message: ResponseItem,
    pub(crate) skill_items: Vec<ResponseItem>,
    pub(crate) state: DomainTurnState,
}

#[derive(Debug, Clone)]
pub(crate) struct DomainTurnState {
    pub(crate) selected: Vec<SelectedArchetype>,
    pub(crate) branch_profile_name: String,
    pub(crate) branch_profile: BranchPolicyProfile,
    pub(crate) capabilities: BTreeMap<String, RuntimeCapability>,
    pub(crate) validator_states: BTreeMap<String, ValidatorState>,
    pub(crate) validation_prompt_emitted: bool,
    pub(crate) recovery_messages: Vec<String>,
    pub(crate) emitted_runbooks: HashSet<String>,
}

#[derive(Debug, Clone)]
pub(crate) struct SelectedArchetype {
    pub(crate) id: String,
    pub(crate) score: usize,
    pub(crate) file_matches: Vec<String>,
    pub(crate) symbol_matches: Vec<String>,
    pub(crate) keyword_matches: Vec<String>,
    pub(crate) hotspots: Vec<String>,
    pub(crate) read_first: Vec<ResolvedAnchor>,
    pub(crate) invariants: Vec<String>,
    pub(crate) validator_ids: Vec<String>,
    pub(crate) collateral_ids: Vec<String>,
    pub(crate) runbook_ids: Vec<String>,
    pub(crate) skill_ids: Vec<String>,
}

#[derive(Debug, Clone)]
pub(crate) struct ResolvedAnchor {
    pub(crate) id: String,
    pub(crate) path: String,
    pub(crate) symbol: Option<String>,
    pub(crate) line: Option<usize>,
    pub(crate) state: AnchorState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AnchorState {
    Valid,
    Drifted,
    Missing,
}

#[derive(Debug, Clone)]
pub(crate) struct RuntimeCapability {
    pub(crate) description: String,
    pub(crate) status: CapabilityStatus,
    pub(crate) detail: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CapabilityStatus {
    Runnable,
    Unavailable,
}

#[derive(Debug, Clone)]
pub(crate) struct ValidatorState {
    pub(crate) runnable: bool,
    pub(crate) executed: bool,
    pub(crate) successful: bool,
    pub(crate) description: String,
    pub(crate) command_patterns: Vec<String>,
    pub(crate) waiver_hint: Option<String>,
    pub(crate) required_capabilities: Vec<String>,
}

impl DomainTurnState {
    pub(crate) fn high_confidence(&self) -> bool {
        self.selected
            .iter()
            .any(|archetype| archetype.score >= HIGH_CONFIDENCE_THRESHOLD)
    }

    pub(crate) fn selected_archetype_ids(&self) -> Vec<String> {
        self.selected
            .iter()
            .map(|archetype| archetype.id.clone())
            .collect()
    }
}
