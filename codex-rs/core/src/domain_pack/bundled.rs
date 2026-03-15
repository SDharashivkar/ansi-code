use std::collections::BTreeMap;

use anyhow::Context;
use anyhow::Result;
use once_cell::sync::Lazy;

use crate::domain_pack::model::AnchorsFile;
use crate::domain_pack::model::ArchetypesFile;
use crate::domain_pack::model::BranchPolicyFile;
use crate::domain_pack::model::BundledSkill;
use crate::domain_pack::model::CollateralFile;
use crate::domain_pack::model::DomainPack;
use crate::domain_pack::model::EnvironmentFile;
use crate::domain_pack::model::ManifestFile;
use crate::domain_pack::model::RunbooksFile;
use crate::domain_pack::model::ValidatorsFile;

static BUNDLED_ANSIBLE_PACK: Lazy<DomainPack> = Lazy::new(|| {
    load_bundled_ansible_pack()
        .unwrap_or_else(|err| panic!("bundled Ansible domain pack should deserialize: {err}"))
});

pub(crate) fn bundled_ansible_pack() -> &'static DomainPack {
    &BUNDLED_ANSIBLE_PACK
}

fn load_bundled_ansible_pack() -> Result<DomainPack> {
    let manifest: ManifestFile =
        serde_yaml::from_str(include_str!("../../domain_packs/ansible/manifest.yml"))
            .context("parse bundled Ansible manifest")?;
    let archetypes: ArchetypesFile =
        serde_yaml::from_str(include_str!("../../domain_packs/ansible/archetypes.yml"))
            .context("parse bundled Ansible archetypes")?;
    let anchors: AnchorsFile =
        serde_json::from_str(include_str!("../../domain_packs/ansible/anchors.json"))
            .context("parse bundled Ansible anchors")?;
    let validators: ValidatorsFile =
        serde_yaml::from_str(include_str!("../../domain_packs/ansible/validators.yml"))
            .context("parse bundled Ansible validators")?;
    let collateral: CollateralFile =
        serde_yaml::from_str(include_str!("../../domain_packs/ansible/collateral.yml"))
            .context("parse bundled Ansible collateral")?;
    let runbooks: RunbooksFile =
        serde_yaml::from_str(include_str!("../../domain_packs/ansible/runbooks.yml"))
            .context("parse bundled Ansible runbooks")?;
    let branch_policy: BranchPolicyFile =
        serde_yaml::from_str(include_str!("../../domain_packs/ansible/branch_policy.yml"))
            .context("parse bundled Ansible branch policy")?;
    let environment: EnvironmentFile =
        serde_yaml::from_str(include_str!("../../domain_packs/ansible/environment.yml"))
            .context("parse bundled Ansible environment capabilities")?;

    let skills = BTreeMap::from([
        (
            "inventory".to_string(),
            bundled_skill(
                "inventory",
                include_str!("../../domain_packs/ansible/skills/inventory.md"),
            ),
        ),
        (
            "executor_strategy".to_string(),
            bundled_skill(
                "executor_strategy",
                include_str!("../../domain_packs/ansible/skills/executor_strategy.md"),
            ),
        ),
        (
            "module_module_utils".to_string(),
            bundled_skill(
                "module_module_utils",
                include_str!("../../domain_packs/ansible/skills/module_module_utils.md"),
            ),
        ),
        (
            "config".to_string(),
            bundled_skill(
                "config",
                include_str!("../../domain_packs/ansible/skills/config.md"),
            ),
        ),
        (
            "vars_templating".to_string(),
            bundled_skill(
                "vars_templating",
                include_str!("../../domain_packs/ansible/skills/vars_templating.md"),
            ),
        ),
        (
            "connection_transport".to_string(),
            bundled_skill(
                "connection_transport",
                include_str!("../../domain_packs/ansible/skills/connection_transport.md"),
            ),
        ),
        (
            "cli".to_string(),
            bundled_skill(
                "cli",
                include_str!("../../domain_packs/ansible/skills/cli.md"),
            ),
        ),
        (
            "docs_changelog".to_string(),
            bundled_skill(
                "docs_changelog",
                include_str!("../../domain_packs/ansible/skills/docs_changelog.md"),
            ),
        ),
    ]);

    Ok(DomainPack {
        manifest,
        archetypes: archetypes.archetypes,
        anchors: anchors.anchors,
        validators: validators.validators,
        collateral: collateral.collateral,
        runbooks: runbooks.runbooks,
        branch_policy: branch_policy.profiles,
        capabilities: environment.capabilities,
        skills,
    })
}

fn bundled_skill(_id: &str, contents: &str) -> BundledSkill {
    BundledSkill {
        contents: contents.to_string(),
    }
}
