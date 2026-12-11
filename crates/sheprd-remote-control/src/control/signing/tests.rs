use super::object::{Kind, Signable};

const TREE: &str = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";
const PERSON: &str = "A Person <a@example.com>";

fn commit(extra: &str) -> String {
    format!(
        "tree {TREE}\nparent {TREE}\nauthor {PERSON} 1765200000 +0100\n\
         committer {PERSON} 1765200000 +0100\n{extra}\nfix: a thing\n\nWhy.\n"
    )
}

#[test]
fn a_commit_names_what_it_signs() {
    let text = commit("");
    let signable = Signable::parse(text.as_bytes()).unwrap();
    assert_eq!(signable.subject, "fix: a thing");
    let Kind::Commit {
        tree,
        parents,
        author,
        committer,
    } = signable.kind
    else {
        panic!("not a commit");
    };
    assert_eq!((tree, parents), (TREE, vec![TREE]));
    assert_eq!((author, committer), (PERSON, PERSON));
    // A merged tag's header goes on over several lines.
    let text = commit(&format!("mergetag object {TREE}\n type commit\n \n x\n"));
    assert!(Signable::parse(text.as_bytes()).is_some());
}

#[test]
fn a_tag_names_what_it_signs() {
    let text =
        format!("object {TREE}\ntype commit\ntag v1\ntagger {PERSON} 1765200000 +0000\n\nOne\n");
    let signable = Signable::parse(text.as_bytes()).unwrap();
    assert_eq!(signable.subject, "One");
    assert!(matches!(signable.kind, Kind::Tag { name: "v1", .. }));
}

#[test]
fn anything_else_is_refused() {
    let push = "certificate version 0.1\npusher A <a@b> 1 +0000\nnonce 1\n\nold new refs/heads/x\n";
    let refused = [
        String::new(),
        "hello".into(),
        push.into(),
        // No message, a header twice, one already signed, a bad id.
        commit("").split_once("\n\n").unwrap().0.into(),
        commit(&format!("tree {TREE}\n")),
        commit("gpgsig x\n"),
        commit(" continues nothing\n"),
        commit("").replace(TREE, "xyz"),
        commit("").replace("author", "writer"),
        // Two emails, and dates Git does not write.
        commit("").replace(PERSON, "A <me@example.com> 1 +0000 <x@example.com>"),
        commit("").replace(PERSON, "A <me@example.com> <x@example.com>"),
        commit("").replace("1765200000", "-1"),
        commit("").replace("+0100", "+01000"),
        commit("").replace("+0100", " +0100"),
        commit("").replace("Why", "\0"),
        commit(&"x".repeat(super::MAX_OBJECT)),
    ];
    for text in refused {
        assert_eq!(Signable::parse(text.as_bytes()), None, "{text:.60}");
    }
    assert_eq!(Signable::parse(&[0xff, 0xfe]), None);
}
