"""Select a compiler cache from a successful, trusted ancestor release."""

import hashlib
import json
import os
from pathlib import Path
import re
import subprocess

REPO = "sheprd-labs/sheprd"
WORKFLOW = ".github/workflows/release.yml"
SHA = re.compile("[0-9a-f]{40}")


def api(path):
    result = subprocess.run(["gh", "api", f"repos/{REPO}/{path}"], check=True,
                            capture_output=True, timeout=15)
    return json.loads(result.stdout)


def trusted(run):
    return (
        run.get("path") == WORKFLOW
        and run.get("event") == "push"
        and run.get("head_branch") == "main"
        and run.get("status") == "completed"
        and run.get("conclusion") == "success"
        and run.get("run_attempt") == 1
        and run.get("repository", {}).get("full_name") == REPO
        and run.get("head_repository", {}).get("full_name") == REPO
        and run.get("actor", {}).get("login") == "penso"
        and run.get("triggering_actor", {}).get("login") == "penso"
        and SHA.fullmatch(run.get("head_sha", "")) is not None
        and type(run.get("id")) is int and run["id"] > 0
    )


def artifact_id(artifacts, name, run):
    matches = [entry for entry in artifacts if entry.get("name") == name]
    if len(matches) != 1:
        return None
    artifact = matches[0]
    producer = artifact.get("workflow_run", {})
    if (producer.get("id") == run["id"] and producer.get("head_sha") == run["head_sha"]
            and artifact.get("expired") is False and type(artifact.get("id")) is int
            and artifact["id"] > 0 and 0 < artifact["size_in_bytes"] <= 3 * 1024**3
            and re.fullmatch("sha256:[0-9a-f]{64}", artifact.get("digest", ""))):
        return artifact["id"]
    return None


def cache_name(target, env, rustc, sccache):
    # sccache keys individual compiler inputs, including sources and externs.
    # Keep different native toolchains and hosted images apart as well.
    if not all(env.get(field) for field in ("ImageOS", "ImageVersion", "RUNNER_ARCH")):
        return None
    inputs = [target, env["ImageOS"], env["ImageVersion"], env["RUNNER_ARCH"], rustc, sccache,
              env.get("MACOSX_DEPLOYMENT_TARGET"), env.get("HERDR_UPDATE_PUBLIC_KEY"),
              env.get("HERDR_WINDOWS_SIGNER"), env.get("RUSTFLAGS")]
    key = hashlib.sha256(json.dumps(inputs).encode()).hexdigest()[:24]
    return f"release-sccache-v1-{target}-{key}"


def previous(name, sha):
    runs = api("actions/workflows/release.yml/runs?event=push&branch=main&status=success&per_page=5")
    for run in runs["workflow_runs"]:
        if not trusted(run):
            continue
        run_id = run["id"]
        artifacts = api(f"actions/runs/{run_id}/artifacts?per_page=100")
        selected = artifact_id(artifacts["artifacts"], name, run)
        if selected is None:
            continue
        comparison = api(f"compare/{run['head_sha']}...{sha}?per_page=1")
        if comparison["status"] in ("ahead", "identical"):
            return run_id, selected
    return None


def nix_cache_name(path):
    # The evaluated store path includes the target system and all build inputs.
    match = re.fullmatch(r"/nix/store/([0-9abcdfghijklmnpqrsvwxyz]{32})-sheprd-dependencies", path)
    if not match:
        raise ValueError("Invalid Nix dependency output")
    return f"release-nix-v1-{match[1]}"


def main():
    sha = os.environ["GITHUB_SHA"]
    if not SHA.fullmatch(sha):
        raise ValueError("Invalid release SHA")
    if "NIX_DEPS" in os.environ:
        name = nix_cache_name(os.environ["NIX_DEPS"])
    else:
        target = os.environ.get("HOST_TARGET") or os.environ["TARGET"]
        if not re.fullmatch("[a-z0-9_-]+", target):
            raise ValueError("Invalid release target")
        name = cache_name(target, os.environ, subprocess.check_output(["rustc", "-vV"], text=True),
                          subprocess.check_output(["sccache", "--version"], text=True))
    if not name:
        print("::warning::Unknown runner image. Skipping compiler cache transfers.")
        return
    with Path(os.environ["GITHUB_OUTPUT"]).open("a", encoding="utf-8") as output:
        print(f"name={name}", file=output)
    try:
        selected = previous(name, sha)
    except (OSError, subprocess.SubprocessError, ValueError, KeyError, TypeError, AttributeError):
        # No remote bytes have been downloaded yet. Use an empty cache.
        print("::warning::Cannot establish release cache provenance. Building cold.")
        return
    if selected:
        run_id, artifact = selected
        print(f"Restoring {name} from release run {run_id}")
        with Path(os.environ["GITHUB_OUTPUT"]).open("a", encoding="utf-8") as output:
            print(f"run={run_id}\nartifact={artifact}", file=output)
    else:
        print(f"No compatible trusted release cache for {name}. Building cold.")


if __name__ == "__main__":
    main()
