//! Keys as QEMU's Extended Key Event wants them.

use super::Input;

/// The keysym and scancode of the left Control, Shift, Alt, and Super keys.
const MODIFIERS: [(u32, u32); 4] = [
    (0xFFE3, 0x1D),
    (0xFFE1, 0x2A),
    (0xFFE9, 0x38),
    (0xFFEB, 0xE05B),
];

/// What takes Control, Shift, Alt, and Super from held as in `was` to held as
/// in `now`.
pub fn modifiers(was: [bool; 4], now: [bool; 4]) -> impl Iterator<Item = Input> {
    MODIFIERS
        .into_iter()
        .zip(was.into_iter().zip(now))
        .filter(|(_, (was, now))| was != now)
        .map(|((keysym, scancode), (_, down))| Input::Key {
            keysym,
            xt_scancode: Some(scancode),
            down,
        })
}

/// The X11 keysym and, where known, the XT Set-1 scancode of the key called
/// `key`, as GPUI names keys, which typed `typed`.
pub fn map(key: &str, typed: Option<&str>) -> Option<(u32, Option<u32>)> {
    let named = match key {
        "enter" => Some((0xFF0D, Some(0x1C))),
        "tab" => Some((0xFF09, Some(0x0F))),
        "backspace" => Some((0xFF08, Some(0x0E))),
        "escape" => Some((0xFF1B, Some(0x01))),
        "capslock" => Some((0xFFE5, Some(0x3A))),
        "space" => Some((0x0020, Some(0x39))),
        "delete" => Some((0xFFFF, Some(0xE053))),
        "insert" => Some((0xFF63, Some(0xE052))),
        "home" => Some((0xFF50, Some(0xE047))),
        "end" => Some((0xFF57, Some(0xE04F))),
        "pageup" => Some((0xFF55, Some(0xE049))),
        "pagedown" => Some((0xFF56, Some(0xE051))),
        "left" => Some((0xFF51, Some(0xE04B))),
        "up" => Some((0xFF52, Some(0xE048))),
        "right" => Some((0xFF53, Some(0xE04D))),
        "down" => Some((0xFF54, Some(0xE050))),
        "f1" => Some((0xFFBE, Some(0x3B))),
        "f2" => Some((0xFFBF, Some(0x3C))),
        "f3" => Some((0xFFC0, Some(0x3D))),
        "f4" => Some((0xFFC1, Some(0x3E))),
        "f5" => Some((0xFFC2, Some(0x3F))),
        "f6" => Some((0xFFC3, Some(0x40))),
        "f7" => Some((0xFFC4, Some(0x41))),
        "f8" => Some((0xFFC5, Some(0x42))),
        "f9" => Some((0xFFC6, Some(0x43))),
        "f10" => Some((0xFFC7, Some(0x44))),
        "f11" => Some((0xFFC8, Some(0x57))),
        "f12" => Some((0xFFC9, Some(0x58))),
        _ => None,
    };
    if named.is_some() {
        return named;
    }
    let ch = typed.and_then(|s| s.chars().next()).or_else(|| {
        let mut chars = key.chars();
        let first = chars.next()?;
        chars.next().is_none().then_some(first)
    })?;
    let keysym = if (ch as u32) < 0x100 {
        ch as u32
    } else {
        0x0100_0000 | (ch as u32)
    };
    Some((keysym, ascii_xt_scancode(ch.to_ascii_lowercase())))
}

fn ascii_xt_scancode(ch: char) -> Option<u32> {
    Some(match ch {
        '1' | '!' => 0x02,
        '2' | '@' => 0x03,
        '3' | '#' => 0x04,
        '4' | '$' => 0x05,
        '5' | '%' => 0x06,
        '6' | '^' => 0x07,
        '7' | '&' => 0x08,
        '8' | '*' => 0x09,
        '9' | '(' => 0x0A,
        '0' | ')' => 0x0B,
        '-' | '_' => 0x0C,
        '=' | '+' => 0x0D,
        'q' => 0x10,
        'w' => 0x11,
        'e' => 0x12,
        'r' => 0x13,
        't' => 0x14,
        'y' => 0x15,
        'u' => 0x16,
        'i' => 0x17,
        'o' => 0x18,
        'p' => 0x19,
        '[' | '{' => 0x1A,
        ']' | '}' => 0x1B,
        'a' => 0x1E,
        's' => 0x1F,
        'd' => 0x20,
        'f' => 0x21,
        'g' => 0x22,
        'h' => 0x23,
        'j' => 0x24,
        'k' => 0x25,
        'l' => 0x26,
        ';' | ':' => 0x27,
        '\'' | '"' => 0x28,
        '`' | '~' => 0x29,
        '\\' | '|' => 0x2B,
        'z' => 0x2C,
        'x' => 0x2D,
        'c' => 0x2E,
        'v' => 0x2F,
        'b' => 0x30,
        'n' => 0x31,
        'm' => 0x32,
        ',' | '<' => 0x33,
        '.' | '>' => 0x34,
        '/' | '?' => 0x35,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_what_was_typed_before_the_key_it_came_from() {
        assert_eq!(map("enter", None), Some((0xFF0D, Some(0x1C))));
        assert_eq!(map("a", Some("a")), Some((0x61, Some(0x1E))));
        assert_eq!(map("a", Some("A")), Some((0x41, Some(0x1E))));
        // Control held: nothing is typed.
        assert_eq!(map("c", None), Some((0x63, Some(0x2E))));
        assert_eq!(map("€", None), Some((0x0100_20AC, None)));
        assert_eq!(map("brightness", None), None);
    }
}
