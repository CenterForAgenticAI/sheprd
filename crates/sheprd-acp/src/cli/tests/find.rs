use super::*;

#[test]
fn a_finder_names_its_file() {
    let options = run(&["--choose", "--find-file", "/tmp/find.json", "claude"]);
    assert_eq!(options.find_file, Some(PathBuf::from("/tmp/find.json")));
    assert_eq!(run(&["claude"]).find_file, None);
    assert_eq!(
        parse(args(&["claude", "--find-file"])),
        Err(Error::MissingValue("--find-file"))
    );
    // Clients read the help to learn whether this program takes one.
    assert!(HELP.contains(sheprd_chat_protocol::find::FILE_OPTION));
}
