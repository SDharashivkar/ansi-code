use std::collections::BTreeMap;
use std::collections::HashSet;
use std::path::Path;
use std::time::Duration;

use codex_protocol::user_input::UserInput;
use sha2::Digest;
use sha2::Sha256;
use tokio::process::Command;
use tokio::time::timeout;
use tracing::warn;
use wildmatch::WildMatch;

use crate::domain_pack::bundled::bundled_ansible_pack;
use crate::domain_pack::model::AnchorSpec;
use crate::domain_pack::model::BranchPolicyProfile;
use crate::domain_pack::model::CapabilitySpec;
use crate::domain_pack::model::DomainPack;
use crate::domain_pack::model::ValidatorSpec;
use crate::domain_pack::runtime::render::render_workspace_profile_packet;
use crate::domain_pack::runtime::state::AnchorState;
use crate::domain_pack::runtime::state::ArchetypeFallback;
use crate::domain_pack::runtime::state::ArchetypeRouteState;
use crate::domain_pack::runtime::state::CLASSIFIER_FILE_WEIGHT;
use crate::domain_pack::runtime::state::CLASSIFIER_KEYWORD_WEIGHT;
use crate::domain_pack::runtime::state::CLASSIFIER_SYMBOL_WEIGHT;
use crate::domain_pack::runtime::state::CapabilityStatus;
use crate::domain_pack::runtime::state::DomainTurnBootstrap;
use crate::domain_pack::runtime::state::DomainTurnState;
use crate::domain_pack::runtime::state::ResolvedAnchor;
use crate::domain_pack::runtime::state::RouteConfidence;
use crate::domain_pack::runtime::state::RuntimeCapability;
use crate::domain_pack::runtime::state::SelectedArchetype;
use crate::domain_pack::runtime::state::ValidatorState;
use crate::git_info::current_branch_name;
use crate::git_info::get_git_repo_root;

const GIT_STATUS_TIMEOUT: Duration = Duration::from_secs(2);
const LOW_CONFIDENCE_LEAD_THRESHOLD: usize = CLASSIFIER_SYMBOL_WEIGHT;

#[derive(Debug, Clone)]
pub(crate) struct ClassifiedArchetypes {
    pub(crate) route: ArchetypeRouteState,
    pub(crate) selected: Vec<SelectedArchetype>,
}

#[derive(Debug, Clone)]
struct CandidateScore {
    archetype: SelectedArchetype,
    path_score: usize,
    text_score: usize,
}

pub(crate) async fn prepare_turn(cwd: &Path, input: &[UserInput]) -> Option<DomainTurnBootstrap> {
    let pack = bundled_ansible_pack();
    let repo_root = get_git_repo_root(cwd).unwrap_or_else(|| cwd.to_path_buf());
    if !looks_like_ansible_repo(&repo_root) {
        return None;
    }
    let prompt_text = collect_input_text(input);
    let changed_files = changed_files(cwd).await;
    let explicit_paths = extract_path_tokens(&prompt_text);
    let branch_name = current_branch_name(cwd)
        .await
        .unwrap_or_else(|| "detached".to_string());
    let (branch_profile_name, branch_profile) = select_branch_profile(pack, &branch_name);
    let capabilities = evaluate_capabilities(pack, &repo_root);
    let classified = classify_archetypes(
        pack,
        &repo_root,
        &prompt_text,
        &changed_files,
        &explicit_paths,
    )?;

    let validator_states =
        build_validator_states(pack, &classified.route.validator_ids, &capabilities);
    let workspace_profile = render_workspace_profile_packet(
        pack,
        &branch_name,
        &branch_profile_name,
        &capabilities,
        &classified.route,
        &classified.selected,
    );
    Some(DomainTurnBootstrap {
        workspace_profile,
        state: DomainTurnState {
            route: classified.route,
            selected: classified.selected,
            branch_profile_name,
            branch_profile,
            capabilities,
            validator_states,
            validation_prompt_emitted: false,
            recovery_messages: Vec::new(),
            emitted_runbooks: HashSet::new(),
        },
    })
}

fn looks_like_ansible_repo(repo_root: &Path) -> bool {
    repo_root.join("lib/ansible").is_dir()
        || repo_root.join("bin/ansible").exists()
        || repo_root.join("bin/ansible-test").exists()
        || repo_root.join("test/lib/ansible_test").is_dir()
        || (repo_root.join("changelogs/config.yaml").is_file()
            && repo_root
                .join("packaging/release/changelogs/changelog.py")
                .is_file())
}

pub(crate) fn classify_archetypes(
    pack: &DomainPack,
    repo_root: &Path,
    prompt_text: &str,
    changed_files: &[String],
    explicit_paths: &[String],
) -> Option<ClassifiedArchetypes> {
    let refinement_text = strip_path_tokens(prompt_text);
    let prompt_lower = refinement_text.to_ascii_lowercase();
    let mut candidates = pack
        .archetypes
        .iter()
        .filter_map(|(id, spec)| {
            let file_matches = changed_files
                .iter()
                .chain(explicit_paths.iter())
                .filter(|path| {
                    spec.classifier
                        .file_globs
                        .iter()
                        .any(|glob| WildMatch::new(glob).matches(path))
                })
                .cloned()
                .collect::<Vec<_>>();
            let symbol_matches = spec
                .classifier
                .symbols
                .iter()
                .filter(|symbol| prompt_lower.contains(&symbol.to_ascii_lowercase()))
                .cloned()
                .collect::<Vec<_>>();
            let keyword_matches = spec
                .classifier
                .keywords
                .iter()
                .filter(|keyword| prompt_lower.contains(&keyword.to_ascii_lowercase()))
                .cloned()
                .collect::<Vec<_>>();

            let path_score = file_matches.len() * CLASSIFIER_FILE_WEIGHT;
            let text_score = symbol_matches.len() * CLASSIFIER_SYMBOL_WEIGHT
                + keyword_matches.len() * CLASSIFIER_KEYWORD_WEIGHT;
            if path_score == 0 && text_score == 0 {
                return None;
            }

            let read_first = spec
                .read_first
                .iter()
                .map(|anchor_id| resolve_anchor(pack, repo_root, anchor_id))
                .collect::<Vec<_>>();
            Some(CandidateScore {
                path_score,
                text_score,
                archetype: SelectedArchetype {
                    id: id.clone(),
                    score: path_score + text_score,
                    file_matches,
                    symbol_matches,
                    keyword_matches,
                    hotspots: spec.hotspots.clone(),
                    read_first,
                    invariants: spec.invariants.clone(),
                    validator_ids: spec.validators.clone(),
                    collateral_ids: spec.collateral.clone(),
                    runbook_ids: spec.runbooks.clone(),
                    skill_ids: spec.skills.clone(),
                },
            })
        })
        .collect::<Vec<_>>();

    if candidates.is_empty() {
        return None;
    }

    let has_path_matches = candidates.iter().any(|candidate| candidate.path_score > 0);
    if has_path_matches {
        candidates.retain(|candidate| candidate.path_score > 0);
        candidates.sort_by(|left, right| {
            right
                .path_score
                .cmp(&left.path_score)
                .then_with(|| right.text_score.cmp(&left.text_score))
                .then_with(|| left.archetype.id.cmp(&right.archetype.id))
        });
    } else {
        candidates.sort_by(|left, right| {
            right
                .text_score
                .cmp(&left.text_score)
                .then_with(|| left.archetype.id.cmp(&right.archetype.id))
        });
    }

    let confidence = classify_confidence(&candidates, has_path_matches);
    let selected = candidates
        .into_iter()
        .map(|candidate| candidate.archetype)
        .take(3)
        .collect::<Vec<_>>();
    let route = build_route(&selected, confidence)?;
    Some(ClassifiedArchetypes { route, selected })
}

pub(crate) fn resolve_anchor(
    pack: &DomainPack,
    repo_root: &Path,
    anchor_id: &str,
) -> ResolvedAnchor {
    let Some(anchor) = pack.anchors.get(anchor_id) else {
        return ResolvedAnchor {
            id: anchor_id.to_string(),
            path: anchor_id.to_string(),
            symbol: None,
            line: None,
            state: AnchorState::Missing,
        };
    };
    resolve_anchor_spec(anchor_id, anchor, repo_root)
}

pub(crate) fn evaluate_capabilities(
    pack: &DomainPack,
    repo_root: &Path,
) -> BTreeMap<String, RuntimeCapability> {
    pack.capabilities
        .iter()
        .map(|(id, spec)| (id.clone(), evaluate_capability(spec, repo_root)))
        .collect()
}

pub(crate) fn select_branch_profile(
    pack: &DomainPack,
    branch_name: &str,
) -> (String, BranchPolicyProfile) {
    let mut profiles = pack.branch_policy.iter().collect::<Vec<_>>();
    profiles
        .sort_by_key(|(_, profile)| profile.match_branches.iter().any(|pattern| pattern == "*"));
    for (profile_name, profile) in profiles {
        if profile
            .match_branches
            .iter()
            .any(|pattern| WildMatch::new(pattern).matches(branch_name))
        {
            return (profile_name.clone(), profile.clone());
        }
    }

    let fallback = pack
        .branch_policy
        .get("devel")
        .cloned()
        .unwrap_or(BranchPolicyProfile {
            match_branches: vec!["*".to_string()],
            guidance: Vec::new(),
        });
    ("devel".to_string(), fallback)
}

fn resolve_anchor_spec(anchor_id: &str, anchor: &AnchorSpec, repo_root: &Path) -> ResolvedAnchor {
    let absolute_path = repo_root.join(&anchor.path);
    let state = if !absolute_path.exists() {
        AnchorState::Missing
    } else {
        match std::fs::read_to_string(&absolute_path) {
            Ok(contents) => detect_anchor_state(anchor, &contents),
            Err(_) => AnchorState::Drifted,
        }
    };
    ResolvedAnchor {
        id: anchor_id.to_string(),
        path: anchor.path.clone(),
        symbol: anchor.symbol.clone(),
        line: anchor.line,
        state,
    }
}

fn detect_anchor_state(anchor: &AnchorSpec, contents: &str) -> AnchorState {
    if let Some(symbol) = &anchor.symbol
        && !contents.contains(symbol)
    {
        return AnchorState::Drifted;
    }

    let Some(expected_hash) = &anchor.content_hash else {
        return AnchorState::Valid;
    };
    let Some(line_number) = anchor.line else {
        return AnchorState::Valid;
    };
    let Some(line) = contents.lines().nth(line_number.saturating_sub(1)) else {
        return AnchorState::Drifted;
    };
    let actual_hash = sha256_hex(line.trim());
    if actual_hash == *expected_hash {
        AnchorState::Valid
    } else {
        AnchorState::Drifted
    }
}

fn build_validator_states(
    pack: &DomainPack,
    validator_ids: &[String],
    capabilities: &BTreeMap<String, RuntimeCapability>,
) -> BTreeMap<String, ValidatorState> {
    let mut validator_states = BTreeMap::new();
    for validator_id in validator_ids {
        if validator_states.contains_key(validator_id) {
            continue;
        }
        let Some(validator) = pack.validators.get(validator_id) else {
            continue;
        };
        let capability_sets = normalized_capability_sets(validator);
        let runnable = capability_sets.is_empty()
            || capability_sets.iter().any(|capability_set| {
                capability_set.iter().all(|capability_id| {
                    capabilities
                        .get(capability_id)
                        .map(|capability| capability.status == CapabilityStatus::Runnable)
                        .unwrap_or(false)
                })
            });
        validator_states.insert(
            validator_id.clone(),
            ValidatorState {
                runnable,
                executed: false,
                successful: false,
                description: validator.description.clone(),
                command_patterns: validator.command_patterns.clone(),
                waiver_hint: validator.waiver_hint.clone(),
                required_capabilities: validator.required_capabilities.clone(),
                capability_sets,
            },
        );
    }
    validator_states
}

fn classify_confidence(candidates: &[CandidateScore], has_path_matches: bool) -> RouteConfidence {
    let Some(primary) = candidates.first() else {
        return RouteConfidence::Low;
    };
    let Some(secondary) = candidates.get(1) else {
        return if has_path_matches {
            RouteConfidence::High
        } else if !primary.archetype.symbol_matches.is_empty() {
            RouteConfidence::Medium
        } else {
            RouteConfidence::Low
        };
    };

    if has_path_matches {
        if primary.path_score > secondary.path_score {
            RouteConfidence::High
        } else if primary.text_score > secondary.text_score {
            RouteConfidence::Medium
        } else {
            RouteConfidence::Low
        }
    } else {
        let lead = primary.text_score.saturating_sub(secondary.text_score);
        if !primary.archetype.symbol_matches.is_empty() && lead >= LOW_CONFIDENCE_LEAD_THRESHOLD {
            RouteConfidence::Medium
        } else {
            RouteConfidence::Low
        }
    }
}

fn build_route(
    selected: &[SelectedArchetype],
    confidence: RouteConfidence,
) -> Option<ArchetypeRouteState> {
    let primary = selected.first()?;
    let fallback_archetypes = if confidence == RouteConfidence::Low {
        selected
            .iter()
            .skip(1)
            .take(2)
            .map(|archetype| ArchetypeFallback {
                id: archetype.id.clone(),
                score: archetype.score,
            })
            .collect::<Vec<_>>()
    } else {
        Vec::new()
    };
    let read_first_files = if confidence == RouteConfidence::Low {
        low_confidence_read_first(selected)
    } else {
        primary.read_first.clone()
    };
    Some(ArchetypeRouteState {
        primary_archetype: primary.id.clone(),
        confidence,
        fallback_archetypes,
        read_first_files,
        invariants: primary.invariants.clone(),
        validator_ids: primary.validator_ids.clone(),
        collateral_ids: primary.collateral_ids.clone(),
        skill_ids: primary.skill_ids.clone(),
        runbook_ids: primary.runbook_ids.clone(),
    })
}

fn low_confidence_read_first(selected: &[SelectedArchetype]) -> Vec<ResolvedAnchor> {
    let mut anchors = Vec::new();
    let mut seen_paths = HashSet::new();
    let contenders = selected.iter().take(3).collect::<Vec<_>>();

    for archetype in &contenders {
        if let Some(anchor) = archetype
            .read_first
            .iter()
            .find(|anchor| seen_paths.insert(anchor.path.clone()))
        {
            anchors.push(anchor.clone());
        }
    }

    for archetype in &contenders {
        for anchor in &archetype.read_first {
            if anchors.len() >= 3 {
                return anchors;
            }
            if seen_paths.insert(anchor.path.clone()) {
                anchors.push(anchor.clone());
            }
        }
    }

    anchors
}

fn normalized_capability_sets(validator: &ValidatorSpec) -> Vec<Vec<String>> {
    if !validator.capability_sets.is_empty() {
        return validator.capability_sets.clone();
    }
    if validator.required_capabilities.is_empty() {
        return Vec::new();
    }
    vec![validator.required_capabilities.clone()]
}

fn evaluate_capability(spec: &CapabilitySpec, repo_root: &Path) -> RuntimeCapability {
    let repo_match = spec
        .repo_relative_paths
        .iter()
        .find(|relative| repo_root.join(relative).exists())
        .cloned();
    let command_matches = spec
        .command_names
        .iter()
        .map(|command| (command, which::which(command).ok()))
        .collect::<Vec<_>>();
    let all_commands_present =
        !command_matches.is_empty() && command_matches.iter().all(|(_, path)| path.is_some());
    let (status, detail) = if let Some(relative) = repo_match {
        (
            CapabilityStatus::Runnable,
            format!("repo path `{relative}` is present"),
        )
    } else if all_commands_present {
        let command_paths = command_matches
            .iter()
            .filter_map(|(_, path)| path.as_ref())
            .map(|path| format!("`{}`", path.to_string_lossy()))
            .collect::<Vec<_>>()
            .join(", ");
        (
            CapabilityStatus::Runnable,
            format!("commands available at {command_paths}"),
        )
    } else {
        (
            CapabilityStatus::Unavailable,
            spec.unavailable_hint
                .clone()
                .unwrap_or_else(|| "required tool or repo entrypoint is unavailable".to_string()),
        )
    };
    RuntimeCapability {
        description: spec.description.clone(),
        status,
        detail,
    }
}

fn collect_input_text(input: &[UserInput]) -> String {
    input
        .iter()
        .filter_map(|item| match item {
            UserInput::Text { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn strip_path_tokens(text: &str) -> String {
    text.split_whitespace()
        .filter(|raw_token| {
            let token = raw_token.trim_matches(|ch: char| {
                ch.is_ascii_punctuation() && ch != '/' && ch != '_' && ch != '*' && ch != '-'
            });
            !token.contains('/')
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn extract_path_tokens(text: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    for raw_token in text.split_whitespace() {
        let token = raw_token.trim_matches(|ch: char| {
            ch.is_ascii_punctuation() && ch != '/' && ch != '_' && ch != '*' && ch != '-'
        });
        if token.contains('/') {
            tokens.push(token.to_string());
        }
    }
    tokens.sort_unstable();
    tokens.dedup();
    tokens
}

async fn changed_files(cwd: &Path) -> Vec<String> {
    let Some(repo_root) = get_git_repo_root(cwd) else {
        return Vec::new();
    };
    let output = timeout(
        GIT_STATUS_TIMEOUT,
        Command::new("git")
            .arg("status")
            .arg("--porcelain")
            .current_dir(&repo_root)
            .output(),
    )
    .await;
    let Ok(Ok(output)) = output else {
        warn!("timed out or failed while computing git status for domain pack classification");
        return Vec::new();
    };
    if !output.status.success() {
        return Vec::new();
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut files = stdout
        .lines()
        .filter_map(parse_status_path)
        .collect::<Vec<_>>();
    files.sort_unstable();
    files.dedup();
    files
}

fn parse_status_path(line: &str) -> Option<String> {
    if line.len() < 4 {
        return None;
    }
    let path_part = line[3..].trim();
    if let Some((_, new_path)) = path_part.split_once(" -> ") {
        Some(new_path.trim().to_string())
    } else if path_part.is_empty() {
        None
    } else {
        Some(path_part.to_string())
    }
}

fn sha256_hex(text: &str) -> String {
    let mut digest = Sha256::new();
    digest.update(text.as_bytes());
    format!("{:x}", digest.finalize())
}
