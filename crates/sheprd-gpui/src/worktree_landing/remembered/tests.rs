#![allow(clippy::unwrap_used)]
use super::*;

impl Remembered {
    fn finish(&mut self) {
        if let Some(writer) = self.writer.take() {
            writer.finish();
        }
    }
}

#[test]
fn the_choice_survives_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(FILE);
    let mut remembered = Remembered::at(Some(path.clone()));
    assert_eq!(remembered.landing, Landing::Terminal);
    assert_eq!(remembered.backend, None);
    remembered.landing = Landing::Agent(AgentKind::Claude);
    remembered.backend = Some(Backend::CORE);
    remembered.save();
    remembered.finish();
    let restored = Remembered::at(Some(path.clone()));
    assert_eq!(restored.landing, Landing::Agent(AgentKind::Claude));
    assert_eq!(restored.backend, Some(Backend::CORE));
    std::fs::write(&path, br#"{}"#).unwrap();
    let empty = Remembered::at(Some(path));
    assert_eq!(empty.landing, Landing::Terminal);
    assert_eq!(empty.backend, None);
}

#[test]
fn unknown_or_damaged_files_land_in_the_terminal() {
    assert_eq!(
        parse(br#"{"agent":"someday-agent"}"#).unwrap(),
        Landing::Terminal
    );
    assert_eq!(
        parse(br#"{"agent":"codex"}"#).unwrap(),
        Landing::Agent(AgentKind::Codex)
    );
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(FILE);
    std::fs::write(&path, b"not json").unwrap();
    assert_eq!(Remembered::at(Some(path)).landing, Landing::Terminal);
}

#[test]
fn every_backend_reads_back_and_an_unknown_one_is_forgotten() {
    for backend in [Backend::HERDR, Backend::CORE, Backend::TMUX, Backend::T3] {
        let remembered = Remembered {
            backend: Some(backend),
            ..Remembered::default()
        };
        let saved = serde_json::to_vec(&remembered.saved()).unwrap();
        let expected_space = match backend {
            Backend::Terminal(terminal) => Some(terminal),
            Backend::T3 => None,
        };
        assert_eq!(
            parse_saved(&saved).unwrap(),
            (Landing::Terminal, Some(backend), expected_space)
        );
    }
    // A file written before the backend was remembered, and one naming a
    // backend from a newer version, keep their landing.
    assert_eq!(
        parse_saved(br#"{"agent":"codex"}"#).unwrap(),
        (Landing::Agent(AgentKind::Codex), None, None)
    );
    assert_eq!(
        parse_saved(br#"{"agent":"codex","backend":"someday"}"#).unwrap(),
        (Landing::Agent(AgentKind::Codex), None, None)
    );
    assert_eq!(
        parse_saved(br#"{"backend":"t3code","space_backend":"tmux"}"#).unwrap(),
        (
            Landing::Terminal,
            Some(Backend::T3),
            Some(TerminalBackend::Tmux)
        )
    );
}

#[gpui::test]
fn recording_replaces_the_remembered_landing(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        assert_eq!(Remembered::landing(cx), Landing::Terminal);
        Remembered::record(Landing::Agent(AgentKind::Claude), cx);
        assert_eq!(Remembered::landing(cx), Landing::Agent(AgentKind::Claude));
        Remembered::record(Landing::Terminal, cx);
        assert_eq!(Remembered::landing(cx), Landing::Terminal);
    });
}

#[gpui::test]
fn the_landing_and_backend_are_recorded_apart(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        assert_eq!(Remembered::backend(cx), None);
        Remembered::record_backend(Backend::TMUX, cx);
        Remembered::record(Landing::Agent(AgentKind::Codex), cx);
        assert_eq!(Remembered::backend(cx), Some(Backend::TMUX));
        Remembered::record_backend(Backend::HERDR, cx);
        assert_eq!(Remembered::backend(cx), Some(Backend::HERDR));
        assert_eq!(Remembered::landing(cx), Landing::Agent(AgentKind::Codex));
    });
}

#[test]
fn herdr_1_recorded_before_herdr_2_was_the_default_is_forgotten() {
    assert_eq!(
        parse_saved(br#"{"agent":"codex","backend":"herdr","space_backend":"herdr"}"#).unwrap(),
        (Landing::Agent(AgentKind::Codex), None, None)
    );
    assert_eq!(
        parse_saved(br#"{"backend":"tmux","space_backend":"herdr"}"#).unwrap(),
        (
            Landing::Terminal,
            Some(Backend::TMUX),
            Some(TerminalBackend::Tmux)
        )
    );
    // Chosen since, it is kept.
    let since = Remembered {
        space_backend: Some(TerminalBackend::Herdr),
        ..Remembered::default()
    };
    let saved = serde_json::to_vec(&since.saved()).unwrap();
    assert_eq!(
        parse_saved(&saved).unwrap(),
        (Landing::Terminal, None, Some(TerminalBackend::Herdr))
    );
}
