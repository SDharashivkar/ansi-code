use std::fs;

use codex_otel::SessionTelemetry;
use codex_protocol::ThreadId;
use codex_protocol::models::FunctionCallOutputBody;
use codex_protocol::models::FunctionCallOutputPayload;
use codex_protocol::models::ResponseInputItem;
use codex_protocol::protocol::SessionSource;
use codex_protocol::user_input::UserInput;
use tempfile::TempDir;
use tokio::sync::Mutex;

use super::observe::blocked_validator_capabilities_for_test;
use super::observe::capability_status_name_for_test;
use super::observe::observe_tool_result;
use super::observe::render_completion_prompt_for_test;
use super::observe::runbook_matches;
use super::observe::validator_states_for_test;
use super::prepare_turn;
use super::selection::classify_archetypes;
use super::selection::evaluate_capabilities;
use super::selection::resolve_anchor;
use super::selection::select_branch_profile;
use crate::domain_pack::bundled::bundled_ansible_pack;
use crate::domain_pack::runtime::state::AnchorState;
use crate::domain_pack::runtime::state::CapabilityStatus;
use crate::domain_pack::runtime::state::RouteConfidence;
use crate::tools::context::ToolPayload;

fn test_session_telemetry() -> SessionTelemetry {
    SessionTelemetry::new(
        ThreadId::new(),
        "gpt-5.1",
        "gpt-5.1",
        None,
        None,
        None,
        "domain-pack-test".to_string(),
        false,
        "test".to_string(),
        SessionSource::Cli,
    )
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn classifier_prefers_file_matches() {
    let temp = TempDir::new().expect("tempdir");
    let repo_root = temp.path();
    fs::create_dir_all(repo_root.join("lib/ansible/plugins/inventory"))
        .expect("create inventory tree");
    fs::write(
        repo_root.join("lib/ansible/plugins/inventory/demo.py"),
        "class DemoInventoryPlugin:\n    pass\n",
    )
    .expect("write inventory plugin");

    let classified = classify_archetypes(
        bundled_ansible_pack(),
        repo_root,
        "touch lib/ansible/plugins/inventory/demo.py and also mention Templar precedence",
        &["lib/ansible/plugins/inventory/demo.py".to_string()],
        &["lib/ansible/plugins/inventory/demo.py".to_string()],
    )
    .expect("classified route");
    assert_eq!(classified.route.primary_archetype, "inventory");
    assert_eq!(classified.route.confidence, RouteConfidence::High);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn prepare_turn_skips_non_ansible_repo_even_with_matching_keywords() {
    let temp = TempDir::new().expect("tempdir");
    let input = vec![UserInput::Text {
        text: "Update docs and changelog release notes.".to_string(),
        text_elements: Vec::new(),
    }];

    let bootstrap = prepare_turn(temp.path(), &input).await;
    assert!(bootstrap.is_none());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn classifier_routes_vars_file_to_vars_templating() {
    let temp = TempDir::new().expect("tempdir");
    let repo_root = temp.path();
    fs::create_dir_all(repo_root.join("lib/ansible/vars")).expect("create vars tree");
    fs::create_dir_all(repo_root.join("lib/ansible/template")).expect("create template tree");
    fs::write(
        repo_root.join("lib/ansible/vars/manager.py"),
        "class VariableManager:\n    pass\n",
    )
    .expect("write variable manager");
    fs::write(
        repo_root.join("lib/ansible/template/__init__.py"),
        "class Templar:\n    pass\n",
    )
    .expect("write templar");

    let classified = classify_archetypes(
        bundled_ansible_pack(),
        repo_root,
        "Adjust lib/ansible/vars/manager.py to preserve include_vars precedence.",
        &["lib/ansible/vars/manager.py".to_string()],
        &["lib/ansible/vars/manager.py".to_string()],
    )
    .expect("classified route");
    assert_eq!(classified.route.primary_archetype, "vars_templating");
    assert_eq!(classified.route.confidence, RouteConfidence::High);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn classifier_routes_docs_file_to_docs_changelog() {
    let temp = TempDir::new().expect("tempdir");
    let repo_root = temp.path();
    fs::create_dir_all(repo_root.join("changelogs")).expect("create changelogs");
    fs::create_dir_all(repo_root.join("packaging/release/changelogs"))
        .expect("create release changelog tree");
    fs::create_dir_all(repo_root.join("packaging/release/versionhelper"))
        .expect("create versionhelper tree");
    fs::write(
        repo_root.join("changelogs/config.yaml"),
        "# Changelog configuration\n",
    )
    .expect("write changelog config");
    fs::write(
        repo_root.join("packaging/release/changelogs/changelog.py"),
        "#!/usr/bin/env python\n",
    )
    .expect("write changelog generator");
    fs::write(
        repo_root.join("packaging/release/versionhelper/version_helper.py"),
        "#!/usr/bin/env python\n",
    )
    .expect("write version helper");

    let classified = classify_archetypes(
        bundled_ansible_pack(),
        repo_root,
        "Update changelogs/config.yaml and keep release note generation healthy.",
        &["changelogs/config.yaml".to_string()],
        &["changelogs/config.yaml".to_string()],
    )
    .expect("classified route");
    assert_eq!(classified.route.primary_archetype, "docs_changelog");
    assert_eq!(classified.route.confidence, RouteConfidence::High);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn classifier_refines_ambiguous_path_matches_with_task_text() {
    let temp = TempDir::new().expect("tempdir");
    let repo_root = temp.path();
    fs::create_dir_all(repo_root.join("lib/ansible/config")).expect("create config tree");
    fs::create_dir_all(repo_root.join("lib/ansible/cli")).expect("create cli tree");
    fs::write(
        repo_root.join("lib/ansible/config/base.yml"),
        "defaults: {}\n",
    )
    .expect("write config");
    fs::write(
        repo_root.join("lib/ansible/cli/__init__.py"),
        "class CLI:\n    pass\n",
    )
    .expect("write cli");

    let classified = classify_archetypes(
        bundled_ansible_pack(),
        repo_root,
        "Update lib/ansible/config/base.yml and lib/ansible/cli/__init__.py; focus on ansible-config dump behavior.",
        &[
            "lib/ansible/config/base.yml".to_string(),
            "lib/ansible/cli/__init__.py".to_string(),
        ],
        &[
            "lib/ansible/config/base.yml".to_string(),
            "lib/ansible/cli/__init__.py".to_string(),
        ],
    )
    .expect("classified route");

    assert_eq!(classified.route.primary_archetype, "config");
    assert_eq!(classified.route.confidence, RouteConfidence::Medium);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn classifier_uses_text_only_route_when_no_paths_match() {
    let temp = TempDir::new().expect("tempdir");
    let repo_root = temp.path();
    fs::create_dir_all(repo_root.join("lib/ansible/inventory")).expect("create inventory tree");
    fs::create_dir_all(repo_root.join("lib/ansible/plugins/inventory"))
        .expect("create plugin tree");
    fs::write(
        repo_root.join("lib/ansible/inventory/manager.py"),
        "class InventoryManager:\n    pass\n",
    )
    .expect("write manager");
    fs::write(
        repo_root.join("lib/ansible/plugins/inventory/__init__.py"),
        "class BaseInventoryPlugin:\n    pass\n",
    )
    .expect("write plugin base");

    let classified = classify_archetypes(
        bundled_ansible_pack(),
        repo_root,
        "InventoryManager should preserve --graph output for ansible-inventory.",
        &[],
        &[],
    )
    .expect("classified route");

    assert_eq!(classified.route.primary_archetype, "inventory");
    assert_eq!(classified.route.confidence, RouteConfidence::Medium);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn classifier_marks_weak_text_only_route_low_and_tracks_fallbacks() {
    let temp = TempDir::new().expect("tempdir");
    let repo_root = temp.path();
    fs::create_dir_all(repo_root.join("lib/ansible/config")).expect("create config tree");
    fs::create_dir_all(repo_root.join("lib/ansible/cli")).expect("create cli tree");
    fs::write(
        repo_root.join("lib/ansible/config/manager.py"),
        "class ConfigManager:\n    pass\n",
    )
    .expect("write config manager");
    fs::write(
        repo_root.join("lib/ansible/cli/__init__.py"),
        "class CLI:\n    pass\n",
    )
    .expect("write cli");

    let classified = classify_archetypes(
        bundled_ansible_pack(),
        repo_root,
        "Need help with config and manpage behavior.",
        &[],
        &[],
    )
    .expect("classified route");

    assert_eq!(classified.route.confidence, RouteConfidence::Low);
    assert!(!classified.route.fallback_archetypes.is_empty());
    assert!(classified.route.read_first_files.len() >= 2);
}

#[test]
fn branch_policy_selects_stable_profile() {
    let pack = bundled_ansible_pack();
    assert_eq!(select_branch_profile(pack, "stable-2.17").0, "stable");
    assert_eq!(select_branch_profile(pack, "devel").0, "devel");
}

#[test]
fn environment_capability_uses_repo_entrypoints() {
    let temp = TempDir::new().expect("tempdir");
    fs::create_dir_all(temp.path().join("bin")).expect("create bin");
    fs::write(temp.path().join("bin/ansible-inventory"), "#!/bin/sh\n").expect("write bin");

    assert_eq!(
        evaluate_capabilities(bundled_ansible_pack(), temp.path())
            .get("ansible_inventory")
            .map(|capability| match capability.status {
                CapabilityStatus::Runnable => "runnable",
                CapabilityStatus::Unavailable => "unavailable",
            }),
        Some("runnable")
    );
}

#[test]
fn environment_capability_detects_ansible_connection_entrypoint() {
    let temp = TempDir::new().expect("tempdir");
    fs::create_dir_all(temp.path().join("bin")).expect("create bin");
    fs::write(temp.path().join("bin/ansible-connection"), "#!/bin/sh\n")
        .expect("write ansible-connection");

    assert_eq!(
        evaluate_capabilities(bundled_ansible_pack(), temp.path())
            .get("ansible_connection")
            .map(|capability| match capability.status {
                CapabilityStatus::Runnable => "runnable",
                CapabilityStatus::Unavailable => "unavailable",
            }),
        Some("runnable")
    );
}

#[test]
fn anchor_drift_falls_back_to_live_repo_search() {
    let temp = TempDir::new().expect("tempdir");
    fs::create_dir_all(temp.path().join("lib/ansible/inventory")).expect("create tree");
    fs::write(
        temp.path().join("lib/ansible/inventory/manager.py"),
        "class NotInventoryManager:\n    pass\n",
    )
    .expect("write anchor file");

    let pack = bundled_ansible_pack();
    let states = pack.archetypes["inventory"]
        .read_first
        .iter()
        .map(|anchor_id| {
            let resolved = resolve_anchor(pack, temp.path(), anchor_id);
            let state = match resolved.state {
                AnchorState::Valid => "valid",
                AnchorState::Drifted => "drifted",
                AnchorState::Missing => "missing",
            };
            (anchor_id.clone(), state.to_string())
        })
        .collect::<Vec<_>>();
    assert!(
        states
            .iter()
            .any(|(id, state)| id == "inventory_manager" && state == "drifted"),
        "inventory_manager anchor should drift when the live symbol moves",
    );
}

#[test]
fn runbook_matching_uses_command_and_output() {
    let runbook = bundled_ansible_pack()
        .runbooks
        .get("inventory_parse_failure")
        .expect("inventory runbook");
    assert!(runbook_matches(
        runbook,
        "bin/ansible-inventory --list",
        "error! failed to parse inventory source",
    ));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn completion_prompt_mentions_waiver_for_blocked_validators() {
    let temp = TempDir::new().expect("tempdir");
    fs::create_dir_all(temp.path().join("lib/ansible/plugins/inventory")).expect("create tree");
    fs::write(
        temp.path().join("lib/ansible/plugins/inventory/demo.py"),
        "class DemoInventoryPlugin:\n    pass\n",
    )
    .expect("write plugin");
    let input = vec![UserInput::Text {
        text: "Update lib/ansible/plugins/inventory/demo.py".to_string(),
        text_elements: Vec::new(),
    }];
    let mut bootstrap = prepare_turn(temp.path(), &input)
        .await
        .expect("domain bootstrap");
    let prompt =
        render_completion_prompt_for_test(&mut bootstrap.state).expect("completion prompt");
    assert!(prompt.contains("explicit waiver"));
    assert!(prompt.contains("ansible_inventory"));
    assert!(prompt.contains("Primary archetype route: `inventory` [high]."));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn low_confidence_turn_skips_skill_injection_and_completion_prompt() {
    let temp = TempDir::new().expect("tempdir");
    fs::create_dir_all(temp.path().join("lib/ansible/config")).expect("create config tree");
    fs::create_dir_all(temp.path().join("lib/ansible/cli")).expect("create cli tree");
    fs::write(
        temp.path().join("lib/ansible/config/manager.py"),
        "class ConfigManager:\n    pass\n",
    )
    .expect("write config");
    fs::write(
        temp.path().join("lib/ansible/cli/__init__.py"),
        "class CLI:\n    pass\n",
    )
    .expect("write cli");

    let input = vec![UserInput::Text {
        text: "Need help with config and manpage behavior.".to_string(),
        text_elements: Vec::new(),
    }];
    let mut bootstrap = prepare_turn(temp.path(), &input)
        .await
        .expect("domain bootstrap");

    assert_eq!(bootstrap.state.route.confidence, RouteConfidence::Low);
    assert!(
        bootstrap
            .workspace_profile
            .developer_context
            .contains("Fallback candidates")
    );
    assert!(
        bootstrap
            .workspace_profile
            .contextual_user_context
            .is_none()
    );
    assert!(render_completion_prompt_for_test(&mut bootstrap.state).is_none());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn validator_observation_marks_matching_validator_only() {
    let temp = TempDir::new().expect("tempdir");
    fs::create_dir_all(temp.path().join("lib/ansible/plugins/inventory")).expect("create tree");
    fs::create_dir_all(temp.path().join("lib/ansible/inventory")).expect("create inventory tree");
    fs::create_dir_all(temp.path().join("bin")).expect("create bin");
    fs::write(
        temp.path().join("lib/ansible/plugins/inventory/demo.py"),
        "class DemoInventoryPlugin:\n    pass\n",
    )
    .expect("write plugin");
    fs::write(
        temp.path().join("lib/ansible/inventory/manager.py"),
        "class InventoryManager:\n    pass\n",
    )
    .expect("write manager");
    fs::write(temp.path().join("bin/ansible-test"), "#!/bin/sh\n").expect("write ansible-test");
    let input = vec![UserInput::Text {
        text: "Update lib/ansible/plugins/inventory/demo.py".to_string(),
        text_elements: Vec::new(),
    }];
    let bootstrap = prepare_turn(temp.path(), &input)
        .await
        .expect("domain bootstrap");
    let state = Mutex::new(Some(bootstrap.state));
    let response = ResponseInputItem::FunctionCallOutput {
        call_id: "call-1".to_string(),
        output: FunctionCallOutputPayload {
            body: FunctionCallOutputBody::Text("ok".to_string()),
            success: Some(true),
        },
    };
    observe_tool_result(
        &state,
        &test_session_telemetry(),
        "shell_command",
        &ToolPayload::Function {
            arguments: serde_json::json!({
                "command": "ansible-test units --target lib/ansible/plugins/inventory"
            })
            .to_string(),
        },
        &response,
    )
    .await;

    let guard = state.lock().await;
    let state = guard.as_ref().expect("domain state");
    let validator_states = validator_states_for_test(state);
    assert!(
        validator_states
            .iter()
            .any(|entry| entry == &("inventory_units".to_string(), true, true, true))
    );
    assert!(
        validator_states
            .iter()
            .any(|entry| entry == &("inventory_cli".to_string(), false, false, false))
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn prepare_turn_preserves_blocked_capability_details() {
    let temp = TempDir::new().expect("tempdir");
    fs::create_dir_all(temp.path().join("lib/ansible/cli")).expect("create cli tree");
    fs::write(
        temp.path().join("lib/ansible/cli/__init__.py"),
        "class CLI:\n    pass\n",
    )
    .expect("write cli");
    let input = vec![UserInput::Text {
        text: "Update lib/ansible/cli/__init__.py".to_string(),
        text_elements: Vec::new(),
    }];
    let bootstrap = prepare_turn(temp.path(), &input)
        .await
        .expect("domain bootstrap");
    let blocked = blocked_validator_capabilities_for_test(&bootstrap.state);
    assert!(blocked.contains(&"docs_generation".to_string()));
    assert_eq!(
        capability_status_name_for_test(&bootstrap.state, "docs_generation").as_deref(),
        Some("unavailable")
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn docs_turn_tracks_changelog_validators() {
    let temp = TempDir::new().expect("tempdir");
    fs::create_dir_all(temp.path().join("bin")).expect("create bin");
    fs::create_dir_all(temp.path().join("changelogs")).expect("create changelogs");
    fs::create_dir_all(temp.path().join("packaging/release/changelogs"))
        .expect("create release changelog tree");
    fs::create_dir_all(temp.path().join("packaging/release/versionhelper"))
        .expect("create versionhelper tree");
    fs::write(
        temp.path().join("changelogs/config.yaml"),
        "# Changelog configuration\n",
    )
    .expect("write changelog config");
    fs::write(
        temp.path()
            .join("packaging/release/changelogs/changelog.py"),
        "#!/usr/bin/env python\n",
    )
    .expect("write changelog generator");
    fs::write(
        temp.path()
            .join("packaging/release/versionhelper/version_helper.py"),
        "#!/usr/bin/env python\n",
    )
    .expect("write version helper");
    fs::write(temp.path().join("bin/ansible-test"), "#!/bin/sh\n").expect("write ansible-test");
    let input = vec![UserInput::Text {
        text: "Update changelogs/config.yaml for a stable branch fix.".to_string(),
        text_elements: Vec::new(),
    }];
    let bootstrap = prepare_turn(temp.path(), &input)
        .await
        .expect("domain bootstrap");
    let state = Mutex::new(Some(bootstrap.state));
    let response = ResponseInputItem::FunctionCallOutput {
        call_id: "call-1".to_string(),
        output: FunctionCallOutputPayload {
            body: FunctionCallOutputBody::Text("ok".to_string()),
            success: Some(true),
        },
    };
    observe_tool_result(
        &state,
        &test_session_telemetry(),
        "shell_command",
        &ToolPayload::Function {
            arguments: serde_json::json!({
                "command": "ansible-test sanity changelogs/"
            })
            .to_string(),
        },
        &response,
    )
    .await;

    let guard = state.lock().await;
    let state = guard.as_ref().expect("domain state");
    let validator_states = validator_states_for_test(state);
    assert!(
        validator_states
            .iter()
            .any(|entry| entry == &("changelog_checks".to_string(), true, true, true)),
        "primary route: {}; validator states: {validator_states:?}",
        state.route.primary_archetype
    );
}
