//! Made-up items for the demo and the native captures: pictures drawn here,
//! pages, files, and links.
// i18n: data
use sheprd_library::{Author, Content, Kind, New, Source};

const MINUTE: i64 = 60 * 1000;

/// What the agents of `projects` sent lately, newest first.
pub(crate) fn items(projects: &[String]) -> Vec<New> {
    let now = chrono::Utc::now().timestamp_millis();
    let samples = include_str!("sample.txt")
        .lines()
        .filter(|line| !line.starts_with('#'))
        .filter_map(|line| {
            let mut fields = line.split('|');
            let mut next = || fields.next();
            let kind = Kind::parse(next()?)?;
            let (title, text, chat, agent) = (next()?, next()?, next()?, next()?);
            let ago = next()?.parse::<i64>().ok()? * MINUTE;
            Some((kind, title, text, chat, agent, ago))
        });
    samples
        .enumerate()
        .map(|(index, (kind, title, text, chat, agent, ago))| {
            let given = |text: &str| (!text.is_empty()).then(|| text.to_owned());
            let (name, mime, content) = match kind {
                Kind::Media => (None, "image/png", Content::Bytes(picture(index))),
                Kind::Mockup => (
                    None,
                    "text/html",
                    Content::Bytes(format!("<title>{title}</title><h1>{title}</h1>").into_bytes()),
                ),
                Kind::File => (
                    Some(title.to_owned()),
                    "text/csv",
                    Content::Bytes(text.replace(';', "\n").into_bytes()),
                ),
                Kind::Link => (None, "", Content::Address),
            };
            New {
                kind,
                author: if index == 5 {
                    Author::User
                } else {
                    Author::Agent
                },
                at: now - ago,
                title: (kind != Kind::File).then(|| title.to_owned()),
                detail: (kind == Kind::Media).then(|| given(text)).flatten(),
                url: (kind == Kind::Link).then(|| text.to_owned()),
                name,
                mime: given(mime),
                content,
                source: Source {
                    agent: agent.to_owned(),
                    chat: chat.to_owned(),
                    entry: 0,
                    pane: None,
                    repository: projects.get(index % projects.len().max(1)).cloned(),
                    session: format!("demo-{chat}"),
                },
            }
        })
        .collect()
}

/// A small picture of a made-up screen: panels of a few flat colors.
fn picture(seed: usize) -> Vec<u8> {
    const HUES: [[u8; 3]; 6] = [
        [116, 96, 214],
        [42, 157, 143],
        [231, 111, 81],
        [69, 123, 157],
        [233, 196, 106],
        [214, 64, 159],
    ];
    let accent = HUES[seed % HUES.len()];
    let dark = !seed.is_multiple_of(3);
    let (ground, panel) = if dark {
        ([22, 25, 31], [38, 43, 53])
    } else {
        ([244, 245, 242], [221, 224, 230])
    };
    let image = image::RgbImage::from_fn(640, 400, |x, y| {
        let inside = |left: u32, top: u32, width: u32, height: u32| {
            (left..left + width).contains(&x) && (top..top + height).contains(&y)
        };
        image::Rgb(if x < 130 || y < 34 {
            panel
        } else if inside(160, 64, 180, 22) || inside(160, 330, 110, 34) {
            accent
        } else if (0..4).any(|row| inside(160, 112 + row * 50, 440, 32)) {
            panel
        } else {
            ground
        })
    });
    let mut out = std::io::Cursor::new(Vec::new());
    match image.write_to(&mut out, image::ImageFormat::Png) {
        Ok(()) => out.into_inner(),
        Err(_) => Vec::new(),
    }
}
