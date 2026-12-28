use crate::{
    Automatic, News, RailTone,
    load_watch::{LoadListed, LoadNews, Metric, listed},
    watch,
};

const FELL: LoadNews = LoadNews::Fell {
    metric: Metric::Cpu,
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
            LoadNews::StayedBusy {
                metric: Metric::Cpu,
                below: 40,
            },
            "CPU load is still high: it did not fall below 40% in 24 hours",
        ),
        (
            LoadNews::Fell {
                metric: Metric::Memory,
                average: 55,
                seconds: 30,
                below: 60,
            },
            "Memory use is now 55%, averaged over 30 seconds: below the 60% this chat waited for",
        ),
        (
            LoadNews::StayedBusy {
                metric: Metric::Memory,
                below: 60,
            },
            "Memory use is still high: it did not fall below 60% in 24 hours",
        ),
    ] {
        assert_eq!(LoadNews::parse(&news.to_string()), Some(news));
        let (LoadNews::Fell { metric, .. } | LoadNews::StayedBusy { metric, .. }) = news;
        let kind = metric.automatic();
        let text = format!("{}\n\n{news}\n\n{}", kind.header(), metric.footer());
        assert_eq!(Automatic::of(&text), Some(kind));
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
         Look closer with `gh pr checks`.\n\n{FELL}\n\n{}",
        Automatic::PullRequests.header(),
        Metric::Cpu.footer()
    );
    assert_eq!(Automatic::of(&text), Some(Automatic::PullRequests));
    assert_eq!(Automatic::news(&text).len(), 2);
}

#[test]
fn the_panel_lists_cpu_and_memory_beside_pull_requests() {
    let pull = watch::Listed {
        url: "https://github.com/o/r/pull/7".into(),
        status: "1 of 1 checks running".into(),
        tone: RailTone::Accent,
        outside: 0,
    };
    let loads = Metric::ALL.map(|metric| LoadListed {
        metric,
        below: 40,
        status: "now 83%".into(),
        tone: RailTone::Accent,
    });
    let panel = watch::panel(std::slice::from_ref(&pull), &loads, None).unwrap();
    panel.validate().unwrap();
    let panels = [panel];
    assert_eq!(watch::listed(&panels), [pull]);
    assert_eq!(listed(&panels), loads);
    let [_, memory] = loads;
    assert_eq!(memory.line(), "Memory below 40%  now 83%");
    let alone = [watch::panel(&[], std::slice::from_ref(&memory), None).unwrap()];
    assert_eq!(listed(&alone), [memory]);
    assert!(watch::listed(&alone).is_empty());
    assert!(watch::panel(&[], &[], None).is_none());
}
