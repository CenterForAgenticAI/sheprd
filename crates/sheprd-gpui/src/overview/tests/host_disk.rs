use super::page::{bounds, draw, fixture};
use crate::{
    system_load::{Disk, Memory, Sample},
    usage::Host,
};
use gpui::px;

#[gpui::test]
fn host_card_draws_disk_space_within_its_column(cx: &mut gpui::TestAppContext) {
    let (view, cx) = fixture(cx);
    let host = cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            view.system_load.record(
                Host::Local,
                Sample {
                    cpu: Some(18.),
                    memory: Some(Memory {
                        used: 8 << 30,
                        total: 16 << 30,
                    }),
                    disk: Some(Disk {
                        available: 512 << 30,
                        total: 1000 << 30,
                    }),
                    ..Sample::default()
                },
            );
            cx.notify();
            view.endpoints[0].id.clone()
        })
    });
    draw(cx);
    super::page::click(cx, format!("overview-host-{host}"));
    let card = bounds(cx, format!("overview-host-card-{host}")).unwrap();
    let disk = bounds(cx, format!("overview-host-disk-{host}")).unwrap();
    let bar = bounds(cx, format!("overview-host-disk-{host}-bar")).unwrap();
    let value = bounds(cx, format!("overview-host-disk-{host}-value")).unwrap();
    assert!(disk.top() >= card.top() && disk.bottom() <= card.bottom());
    assert!(disk.left() >= card.left() && disk.right() <= card.right());
    assert!(value.left() >= bar.right(), "{value:?} overlaps {bar:?}");
    assert!(
        value.right() <= card.right(),
        "disk text {value:?} overflows card {card:?}"
    );
    let normal_bar_width = bar.size.width;

    // Enlarging the terminal font shrinks the meter bar so long free-space text
    // such as "512 GB free" never overflows the fixed-width host card.
    for font_size in [22., 30.] {
        cx.update(|_, cx| {
            view.update(cx, |view, cx| {
                view.config.terminal.size = font_size;
                cx.notify();
            });
        });
        draw(cx);
        let card = bounds(cx, format!("overview-host-card-{host}")).unwrap();
        let disk = bounds(cx, format!("overview-host-disk-{host}")).unwrap();
        let bar = bounds(cx, format!("overview-host-disk-{host}-bar")).unwrap();
        let value = bounds(cx, format!("overview-host-disk-{host}-value")).unwrap();
        assert!(
            disk.right() <= card.right(),
            "at {font_size}px: disk row {disk:?} overflows card {card:?}"
        );
        assert!(
            value.right() <= card.right(),
            "at {font_size}px: disk text {value:?} overflows card {card:?}"
        );
        assert!(
            value.left() >= bar.right(),
            "at {font_size}px: {value:?} overlaps {bar:?}"
        );
        assert!(
            bar.size.width >= px(24.),
            "at {font_size}px: bar shrank below minimum: {bar:?}"
        );
        assert!(
            bar.size.width < normal_bar_width,
            "at {font_size}px: bar {bar:?} did not shrink from {normal_bar_width:?}"
        );
    }
}
