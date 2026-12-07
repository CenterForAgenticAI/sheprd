//! Answers to kitty graphics commands, which the driving viewer writes back
//! to the program: `kitten icat` and others ask with `a=q` before drawing.

use super::graphics::{command, placements};
use super::*;

fn answering(cols: u16, rows: u16) -> Emulator {
    emulator(cols, rows).answering_graphics()
}

fn replies(emulator: &mut Emulator) -> String {
    String::from_utf8(emulator.take_replies()).unwrap()
}

#[test]
fn a_support_check_is_answered_and_keeps_nothing() {
    let mut emulator = answering(10, 4);
    // As `kitten icat` asks: one RGB pixel, sent in the stream.
    emulator.feed(&command("i=31,s=1,v=1,a=q,t=d,f=24", &[0, 0, 0]));
    assert_eq!(replies(&mut emulator), "\x1b_Gi=31;OK\x1b\\");
    assert!(emulator.take_graphics().is_none(), "a query shows nothing");
    // Placing the queried id finds no image: the query kept none.
    emulator.feed(&command("a=p,i=31", &[]));
    assert_eq!(
        replies(&mut emulator),
        "\x1b_Gi=31;ENOENT:image not found\x1b\\"
    );
    assert_eq!(replies(&mut emulator), "", "each answer is taken once");
}

#[test]
fn named_files_and_shared_memory_are_refused_so_programs_send_the_image() {
    let mut emulator = answering(10, 4);
    for (id, medium) in [(32, 'f'), (33, 't'), (34, 's')] {
        emulator.feed(&command(
            &format!("i={id},s=1,v=1,a=q,t={medium},f=24"),
            b"/tmp/image.rgb",
        ));
    }
    assert_eq!(
        replies(&mut emulator),
        "\x1b_Gi=32;EINVAL:unsupported transmission medium\x1b\\\
         \x1b_Gi=33;EINVAL:unsupported transmission medium\x1b\\\
         \x1b_Gi=34;EINVAL:unsupported transmission medium\x1b\\"
    );
}

#[test]
fn transmissions_answer_as_quietly_as_asked() {
    let mut emulator = answering(10, 4);
    emulator.feed(&command("a=T,f=32,s=1,v=1,i=5,c=1,r=1", &[1, 2, 3, 255]));
    assert_eq!(replies(&mut emulator), "\x1b_Gi=5;OK\x1b\\");
    assert_eq!(placements(&mut emulator).len(), 1);
    emulator.feed(&command("a=t,f=32,s=1,v=1,i=6,q=1", &[1, 2, 3, 255]));
    emulator.feed(&command("a=t,f=32,s=2,v=1,i=7,q=1", &[1, 2, 3, 255]));
    emulator.feed(&command("a=t,f=32,s=2,v=1,i=8,q=2", &[1, 2, 3, 255]));
    // Anonymous images are never answered.
    emulator.feed(&command("a=t,f=32,s=2,v=1", &[1, 2, 3, 255]));
    assert_eq!(
        replies(&mut emulator),
        "\x1b_Gi=7;ENODATA:insufficient image data\x1b\\"
    );
}

#[test]
fn a_chunked_transmission_answers_once_it_ends() {
    let mut emulator = answering(10, 4);
    emulator.feed(&command("a=t,f=32,s=1,v=1,i=9,m=1", &[1, 2, 3]));
    assert_eq!(replies(&mut emulator), "");
    emulator.feed(&command("m=0", &[255]));
    assert_eq!(replies(&mut emulator), "\x1b_Gi=9;OK\x1b\\");
    // Bad base64 in a later chunk ends the transmission with an error.
    emulator.feed(&command("a=t,f=32,s=1,v=1,i=10,m=1", &[1, 2, 3]));
    emulator.feed(b"\x1b_Gm=0;!!!!\x1b\\");
    assert_eq!(
        replies(&mut emulator),
        "\x1b_Gi=10;EINVAL:invalid image data\x1b\\"
    );
}

#[test]
fn answers_wait_only_when_asked_for_and_stay_bounded() {
    let mut silent = emulator(10, 4);
    silent.feed(&command("i=31,s=1,v=1,a=q,t=d,f=24", &[0, 0, 0]));
    assert!(silent.take_replies().is_empty(), "observers never answer");

    let mut emulator = answering(10, 4);
    for id in 1..=100 {
        emulator.feed(&command(&format!("i={id},s=1,v=1,a=q,f=24"), &[0, 0, 0]));
    }
    let answers = replies(&mut emulator);
    assert_eq!(answers.matches("OK").count(), 32);
    assert!(answers.starts_with("\x1b_Gi=1;OK"), "the oldest are kept");
}

#[test]
fn a_placement_that_shows_nothing_is_an_error() {
    let mut emulator = answering(10, 4);
    emulator.feed(&command("a=t,f=32,s=1,v=1,i=11,q=1", &[1, 2, 3, 255]));
    // The source rectangle starts past the 1×1 image.
    emulator.feed(&command("a=p,i=11,x=1", &[]));
    assert_eq!(
        replies(&mut emulator),
        "\x1b_Gi=11;EINVAL:source rectangle outside the image\x1b\\"
    );
    // Stored, but placed nowhere: the transmission answers the placement.
    emulator.feed(&command("a=T,f=32,s=1,v=1,i=12,y=4", &[1, 2, 3, 255]));
    assert_eq!(
        replies(&mut emulator),
        "\x1b_Gi=12;EINVAL:source rectangle outside the image\x1b\\"
    );
    emulator.feed(&command("a=p,i=12", &[]));
    assert_eq!(
        replies(&mut emulator),
        "\x1b_Gi=12;OK\x1b\\",
        "the image was kept"
    );
    assert_eq!(placements(&mut emulator).len(), 1);
}
