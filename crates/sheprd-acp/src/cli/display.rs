use super::*;
use crate::display::Command;
use sheprd_chat_protocol::screen::{DisplayTargetSpec, StreamSpec};

pub(super) fn parse(args: impl Iterator<Item = OsString>) -> Result<Parsed, Error> {
    let Some(mut args) = unless_help(args) else {
        return Ok(Parsed::Help);
    };
    let action = utf8(args.next(), "display command")?;
    match action.as_str() {
        "list" => {
            let mut json = false;
            for arg in args {
                match arg.to_str() {
                    Some("--json") => json = true,
                    Some("-h" | "--help") => return Ok(Parsed::Help),
                    _ => return Err(Error::UnknownOption(arg)),
                }
            }
            Ok(Parsed::Display(Command::List { json }))
        }
        "stream" => {
            let mut target: Option<DisplayTargetSpec> = None;
            let mut width: u32 = 960;
            let mut quality: u8 = 62;
            let mut fps: u8 = 20;
            while let Some(arg) = args.next() {
                match arg.to_str() {
                    Some("--target") => {
                        let raw = utf8(args.next(), "--target")?;
                        target = Some(
                            DisplayTargetSpec::parse(&raw)
                                .map_err(|_| Error::MissingValue("--target"))?,
                        );
                    }
                    Some("--width") => width = parse_num(args.next(), "--width")?,
                    Some("--quality") => quality = parse_num(args.next(), "--quality")?,
                    Some("--fps") => fps = parse_num(args.next(), "--fps")?,
                    Some("-h" | "--help") => return Ok(Parsed::Help),
                    _ => return Err(Error::UnknownOption(arg)),
                }
            }
            let target = target.ok_or(Error::MissingValue("--target"))?;
            Ok(Parsed::Display(Command::Stream {
                target,
                spec: StreamSpec::new(width, quality, fps),
            }))
        }
        "frame" => {
            let mut target: Option<DisplayTargetSpec> = None;
            let mut width: u32 = 640;
            let mut quality: u8 = 55;
            let mut since: Option<String> = None;
            while let Some(arg) = args.next() {
                match arg.to_str() {
                    Some("--target") => {
                        let raw = utf8(args.next(), "--target")?;
                        target = Some(
                            DisplayTargetSpec::parse(&raw)
                                .map_err(|_| Error::MissingValue("--target"))?,
                        );
                    }
                    Some("--width") => width = parse_num(args.next(), "--width")?,
                    Some("--quality") => quality = parse_num(args.next(), "--quality")?,
                    Some("--since") => since = Some(utf8(args.next(), "--since")?),
                    Some("-h" | "--help") => return Ok(Parsed::Help),
                    _ => return Err(Error::UnknownOption(arg)),
                }
            }
            let target = target.ok_or(Error::MissingValue("--target"))?;
            Ok(Parsed::Display(Command::Frame {
                target,
                width,
                quality,
                since,
            }))
        }
        _ => Err(Error::UnknownOption(action.into())),
    }
}

fn parse_num<T: std::str::FromStr>(
    value: Option<OsString>,
    option: &'static str,
) -> Result<T, Error> {
    utf8(value, option)?
        .parse()
        .map_err(|_| Error::MissingValue(option))
}
