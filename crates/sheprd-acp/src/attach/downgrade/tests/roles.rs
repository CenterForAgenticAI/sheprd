use super::*;

#[test]
fn revision_twenty_keeps_sleep_changes_but_cannot_see_roles() {
    let epoch = Cursor::new_epoch();
    let mut older = Downgrade::new(20, false, false, false);
    let mut initial = snapshot(2, epoch);
    let ServerMessage::Snapshot { transcript, .. } = &mut initial else {
        unreachable!()
    };
    transcript.roles = Some(Default::default());
    assert_eq!(older.message(initial.clone()), Some(snapshot(2, epoch)));

    let sleep = change(Change::Asleep { on: true }, 1, epoch);
    assert_eq!(older.message(sleep.clone()), Some(sleep));
    let role = change(
        Change::Roles {
            roles: Default::default(),
        },
        2,
        epoch,
    );
    assert_eq!(
        older.message(role.clone()),
        Some(change(Change::Clients { count: 2 }, 2, epoch))
    );

    let mut current = Downgrade::new(21, false, false, false);
    assert_eq!(current.message(initial.clone()), Some(initial));
    assert_eq!(current.message(role.clone()), Some(role));
}
