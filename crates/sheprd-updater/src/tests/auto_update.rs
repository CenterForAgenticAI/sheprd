use super::*;

fn wired(auto_update: bool) -> (Updater, Receiver<Command>) {
    let (sender, receiver) = mpsc::sync_channel(2);
    let mut updater = Updater::default();
    updater.commands = Some(sender);
    updater.state = State::Idle;
    updater.set_auto_update(auto_update);
    (updater, receiver)
}

#[test]
fn auto_update_downloads_and_installs_standalone_releases() -> anyhow::Result<()> {
    let (mut updater, receiver) = wired(true);
    updater.check();
    let check = receiver.try_recv().context("receive check")?;
    assert!(matches!(
        check.operation,
        Operation::Check(UpdateChannel::Stable)
    ));

    publish(
        &updater.mailbox,
        check.generation,
        State::Available {
            version: "20261202.1".into(),
            notes: String::new(),
        },
        None,
    );
    assert!(updater.poll());
    assert!(matches!(updater.state, State::Downloading { .. }));
    assert_eq!(updater.latest_version(), Some("20261202.1"));
    let download = receiver.try_recv().context("receive download")?;
    assert!(matches!(download.operation, Operation::Download));

    publish(
        &updater.mailbox,
        download.generation,
        State::Ready {
            version: "20261202.1".into(),
        },
        None,
    );
    assert!(updater.poll());
    assert!(matches!(updater.state, State::Upgrading { .. }));
    let install = receiver.try_recv().context("receive install")?;
    assert!(matches!(install.operation, Operation::Install));
    Ok(())
}

#[test]
fn auto_update_upgrades_and_restarts_homebrew_releases() -> anyhow::Result<()> {
    let (mut updater, receiver) = wired(true);
    updater.check();
    let check = receiver.try_recv().context("receive check")?;

    publish(
        &updater.mailbox,
        check.generation,
        State::Homebrew {
            version: "20261202.1".into(),
            notes: String::new(),
        },
        None,
    );
    assert!(updater.poll());
    assert!(matches!(updater.state, State::Upgrading { .. }));
    let upgrade = receiver.try_recv().context("receive upgrade")?;
    assert!(matches!(upgrade.operation, Operation::Upgrade));

    publish(
        &updater.mailbox,
        upgrade.generation,
        State::Restart {
            version: "20261202.1".into(),
        },
        None,
    );
    assert!(updater.poll());
    assert_eq!(updater.state, State::Restarting);
    let restart = receiver.try_recv().context("receive restart")?;
    assert!(matches!(restart.operation, Operation::Restart));

    publish_relaunch(
        &updater.mailbox,
        restart.generation,
        State::Restarting,
        None,
        true,
    );
    assert!(updater.poll());
    assert!(receiver.try_recv().is_err());
    assert!(updater.commit_restart()?);
    Ok(())
}

#[test]
fn auto_update_off_leaves_offers_waiting_until_turned_on() -> anyhow::Result<()> {
    let (mut updater, receiver) = wired(false);
    updater.state = State::Available {
        version: "20261202.1".into(),
        notes: String::new(),
    };
    assert!(!updater.poll());
    assert!(receiver.try_recv().is_err());

    updater.set_auto_update(true);
    assert!(updater.poll());
    assert!(matches!(updater.state, State::Downloading { .. }));
    assert!(matches!(
        receiver.try_recv().context("receive download")?.operation,
        Operation::Download
    ));
    Ok(())
}

#[test]
fn auto_update_does_not_retry_failures_or_user_cancellation() -> anyhow::Result<()> {
    let (mut updater, receiver) = wired(true);
    updater.check();
    let check = receiver.try_recv().context("receive check")?;

    publish(
        &updater.mailbox,
        check.generation,
        State::Error(Error::HttpStatus(503).into()),
        None,
    );
    assert!(updater.poll());
    assert!(matches!(updater.state, State::Error(_)));
    assert!(receiver.try_recv().is_err());

    // Cancelling an in-flight download returns to Idle and stays there until the next check.
    updater.state = State::Downloading {
        received: 10,
        total: 100,
    };
    updater.cancel();
    let cancel = receiver.try_recv().context("receive cancel")?;
    assert!(matches!(cancel.operation, Operation::Cancel));
    publish(&updater.mailbox, cancel.generation, State::Idle, None);
    assert!(updater.poll());
    assert_eq!(updater.state, State::Idle);
    assert!(receiver.try_recv().is_err());
    Ok(())
}

#[test]
fn auto_update_never_installs_an_offer_from_a_channel_the_user_left() -> anyhow::Result<()> {
    let (mut updater, receiver) = wired(true);
    updater.set_channel(UpdateChannel::Beta);
    updater.check();
    let check = receiver.try_recv().context("receive beta check")?;
    updater.state = State::Downloading {
        received: 1,
        total: 2,
    };
    updater.set_channel(UpdateChannel::Stable);

    // The beta download finishes after switching back to stable: do not install it.
    publish(
        &updater.mailbox,
        check.generation,
        State::Ready {
            version: "20261202.1".into(),
        },
        None,
    );
    assert!(updater.poll());
    assert!(matches!(updater.state, State::Ready { .. }));
    assert!(receiver.try_recv().is_err());

    // The next poll rechecks on stable instead of installing the stale beta.
    assert!(updater.poll());
    assert_eq!(updater.state, State::Checking);
    assert!(matches!(
        receiver
            .try_recv()
            .context("receive stable check")?
            .operation,
        Operation::Check(UpdateChannel::Stable)
    ));
    Ok(())
}

#[test]
fn disabled_updater_ignores_auto_update() {
    let mut updater = Updater::default();
    updater.set_auto_update(true);
    assert!(!updater.poll());
    assert_eq!(updater.state, State::Disabled(Disabled::LocalBuild));
}
