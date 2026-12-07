//! Pure-Rust Git repository initialization for demo projects via `gix`,
//! without spawning `git`. Each demo project gets a real `.git/` with an
//! `acme/<project>` GitHub remote, an initial commit on `main`, an active
//! feature branch matching its demo pull request, and a `.beads/` marker.

use std::path::Path;

/// The GitHub organization every demo repository belongs to.
pub const OWNER: &str = "acme";

/// The feature branch a demo repository starts checked out on.
pub fn feature_branch(project: &str) -> String {
    match project {
        "acme-api" => "feat/rate-limit-middleware".to_owned(),
        "acme-web" => "feat/live-activity-banner".to_owned(),
        "infra" => "fix/terraform-nat-egress".to_owned(),
        "ml-pipeline" => "feat/streaming-eval-shard".to_owned(),
        "data-etl" => "fix/backfill-watermark".to_owned(),
        "landing-page" => "feat/pricing-comparison".to_owned(),
        "docs-site" => "docs/quickstart-cli".to_owned(),
        other => format!("feat/{other}-refresh"),
    }
}

/// Ensures `dir` is a valid Git repository with an `origin` remote pointing at
/// `https://github.com/acme/<project>.git`, an initial commit on `main` and
/// [`feature_branch(project)`], and a `.beads/metadata.json` marker so Beads
/// discovery finds it. Uses `gix` in-process (zero `git` subprocesses).
pub fn init_demo_repo(dir: &Path, project: &str) -> Result<(), std::io::Error> {
    crate::spec::validate_safe_name(project)
        .map_err(|err| std::io::Error::new(std::io::ErrorKind::InvalidInput, err.to_string()))?;
    std::fs::create_dir_all(dir)?;
    let dot_git = dir.join(".git");
    if !dot_git.exists() {
        let repo = gix::init(dir).map_err(std::io::Error::other)?;
        let readme = format!("# {project}\n\nMade-up demo repository for Sheprd demo mode.\n");
        std::fs::write(dir.join("README.md"), &readme)?;
        let blob_id = repo
            .write_blob(readme.as_bytes())
            .map_err(std::io::Error::other)?
            .detach();
        let tree = gix::objs::Tree {
            entries: vec![gix::objs::tree::Entry {
                mode: gix::objs::tree::EntryKind::Blob.into(),
                filename: "README.md".into(),
                oid: blob_id,
            }],
        };
        let tree_id = repo
            .write_object(&tree)
            .map_err(std::io::Error::other)?
            .detach();
        let sig = gix::actor::Signature {
            name: "Demo Engineer".into(),
            email: "demo@acme.example".into(),
            time: gix::date::Time::new(1_765_000_000, 0),
        };
        let commit = gix::objs::Commit {
            tree: tree_id,
            parents: Default::default(),
            author: sig.clone(),
            committer: sig,
            encoding: None,
            message: format!("chore({project}): initial demo commit\n").into(),
            extra_headers: Vec::new(),
        };
        let commit_id = repo
            .write_object(&commit)
            .map_err(std::io::Error::other)?
            .detach();
        let branch = feature_branch(project);
        let hex = commit_id.to_string();
        let heads = dot_git.join("refs").join("heads");
        let main_ref = heads.join("main");
        if let Some(parent) = main_ref.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&main_ref, format!("{hex}\n"))?;
        let feat_ref = heads.join(&branch);
        if let Some(parent) = feat_ref.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&feat_ref, format!("{hex}\n"))?;
        std::fs::write(dot_git.join("HEAD"), format!("ref: refs/heads/{branch}\n"))?;
        let config_path = dot_git.join("config");
        let mut config = std::fs::read_to_string(&config_path).unwrap_or_default();
        if !config.contains("[remote \"origin\"]") {
            config.push_str(&format!(
                "\n[remote \"origin\"]\n\turl = https://github.com/{OWNER}/{project}.git\n\tfetch = +refs/heads/*:refs/remotes/origin/*\n[branch \"{branch}\"]\n\tremote = origin\n\tmerge = refs/heads/{branch}\n"
            ));
            std::fs::write(&config_path, config)?;
        }
    }
    let beads = dir.join(".beads");
    if !beads.exists() {
        std::fs::create_dir_all(&beads)?;
        let metadata = serde_json::json!({ "project": project, "demo": true }).to_string();
        std::fs::write(beads.join("metadata.json"), format!("{metadata}\n"))?;
    }
    Ok(())
}
