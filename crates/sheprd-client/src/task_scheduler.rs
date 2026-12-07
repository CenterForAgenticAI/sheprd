//! What a Windows Task Scheduler task definition needs from the programs
//! that write one (the remote control and notification services): each
//! argument quoted as Windows reads it back, and the file's encoding.

/// One argument as the C runtime's `CommandLineToArgvW` rules read it back:
/// bare when it has no space, tab, or quote; otherwise quoted, with quotes
/// escaped and the backslashes before them doubled.
pub fn windows_word(word: &str) -> String {
    if !word.is_empty() && !word.contains([' ', '\t', '"']) {
        return word.to_owned();
    }
    let mut quoted = String::with_capacity(word.len() + 2);
    quoted.push('"');
    let mut backslashes = 0;
    for c in word.chars() {
        match c {
            '\\' => backslashes += 1,
            '"' => {
                quoted.extend(std::iter::repeat_n('\\', backslashes * 2 + 1));
                quoted.push('"');
                backslashes = 0;
            }
            c => {
                quoted.extend(std::iter::repeat_n('\\', backslashes));
                quoted.push(c);
                backslashes = 0;
            }
        }
    }
    quoted.extend(std::iter::repeat_n('\\', backslashes * 2));
    quoted.push('"');
    quoted
}

/// The bytes `schtasks /XML` reads: UTF-16 little-endian with its mark, as
/// the declaration says.
pub fn utf16(text: &str) -> Vec<u8> {
    [0xFEFF_u16]
        .into_iter()
        .chain(text.encode_utf16())
        .flat_map(u16::to_le_bytes)
        .collect()
}
