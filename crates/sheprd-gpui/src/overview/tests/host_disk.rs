use super::page::{bounds, draw, fixture};
use crate::{
    system_load::{Disk, Memory, Sample},
    usage::Host,
};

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
                        available: 18 << 30,
                        total: 200 << 30,
                    }),
                    ..Sample::default()
                },
            );
            cx.notify();
            view.endpoints[0].id.clone()
        })
    });
    draw(cx);
    let card = bounds(cx, format!("overview-host-card-{host}")).unwrap();
    let disk = bounds(cx, format!("overview-host-disk-{host}")).unwrap();
    assert!(disk.top() >= card.top() && disk.bottom() <= card.bottom());
    assert!(disk.left() >= card.left() && disk.right() <= card.right());
}
