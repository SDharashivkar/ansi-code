use std::collections::BTreeMap;

use serde::Deserialize;
use serde::Serialize;

#[derive(Debug, Clone, Deserialize, Serialize)]
pub(crate) struct ManifestFile {
    pub(crate) schema_version: u32,
    pub(crate) pack_id: String,
    pub(crate) generator_version: String,
    pub(crate) source_revision: String,
    pub(crate) generated_at: String,
    pub(crate) pack_strength: String,
    pub(crate) code_wins_on_conflict: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub(crate) struct ArchetypesFile {
    pub(crate) archetypes: BTreeMap<String, ArchetypeSpec>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub(crate) struct ArchetypeSpec {
    pub(crate) classifier: ArchetypeClassifier,
    #[serde(default)]
    pub(crate) hotspots: Vec<String>,
    #[serde(default)]
    pub(crate) read_first: Vec<String>,
    #[serde(default)]
    pub(crate) invariants: Vec<String>,
    #[serde(default)]
    pub(crate) validators: Vec<String>,
    #[serde(default)]
    pub(crate) collateral: Vec<String>,
    #[serde(default)]
    pub(crate) runbooks: Vec<String>,
    #[serde(default)]
    pub(crate) skills: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub(crate) struct ArchetypeClassifier {
    #[serde(default)]
    pub(crate) file_globs: Vec<String>,
    #[serde(default)]
    pub(crate) symbols: Vec<String>,
    #[serde(default)]
    pub(crate) keywords: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub(crate) struct AnchorsFile {
    pub(crate) anchors: BTreeMap<String, AnchorSpec>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub(crate) struct AnchorSpec {
    pub(crate) path: String,
    pub(crate) symbol: Option<String>,
    pub(crate) line: Option<usize>,
    pub(crate) content_hash: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub(crate) struct ValidatorsFile {
    pub(crate) validators: BTreeMap<String, ValidatorSpec>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub(crate) struct ValidatorSpec {
    pub(crate) description: String,
    #[serde(default)]
    pub(crate) command_patterns: Vec<String>,
    #[serde(default)]
    pub(crate) required_capabilities: Vec<String>,
    #[serde(default)]
    pub(crate) capability_sets: Vec<Vec<String>>,
    pub(crate) waiver_hint: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub(crate) struct CollateralFile {
    pub(crate) collateral: BTreeMap<String, CollateralSpec>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub(crate) struct CollateralSpec {
    pub(crate) description: Option<String>,
    #[serde(default)]
    pub(crate) paths: Vec<String>,
    #[serde(default)]
    pub(crate) notes: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub(crate) struct RunbooksFile {
    pub(crate) runbooks: BTreeMap<String, RunbookSpec>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub(crate) struct RunbookSpec {
    pub(crate) description: String,
    #[serde(default)]
    pub(crate) command_patterns: Vec<String>,
    #[serde(default)]
    pub(crate) output_substrings: Vec<String>,
    #[serde(default)]
    pub(crate) next_steps: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub(crate) struct BranchPolicyFile {
    pub(crate) profiles: BTreeMap<String, BranchPolicyProfile>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub(crate) struct BranchPolicyProfile {
    #[serde(default)]
    pub(crate) match_branches: Vec<String>,
    #[serde(default)]
    pub(crate) guidance: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub(crate) struct EnvironmentFile {
    pub(crate) capabilities: BTreeMap<String, CapabilitySpec>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub(crate) struct CapabilitySpec {
    pub(crate) description: String,
    #[serde(default)]
    pub(crate) command_names: Vec<String>,
    #[serde(default)]
    pub(crate) repo_relative_paths: Vec<String>,
    pub(crate) unavailable_hint: Option<String>,
}

#[derive(Debug, Clone)]
pub(crate) struct BundledSkill {
    pub(crate) contents: String,
}

#[derive(Debug, Clone)]
pub(crate) struct DomainPack {
    pub(crate) manifest: ManifestFile,
    pub(crate) archetypes: BTreeMap<String, ArchetypeSpec>,
    pub(crate) anchors: BTreeMap<String, AnchorSpec>,
    pub(crate) validators: BTreeMap<String, ValidatorSpec>,
    pub(crate) collateral: BTreeMap<String, CollateralSpec>,
    pub(crate) runbooks: BTreeMap<String, RunbookSpec>,
    pub(crate) branch_policy: BTreeMap<String, BranchPolicyProfile>,
    pub(crate) capabilities: BTreeMap<String, CapabilitySpec>,
    pub(crate) skills: BTreeMap<String, BundledSkill>,
}
