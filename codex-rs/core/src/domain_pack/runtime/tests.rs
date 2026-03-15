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

    let selected = classify_archetypes(
        bundled_ansible_pack(),
        repo_root,
        "touch lib/ansible/plugins/inventory/demo.py and mention handlers",
        &["lib/ansible/plugins/inventory/demo.py".to_string()],
        &["lib/ansible/plugins/inventory/demo.py".to_string()],
    )
    .into_iter()
    .map(|selection| selection.id)
    .collect::<Vec<_>>();
    assert_eq!(selected.first().map(String::as_str), Some("inventory"));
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
