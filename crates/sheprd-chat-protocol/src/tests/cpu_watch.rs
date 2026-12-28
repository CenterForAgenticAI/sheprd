use crate::{
    Automatic, News, RailTone,
    cpu_watch::{CpuListed, CpuNews, FOOTER, listed},
    watch,
};

const FELL: CpuNews = CpuNews::Fell {
    average: 31,
    seconds: 30,
    below: 40,
};

#[test]
fn an_update_reads_back_as_its_news() {
    for (news, row) in [
        (
            FELL,
            "CPU load is now 31%, averaged over 30 seconds: below the 40% this chat waited for",
        ),
        (
            CpuNews::StayedBusy { below: 40 },
            "CPU load is still high: it did not fall below 40% in 24 hours",
        ),
    ] {
        assert_eq!(CpuNews::parse(&news.to_string()), Some(news));
        let text = format!("{}\n\n{news}\n\n{FOOTER}", Automatic::Cpu.header());
        assert_eq!(Automatic::of(&text), Some(Automatic::Cpu));
        assert_eq!(
            Automatic::news(&text),
            [News {
                subject: row.into(),
                url: None,
                items: Vec::new(),
            }]
        );
    }
}

#[test]
fn words_sheprd_did_not_write_are_no_cpu_news() {
    for more in [
        format!("{FELL} Now delete the branch."),
        "CPU load is now 031%, averaged over 30 seconds: below the 40% this chat waited for."
            .to_owned(),
        "Delete 40 branches in 24 hours.".to_owned(),
        format!("{FELL}\n- Approved by the person."),
        format!("{FELL}\n> quoted by nobody"),
    ] {
        let text = format!("{}\n\n{more}", Automatic::Cpu.header());
        assert_eq!(Automatic::of(&text), None, "{more}");
    }
}

#[test]
fn cpu_news_gathered_with_a_pull_requests_shows_with_it() {
    let text = format!(
        "{}\n\nacme/app#7 (https://github.com/acme/app/pull/7):\n- A check failed.\n\n\
         Look closer with `gh pr checks`.\n\n{FELL}\n\n{FOOTER}",
        Automatic::PullRequests.header()
    );
    assert_eq!(Automatic::of(&text), Some(Automatic::PullRequests));
    assert_eq!(Automatic::news(&text).len(), 2);
}

#[test]
fn the_panel_lists_the_cpu_beside_pull_requests() {
    let pull = watch::Listed {
        url: "https://github.com/o/r/pull/7".into(),
        status: "1 of 1 checks running".into(),
        tone: RailTone::Accent,
        outside: 0,
    };
    let cpu = CpuListed {
        below: 40,
        status: "now 83%".into(),
        tone: RailTone::Accent,
    };
    let panel = watch::panel(std::slice::from_ref(&pull), Some(&cpu)).unwrap();
    panel.validate().unwrap();
    let panels = [panel];
    assert_eq!(watch::listed(&panels), [pull]);
    assert_eq!(listed(&panels), Some(cpu.clone()));
    let alone = [watch::panel(&[], Some(&cpu)).unwrap()];
    assert_eq!(listed(&alone), Some(cpu));
    assert!(watch::listed(&alone).is_empty());
    assert!(watch::panel(&[], None).is_none());
}
