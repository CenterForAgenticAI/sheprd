//! Reusable stopped images and one-command, disposable agent workspaces.
use super::*;
use std::path::Path;

pub(super) fn list(
    client: &mut Client,
    opts: &Options,
    templates: bool,
) -> Result<ExitCode, String> {
    if !opts.positional.is_empty() {
        return Err("listing sandboxes or templates takes no name".into());
    }
    if templates {
        let mut images = client.list_images().map_err(|e| e.to_string())?;
        images.retain(|image| image.sandbox);
        if opts.json {
            println!("{}", serde_json::json!({"templates": images}));
        } else {
            for image in images {
                println!("{}", image.name);
            }
        }
    } else {
        let mut machines = client.list_machines().map_err(|e| e.to_string())?;
        machines.retain(|machine| machine.sandbox);
        if opts.json {
            println!("{}", serde_json::json!({"machines": machines}));
        } else {
            for machine in machines {
                println!("{}\t{:?}", machine.name, machine.state);
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}

pub(super) fn save(client: &mut Client, opts: &Options) -> Result<ExitCode, String> {
    let [name, template] = opts.positional.as_slice() else {
        return Err("usage: sandbox template STOPPED_NAME TEMPLATE".into());
    };
    eprintln!("Saving {name} as {template}…");
    let image = driving(client, name, |client, lease| {
        client.snapshot(lease, template)
    })?;
    if opts.json {
        println!("{}", serde_json::json!({"template": image}));
    } else {
        println!("Saved template {}", image.name);
    }
    Ok(ExitCode::SUCCESS)
}

fn require_template(client: &mut Client, template: &str) -> Result<(), String> {
    let images = client.list_images().map_err(|e| e.to_string())?;
    if images.iter().any(|i| i.name == template && i.sandbox) {
        Ok(())
    } else {
        Err(format!("no sandbox template called {template}"))
    }
}

pub(super) fn clone_named(client: &mut Client, opts: &Options) -> Result<ExitCode, String> {
    let [template, name] = opts.positional.as_slice() else {
        return Err("usage: sandbox clone TEMPLATE NEW_NAME".into());
    };
    require_template(client, template)?;
    eprintln!("Cloning {template}…");
    let owner = person()?;
    // Keep the new disk only after checking its actual type under the lease.
    // An image can be replaced between listing and cloning.
    let request = Request::CreateMachine {
        owner: owner.clone(),
        image: template.clone(),
        name: name.clone(),
        disposable: true,
        ttl_seconds: None,
    };
    let Reply::Claimed { lease } = client.call(&request).map_err(|e| e.to_string())? else {
        return Err("unexpected reply to create_machine".into());
    };
    with_sandbox(client, &lease, |client, _| {
        let kept = client
            .call(&Request::KeepMachine {
                owner,
                machine: lease.machine.clone(),
            })
            .map_err(|e| e.to_string())?;
        match kept {
            Reply::Machine { machine } if machine.sandbox && !machine.disposable => Ok(()),
            _ => Err("broker did not confirm a permanent sandbox".into()),
        }
    })?;
    if opts.json {
        println!("{}", serde_json::json!({"machine": lease.machine}));
    } else {
        println!("Made sandbox {}", lease.machine);
    }
    Ok(ExitCode::SUCCESS)
}

pub(super) fn task(
    client: &mut Client,
    opts: &Options,
    command: &[String],
) -> Result<ExitCode, String> {
    let (template, repo) = match opts.positional.as_slice() {
        [template] => (template, None),
        [template, dir] => (template, Some(Path::new(dir))),
        _ => return Err("usage: sandbox task TEMPLATE [REPO] -- COMMAND [ARG...]".into()),
    };
    if command.is_empty() {
        return Err("sandbox task needs -- COMMAND [ARG...]".into());
    }
    require_template(client, template)?;
    let tree = repo.map(workspace::pack).transpose()?;
    let owner = Owner::new("broker-cli-task", "Sandbox task", OwnerKind::Automation)
        .map_err(|e| e.to_string())?
        .with_context(repo.and_then(sheprd_machine_broker_client::workspace::context_of));
    let target = ClaimTarget::Image {
        image: template.clone(),
        name_prefix: None,
    };
    eprintln!("Preparing a disposable clone of {template}…");
    let lease = client
        .claim(target, owner, LeasePolicy::disposable(120))
        .map_err(|e| e.to_string())?;
    let (done, patch) = with_sandbox(client, &lease, |client, id| {
        client.start(id).map_err(|e| e.to_string())?;
        let cwd = if let Some(tree) = tree {
            workspace::import(client, id, tree).map_err(|e| e.to_string())?;
            Some(workspace::GUEST_DIR.to_owned())
        } else {
            None
        };
        eprintln!("Running in {}…", lease.machine);
        let done = client
            .agent_exec(id, command.to_vec(), cwd, MAX_EXEC_TIMEOUT_MS)
            .map_err(|e| e.to_string())?;
        // Preserve changes even on a non-zero command exit.
        let patch = if let Some(dir) = repo {
            eprintln!("Collecting changes…");
            Some(workspace::diff(client, id, dir).map_err(|e| e.to_string())?)
        } else {
            None
        };
        Ok((done, patch))
    })?;
    if opts.json {
        println!("{}", serde_json::json!({"result": done, "patch": patch}));
    } else if let Some(patch) = patch {
        // Keep stdout a clean patch stream, even when the guest prints output.
        stderr()
            .write_all(done.stdout.as_bytes())
            .and_then(|()| stderr().write_all(done.stderr.as_bytes()))
            .and_then(|()| stdout().write_all(patch.as_bytes()))
            .map_err(|e| e.to_string())?;
        if done.truncated {
            eprintln!("sheprd-machine-broker: only the end of the output was kept");
        }
    } else {
        return write_output(&done);
    }
    Ok(command_status(&done))
}
