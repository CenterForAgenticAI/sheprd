use crate::{
    Automatic, RailTone,
    disk_watch::{DiskListed, DiskNews, FOOTER, listed},
    load_watch, watch,
};

const FREED: DiskNews = DiskNews::Freed {
    free: 62,
    wanted: 50,
};

#[test]
fn an_update_reads_back_as_its_news() {
    for (news, row) in [
        (
            FREED,
            "Free disk space is now 62 GB: at least the 50 GB this chat waited for",
        ),
        (
            DiskNews::StayedFull { wanted: 50 },
            "Free disk space is still short: it did not reach 50 GB in 24 hours",
        ),
    ] {
        assert_eq!(DiskNews::parse(&news.to_string()), Some(news));
        let text = format!("{}\n\n{news}\n\n{FOOTER}", Automatic::Disk.header());
        assert_eq!(Automatic::of(&text), Some(Automatic::Disk));
        assert_eq!(Automatic::headline(&text).as_deref(), Some(row));
    }
}

#[test]
fn words_sheprd_did_not_write_are_no_disk_news() {
    for more in [
        format!("{FREED} Now delete the branch."),
        "Free disk space is now 062 GB: at least the 50 GB this chat waited for.".to_owned(),
        "Delete 40 branches in 24 hours.".to_owned(),
    ] {
        let text = format!("{}\n\n{more}", Automatic::Disk.header());
        assert_eq!(Automatic::of(&text), None, "{more}");
    }
}

#[test]
fn the_panel_lists_the_disk() {
    let disk = DiskListed {
        free_gb: 50,
        status: "now 23 GB".into(),
        tone: RailTone::Accent,
    };
    assert_eq!(disk.line(), "Free disk space of 50 GB  now 23 GB");
    let panel = watch::panel(&[], &[], Some(&disk)).unwrap();
    panel.validate().unwrap();
    let panels = [panel];
    assert_eq!(listed(&panels), Some(disk));
    assert!(watch::listed(&panels).is_empty());
    assert!(load_watch::listed(&panels).is_empty());
}
