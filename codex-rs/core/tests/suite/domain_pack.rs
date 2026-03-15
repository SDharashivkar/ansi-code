use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;

use anyhow::Context;
use anyhow::Result;
use core_test_support::responses::ev_assistant_message;
use core_test_support::responses::ev_completed;
use core_test_support::responses::ev_function_call;
use core_test_support::responses::ev_response_created;
use core_test_support::responses::mount_sse_sequence;
use core_test_support::responses::sse;
use core_test_support::responses::start_mock_server;
use core_test_support::skip_if_no_network;
use core_test_support::test_codex::test_codex;
use serde_json::json;

fn completion_sequence() -> Vec<String> {
    vec![
        sse(vec![
            ev_response_created("resp-1"),
            ev_assistant_message("msg-1", "first draft"),
            ev_completed("resp-1"),
        ]),
        sse(vec![
            ev_response_created("resp-2"),
            ev_assistant_message("msg-2", "final answer with explicit waiver"),
            ev_completed("resp-2"),
        ]),
    ]
}

fn init_git_repo(cwd: &Path, branch: &str) -> Result<()> {
    let output = Command::new("git")
        .args(["init", "-b", branch])
        .current_dir(cwd)
        .output()
        .context("run git init")?;
    anyhow::ensure!(
        output.status.success(),
        "git init failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(())
}

fn write_workspace_file(cwd: &Path, relative: &str, contents: &str) -> Result<()> {
    let path = cwd.join(relative);
    let parent = path.parent().context("file should have parent")?;
    fs::create_dir_all(parent).with_context(|| format!("create parent for {relative}"))?;
    fs::write(&path, contents).with_context(|| format!("write {relative}"))?;
    Ok(())
}

fn write_executable(cwd: &Path, relative: &str, contents: &str) -> Result<()> {
    write_workspace_file(cwd, relative, contents)?;
    let path = cwd.join(relative);
    let mut permissions = fs::metadata(&path)?.permissions();
    permissions.set_mode(0o755);
    fs::set_permissions(&path, permissions).with_context(|| format!("chmod {relative}"))?;
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn inventory_turn_injects_domain_context_and_completion_prompt() -> Result<()> {
    skip_if_no_network!(Ok(()));

    let server = start_mock_server().await;
    let request_log = mount_sse_sequence(
        &server,
        vec![
            sse(vec![
                ev_response_created("resp-1"),
                ev_assistant_message("msg-1", "first draft"),
                ev_completed("resp-1"),
            ]),
            sse(vec![
                ev_response_created("resp-2"),
                ev_assistant_message("msg-2", "final answer with explicit waiver"),
                ev_completed("resp-2"),
            ]),
        ],
    )
    .await;

    let test = test_codex().with_model("gpt-5.1").build(&server).await?;
    init_git_repo(test.cwd_path(), "stable-2.17")?;
    write_workspace_file(
        test.cwd_path(),
        "lib/ansible/plugins/inventory/demo.py",
        "class DemoInventoryPlugin:\n    pass\n",
    )?;
    write_workspace_file(
        test.cwd_path(),
        "lib/ansible/inventory/manager.py",
        "class InventoryManager:\n    pass\n",
    )?;
    write_workspace_file(
        test.cwd_path(),
        "lib/ansible/plugins/inventory/__init__.py",
        "class BaseInventoryPlugin:\n    pass\n",
    )?;
    write_executable(
        test.cwd_path(),
        "bin/ansible-inventory",
        "#!/bin/sh\necho '{}'\n",
    )?;

    test.submit_turn("Update lib/ansible/plugins/inventory/demo.py to fix inventory graph output.")
        .await?;

    let requests = request_log.requests();
    assert_eq!(requests.len(), 2);

    let first_developer = requests[0].message_input_texts("developer").join("\n");
    assert!(first_developer.contains("Bundled Ansible domain pack `ansible`"));
    assert!(first_developer.contains("Primary archetype route `inventory` with confidence `high`"));
    assert!(first_developer.contains("ansible-inventory --list"));
    assert!(first_developer.contains("Branch policy: `stable-2.17` resolved to `stable`"));
    assert!(first_developer.contains("Live repo code"));

    let first_user = requests[0].message_input_texts("user").join("\n");
    assert!(first_user.contains("# Inventory Workflow"));

    let second_developer = requests[1].message_input_texts("developer").join("\n");
    assert!(
        second_developer
            .contains("Before finishing, satisfy the Ansible domain-pack validation expectations")
    );
    assert!(second_developer.contains("Required runnable validators not yet observed"));
    assert!(second_developer.contains("explicit waiver"));

    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn inventory_failure_injects_recovery_runbook_prompt() -> Result<()> {
    skip_if_no_network!(Ok(()));

    let server = start_mock_server().await;
    let call_id = "inventory-shell-call";
    let tool_args = serde_json::to_string(&json!({
        "command": "bin/ansible-inventory --list",
        "timeout_ms": 2_000,
        "login": false,
    }))?;
    let request_log = mount_sse_sequence(
        &server,
        vec![
            sse(vec![
                ev_response_created("resp-1"),
                ev_function_call(call_id, "shell_command", &tool_args),
                ev_completed("resp-1"),
            ]),
            sse(vec![
                ev_response_created("resp-2"),
                ev_assistant_message("msg-1", "I inspected the parser path."),
                ev_completed("resp-2"),
            ]),
            sse(vec![
                ev_response_created("resp-3"),
                ev_assistant_message("msg-2", "final answer with explicit waiver"),
                ev_completed("resp-3"),
            ]),
        ],
    )
    .await;

    let test = test_codex().with_model("gpt-5.1").build(&server).await?;
    init_git_repo(test.cwd_path(), "devel")?;
    write_workspace_file(
        test.cwd_path(),
        "lib/ansible/plugins/inventory/demo.py",
        "class DemoInventoryPlugin:\n    pass\n",
    )?;
    write_workspace_file(
        test.cwd_path(),
        "lib/ansible/inventory/manager.py",
        "class InventoryManager:\n    pass\n",
    )?;
    write_workspace_file(
        test.cwd_path(),
        "lib/ansible/plugins/inventory/__init__.py",
        "class BaseInventoryPlugin:\n    pass\n",
    )?;
    write_executable(
        test.cwd_path(),
        "bin/ansible-inventory",
        "#!/bin/sh\necho 'ERROR! Failed to parse inventory source' >&2\nexit 1\n",
    )?;

    test.submit_turn(
        "Fix lib/ansible/plugins/inventory/demo.py so ansible-inventory --list works again.",
    )
    .await?;

    let requests = request_log.requests();
    assert_eq!(requests.len(), 3);

    let recovery_prompt = requests[1].message_input_texts("developer").join("\n");
    assert!(recovery_prompt.contains("Ansible recovery runbook `inventory_parse_failure` matched"));
    assert!(recovery_prompt.contains("bin/ansible-inventory --list"));
    assert!(recovery_prompt.contains("Inspect lib/ansible/inventory/manager.py"));

    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn executor_strategy_turn_injects_expected_context() -> Result<()> {
    skip_if_no_network!(Ok(()));

    let server = start_mock_server().await;
    let request_log = mount_sse_sequence(&server, completion_sequence()).await;
    let test = test_codex().with_model("gpt-5.1").build(&server).await?;

    init_git_repo(test.cwd_path(), "devel")?;
    write_workspace_file(
        test.cwd_path(),
        "lib/ansible/plugins/strategy/free.py",
        "class StrategyModule:\n    pass\n",
    )?;
    write_workspace_file(
        test.cwd_path(),
        "lib/ansible/plugins/strategy/__init__.py",
        "class StrategyBase:\n    pass\n",
    )?;
    write_workspace_file(
        test.cwd_path(),
        "lib/ansible/executor/task_queue_manager.py",
        "class TaskQueueManager:\n    pass\n",
    )?;
    write_workspace_file(
        test.cwd_path(),
        "lib/ansible/executor/playbook_executor.py",
        "class PlaybookExecutor:\n    pass\n",
    )?;

    test.submit_turn(
        "Adjust lib/ansible/plugins/strategy/free.py to preserve handlers and include_import behavior.",
    )
    .await?;

    let first_developer = request_log.requests()[0]
        .message_input_texts("developer")
        .join("\n");
    let first_user = request_log.requests()[0]
        .message_input_texts("user")
        .join("\n");
    assert!(
        first_developer
            .contains("Primary archetype route `executor_strategy` with confidence `high`")
    );
    assert!(first_developer.contains("ansible-test integration handlers"));
    assert!(first_developer.contains("include_import"));
    assert!(first_user.contains("# Strategy And Executor Workflow"));

    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn config_turn_injects_expected_context() -> Result<()> {
    skip_if_no_network!(Ok(()));

    let server = start_mock_server().await;
    let request_log = mount_sse_sequence(&server, completion_sequence()).await;
    let test = test_codex().with_model("gpt-5.1").build(&server).await?;

    init_git_repo(test.cwd_path(), "devel")?;
    write_workspace_file(
        test.cwd_path(),
        "lib/ansible/config/manager.py",
        "class ConfigManager:\n    pass\n",
    )?;
    write_workspace_file(
        test.cwd_path(),
        "lib/ansible/config/base.yml",
        "defaults: {}\n",
    )?;
    write_executable(
        test.cwd_path(),
        "bin/ansible-config",
        "#!/bin/sh\necho ok\n",
    )?;

    test.submit_turn("Update lib/ansible/config/manager.py and verify ansible-config dump output.")
        .await?;

    let first_developer = request_log.requests()[0]
        .message_input_texts("developer")
        .join("\n");
    let first_user = request_log.requests()[0]
        .message_input_texts("user")
        .join("\n");
    assert!(first_developer.contains("Primary archetype route `config` with confidence `high`"));
    assert!(first_developer.contains("ansible-config dump"));
    assert!(first_user.contains("# Config Workflow"));

    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn vars_templating_turn_injects_expected_context() -> Result<()> {
    skip_if_no_network!(Ok(()));

    let server = start_mock_server().await;
    let request_log = mount_sse_sequence(&server, completion_sequence()).await;
    let test = test_codex().with_model("gpt-5.1").build(&server).await?;

    init_git_repo(test.cwd_path(), "devel")?;
    write_workspace_file(
        test.cwd_path(),
        "lib/ansible/vars/manager.py",
        "class VariableManager:\n    pass\n",
    )?;
    write_workspace_file(
        test.cwd_path(),
        "lib/ansible/template/__init__.py",
        "class Templar:\n    pass\n",
    )?;
    write_workspace_file(
        test.cwd_path(),
        "lib/ansible/utils/vars.py",
        "def combine_vars():\n    return {}\n",
    )?;

    test.submit_turn(
        "Adjust lib/ansible/vars/manager.py to preserve include_vars and set_fact precedence.",
    )
    .await?;

    let first_developer = request_log.requests()[0]
        .message_input_texts("developer")
        .join("\n");
    let first_user = request_log.requests()[0]
        .message_input_texts("user")
        .join("\n");
    assert!(
        first_developer
            .contains("Primary archetype route `vars_templating` with confidence `high`")
    );
    assert!(first_developer.contains("ansible-test integration var_blending"));
    assert!(first_developer.contains("VariableManager"));
    assert!(first_user.contains("# Vars And Templating Workflow"));

    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn module_turn_injects_expected_context() -> Result<()> {
    skip_if_no_network!(Ok(()));

    let server = start_mock_server().await;
    let request_log = mount_sse_sequence(&server, completion_sequence()).await;
    let test = test_codex().with_model("gpt-5.1").build(&server).await?;

    init_git_repo(test.cwd_path(), "devel")?;
    write_workspace_file(
        test.cwd_path(),
        "lib/ansible/modules/ping.py",
        "DOCUMENTATION = ''\n",
    )?;
    write_workspace_file(
        test.cwd_path(),
        "lib/ansible/module_utils/basic.py",
        "class AnsibleModule:\n    pass\n",
    )?;
    write_workspace_file(
        test.cwd_path(),
        "lib/ansible/executor/module_common.py",
        "module_common = object()\n",
    )?;

    test.submit_turn("Update lib/ansible/modules/ping.py and keep validate-modules green.")
        .await?;

    let first_developer = request_log.requests()[0]
        .message_input_texts("developer")
        .join("\n");
    let first_user = request_log.requests()[0]
        .message_input_texts("user")
        .join("\n");
    assert!(
        first_developer
            .contains("Primary archetype route `module_module_utils` with confidence `high`")
    );
    assert!(first_developer.contains("ansible-test sanity --test validate-modules"));
    assert!(first_user.contains("# Module And Module Utils Workflow"));

    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn connection_transport_turn_injects_expected_context() -> Result<()> {
    skip_if_no_network!(Ok(()));

    let server = start_mock_server().await;
    let request_log = mount_sse_sequence(&server, completion_sequence()).await;
    let test = test_codex().with_model("gpt-5.1").build(&server).await?;

    init_git_repo(test.cwd_path(), "devel")?;
    write_executable(
        test.cwd_path(),
        "bin/ansible-connection",
        "#!/usr/bin/env python\nprint('ok')\n",
    )?;
    write_workspace_file(
        test.cwd_path(),
        "lib/ansible/plugins/connection/persistent.py",
        "class ConnectionProcess:\n    pass\n",
    )?;
    write_workspace_file(
        test.cwd_path(),
        "lib/ansible/playbook/play_context.py",
        "class PlayContext:\n    pass\n",
    )?;
    write_workspace_file(
        test.cwd_path(),
        "lib/ansible/plugins/connection/ssh.py",
        "class ConnectionBase:\n    pass\n",
    )?;

    test.submit_turn(
        "Adjust lib/ansible/plugins/connection/ssh.py to preserve unreachable handling and persistent socket behavior.",
    )
    .await?;

    let first_developer = request_log.requests()[0]
        .message_input_texts("developer")
        .join("\n");
    let first_user = request_log.requests()[0]
        .message_input_texts("user")
        .join("\n");
    assert!(
        first_developer
            .contains("Primary archetype route `connection_transport` with confidence `high`")
    );
    assert!(first_developer.contains("ansible-connection --help"));
    assert!(first_developer.contains("lib/ansible/plugins/connection/persistent.py"));
    assert!(first_user.contains("# Connection And Transport Workflow"));

    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cli_turn_injects_expected_context() -> Result<()> {
    skip_if_no_network!(Ok(()));

    let server = start_mock_server().await;
    let request_log = mount_sse_sequence(&server, completion_sequence()).await;
    let test = test_codex().with_model("gpt-5.1").build(&server).await?;

    init_git_repo(test.cwd_path(), "devel")?;
    write_workspace_file(
        test.cwd_path(),
        "lib/ansible/cli/__init__.py",
        "class CLI:\n    pass\n",
    )?;

    test.submit_turn("Change lib/ansible/cli/__init__.py and update the manpage output.")
        .await?;

    let first_developer = request_log.requests()[0]
        .message_input_texts("developer")
        .join("\n");
    let first_user = request_log.requests()[0]
        .message_input_texts("user")
        .join("\n");
    assert!(first_developer.contains("Primary archetype route `cli` with confidence `high`"));
    assert!(first_developer.contains("make manpages"));
    assert!(first_user.contains("# CLI Workflow"));

    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn docs_changelog_turn_injects_expected_context() -> Result<()> {
    skip_if_no_network!(Ok(()));

    let server = start_mock_server().await;
    let request_log = mount_sse_sequence(&server, completion_sequence()).await;
    let test = test_codex().with_model("gpt-5.1").build(&server).await?;

    init_git_repo(test.cwd_path(), "stable-2.17")?;
    write_workspace_file(
        test.cwd_path(),
        "changelogs/config.yaml",
        "# Changelog configuration\n",
    )?;
    write_workspace_file(
        test.cwd_path(),
        "packaging/release/changelogs/changelog.py",
        "#!/usr/bin/env python\n",
    )?;
    write_workspace_file(
        test.cwd_path(),
        "packaging/release/versionhelper/version_helper.py",
        "#!/usr/bin/env python\n",
    )?;

    test.submit_turn(
        "Update changelogs/config.yaml for this stable branch fix and keep docs-build plus changelog generation green.",
    )
    .await?;

    let first_developer = request_log.requests()[0]
        .message_input_texts("developer")
        .join("\n");
    let first_user = request_log.requests()[0]
        .message_input_texts("user")
        .join("\n");
    assert!(
        first_developer.contains("Primary archetype route `docs_changelog` with confidence `high`")
    );
    assert!(first_developer.contains("ansible-test sanity --test docs-build"));
    assert!(first_developer.contains("packaging/release/changelogs/changelog.py generate"));
    assert!(first_developer.contains("Branch policy: `stable-2.17` resolved to `stable`"));
    assert!(first_user.contains("# Docs And Changelog Workflow"));

    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn unrelated_turn_does_not_inject_domain_pack() -> Result<()> {
    skip_if_no_network!(Ok(()));

    let server = start_mock_server().await;
    let request_log = mount_sse_sequence(
        &server,
        vec![sse(vec![
            ev_response_created("resp-1"),
            ev_assistant_message("msg-1", "plain answer"),
            ev_completed("resp-1"),
        ])],
    )
    .await;
    let test = test_codex().with_model("gpt-5.1").build(&server).await?;

    init_git_repo(test.cwd_path(), "devel")?;
    write_workspace_file(test.cwd_path(), "src/main.rs", "fn main() {}\n")?;

    test.submit_turn("Refactor src/main.rs to print hello.")
        .await?;

    let developer = request_log.requests()[0]
        .message_input_texts("developer")
        .join("\n");
    assert!(!developer.contains("Bundled Ansible domain pack `ansible`"));

    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn drifted_anchor_is_called_out_in_context() -> Result<()> {
    skip_if_no_network!(Ok(()));

    let server = start_mock_server().await;
    let request_log = mount_sse_sequence(&server, completion_sequence()).await;
    let test = test_codex().with_model("gpt-5.1").build(&server).await?;

    init_git_repo(test.cwd_path(), "devel")?;
    write_workspace_file(
        test.cwd_path(),
        "lib/ansible/plugins/inventory/demo.py",
        "class DemoInventoryPlugin:\n    pass\n",
    )?;
    write_workspace_file(
        test.cwd_path(),
        "lib/ansible/inventory/manager.py",
        "class NotInventoryManager:\n    pass\n",
    )?;
    write_workspace_file(
        test.cwd_path(),
        "lib/ansible/plugins/inventory/__init__.py",
        "class BaseInventoryPlugin:\n    pass\n",
    )?;

    test.submit_turn("Update lib/ansible/plugins/inventory/demo.py to fix list output.")
        .await?;

    let developer = request_log.requests()[0]
        .message_input_texts("developer")
        .join("\n");
    assert!(developer.contains("drifted; search the live repo before trusting line numbers"));

    Ok(())
}
