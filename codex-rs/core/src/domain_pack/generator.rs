use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::process::Command;

use anyhow::Context;
use anyhow::Result;
use chrono::SecondsFormat;
use chrono::Utc;
use sha2::Digest;
use sha2::Sha256;

use crate::domain_pack::bundled::bundled_ansible_pack;
use crate::domain_pack::model::AnchorSpec;
use crate::domain_pack::model::AnchorsFile;
use crate::domain_pack::model::ArchetypesFile;
use crate::domain_pack::model::BranchPolicyFile;
use crate::domain_pack::model::CollateralFile;
use crate::domain_pack::model::EnvironmentFile;
use crate::domain_pack::model::RunbooksFile;
use crate::domain_pack::model::ValidatorsFile;

pub fn write_ansible_domain_pack(
    repo_root: &Path,
    out_dir: &Path,
    source_revision: Option<&str>,
    generated_at: Option<&str>,
) -> Result<()> {
    let pack = bundled_ansible_pack();
    fs::create_dir_all(out_dir.join("skills")).context("create skills output directory")?;

    let mut manifest = pack.manifest.clone();
    manifest.source_revision = source_revision
        .map(str::to_string)
        .unwrap_or_else(|| detect_source_revision(repo_root));
    manifest.generated_at = generated_at
        .map(str::to_string)
        .unwrap_or_else(|| Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true));

    write_yaml(
        &out_dir.join("manifest.yml"),
        &manifest,
        "serialize manifest",
    )?;
    write_yaml(
        &out_dir.join("archetypes.yml"),
        &ArchetypesFile {
            archetypes: pack.archetypes.clone(),
        },
        "serialize archetypes",
    )?;
    write_json(
        &out_dir.join("anchors.json"),
        &AnchorsFile {
            anchors: refresh_anchors(repo_root),
        },
        "serialize anchors",
    )?;
    write_yaml(
        &out_dir.join("validators.yml"),
        &ValidatorsFile {
            validators: pack.validators.clone(),
        },
        "serialize validators",
    )?;
    write_yaml(
        &out_dir.join("collateral.yml"),
        &CollateralFile {
            collateral: pack.collateral.clone(),
        },
        "serialize collateral",
    )?;
    write_yaml(
        &out_dir.join("runbooks.yml"),
        &RunbooksFile {
            runbooks: pack.runbooks.clone(),
        },
        "serialize runbooks",
    )?;
    write_yaml(
        &out_dir.join("branch_policy.yml"),
        &BranchPolicyFile {
            profiles: pack.branch_policy.clone(),
        },
        "serialize branch policy",
    )?;
    write_yaml(
        &out_dir.join("environment.yml"),
        &EnvironmentFile {
            capabilities: pack.capabilities.clone(),
        },
        "serialize environment",
    )?;

    for (skill_id, skill) in &pack.skills {
        fs::write(
            out_dir.join("skills").join(format!("{skill_id}.md")),
            &skill.contents,
        )
        .with_context(|| format!("write skill {skill_id}"))?;
    }

    Ok(())
}

fn refresh_anchors(repo_root: &Path) -> BTreeMap<String, AnchorSpec> {
    bundled_ansible_pack()
        .anchors
        .iter()
        .map(|(anchor_id, anchor)| (anchor_id.clone(), refresh_anchor(repo_root, anchor)))
        .collect()
}

fn refresh_anchor(repo_root: &Path, anchor: &AnchorSpec) -> AnchorSpec {
    let path = repo_root.join(&anchor.path);
    let Ok(contents) = fs::read_to_string(&path) else {
        return AnchorSpec {
            path: anchor.path.clone(),
            symbol: anchor.symbol.clone(),
            line: None,
            content_hash: None,
        };
    };

    let refreshed = anchor
        .symbol
        .as_deref()
        .and_then(|symbol| {
            contents.lines().enumerate().find_map(|(index, line)| {
                line.contains(symbol)
                    .then(|| (index + 1, sha256_hex(line.trim())))
            })
        })
        .or_else(|| {
            anchor.line.and_then(|line_number| {
                contents
                    .lines()
                    .nth(line_number.saturating_sub(1))
                    .map(|line| (line_number, sha256_hex(line.trim())))
            })
        });

    let (line, content_hash) = match refreshed {
        Some((line, content_hash)) => (Some(line), Some(content_hash)),
        None => (None, None),
    };
    AnchorSpec {
        path: anchor.path.clone(),
        symbol: anchor.symbol.clone(),
        line,
        content_hash,
    }
}

fn detect_source_revision(repo_root: &Path) -> String {
    let output = Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(repo_root)
        .output();
    let Ok(output) = output else {
        return "unknown".to_string();
    };
    if !output.status.success() {
        return "unknown".to_string();
    }
    String::from_utf8(output.stdout)
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "unknown".to_string())
}

fn write_yaml(path: &Path, value: &impl serde::Serialize, context: &str) -> Result<()> {
    let rendered = serde_yaml::to_string(value).with_context(|| context.to_string())?;
    fs::write(path, rendered).with_context(|| format!("write {}", path.display()))
}

fn write_json(path: &Path, value: &impl serde::Serialize, context: &str) -> Result<()> {
    let rendered = serde_json::to_string_pretty(value).with_context(|| context.to_string())?;
    fs::write(path, format!("{rendered}\n")).with_context(|| format!("write {}", path.display()))
}

fn sha256_hex(text: &str) -> String {
    let mut digest = Sha256::new();
    digest.update(text.as_bytes());
    format!("{:x}", digest.finalize())
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::TempDir;

    use super::write_ansible_domain_pack;

    #[test]
    fn writer_refreshes_manifest_and_anchor_hashes() {
        let repo = TempDir::new().expect("repo tempdir");
        let out = TempDir::new().expect("out tempdir");
        fs::create_dir_all(repo.path().join("lib/ansible/inventory"))
            .expect("create inventory tree");
        fs::write(
            repo.path().join("lib/ansible/inventory/manager.py"),
            "class InventoryManager:\n    pass\n",
        )
        .expect("write inventory manager");

        write_ansible_domain_pack(
            repo.path(),
            out.path(),
            Some("test-revision"),
            Some("2026-03-15T00:00:00Z"),
        )
        .expect("write pack");

        let manifest = fs::read_to_string(out.path().join("manifest.yml")).expect("read manifest");
        assert!(manifest.contains("source_revision: test-revision"));
        assert!(manifest.contains("generated_at: 2026-03-15T00:00:00Z"));

        let anchors = fs::read_to_string(out.path().join("anchors.json")).expect("read anchors");
        assert!(anchors.contains("\"inventory_manager\""));
        assert!(anchors.contains("\"line\": 1"));
    }

    #[test]
    fn writer_emits_skill_files() {
        let repo = TempDir::new().expect("repo tempdir");
        let out = TempDir::new().expect("out tempdir");

        write_ansible_domain_pack(repo.path(), out.path(), Some("rev"), Some("ts"))
            .expect("write pack");

        let skill = fs::read_to_string(out.path().join("skills/inventory.md"))
            .expect("read inventory skill");
        assert!(skill.contains("# Inventory Workflow"));

        let vars_skill = fs::read_to_string(out.path().join("skills/vars_templating.md"))
            .expect("read vars skill");
        assert!(vars_skill.contains("# Vars And Templating Workflow"));
    }
}
