use super::*;
use std::collections::HashMap;

fn news() -> MoveNews {
    MoveNews::Stayed {
        host: "Mac".into(),
        reason: "It is not busy.".into(),
    }
}

/// A chat that, as the real one, answers a known id as it did before.
#[derive(Default)]
struct Chat {
    answers: HashMap<CommandId, Option<Rejection>>,
    heard: Vec<Command>,
    old: bool,
    full: usize,
    lost: usize,
}

impl Chat {
    fn ask(&mut self, id: CommandId, command: Command) -> std::io::Result<Option<Rejection>> {
        let answer = self.answers.get(&id).cloned().unwrap_or_else(|| {
            if self.old && matches!(command, Command::HearMove { .. }) {
                Some(Rejection::Unsupported)
            } else if self.full > 0 {
                self.full -= 1;
                Some(Rejection::QueueFull)
            } else {
                self.heard.push(command);
                None
            }
        });
        self.answers.insert(id, answer);
        if self.lost > 0 {
            self.lost -= 1;
            return Err(std::io::ErrorKind::TimedOut.into());
        }
        Ok(answer)
    }

    fn told(&mut self, id: CommandId) -> anyhow::Result<()> {
        tell(id, &news(), |_| {}, |id, command| self.ask(id, command))
    }
}

#[test]
fn a_chat_hears_it_once_though_answers_are_lost_and_it_is_told_again() {
    for old in [false, true] {
        let mut chat = Chat {
            old,
            full: 1,
            lost: TRIES.len() + 1,
            ..Chat::default()
        };
        let id = CommandId::random();
        assert!(chat.told(id).is_err(), "every answer was lost");
        chat.told(id).unwrap();
        chat.told(id).unwrap();
        assert_eq!(chat.heard.len(), 1, "old: {old}");
        assert_eq!(matches!(chat.heard[0], Command::Prompt { .. }), old);
    }
}

#[test]
fn a_chat_that_cannot_take_it_is_not_asked_again() {
    let mut asked = 0;
    let told = tell(
        CommandId::random(),
        &news(),
        |_| {},
        |_, _| {
            asked += 1;
            Ok(Some(Rejection::NotReady))
        },
    );
    assert!(told.is_err());
    assert_eq!(asked, 1);
}

#[test]
fn a_moved_chat_is_left_once_its_creator_heard_or_after_a_while() {
    let asks = |answers: &dyn Fn(usize) -> Option<Rejection>| {
        let mut asked = 0;
        let result = pass_on(drop, || {
            asked += 1;
            Ok(answers(asked))
        });
        (asked, result.is_ok())
    };
    let heard = |asked| (asked < 4).then_some(Rejection::NotReady);
    assert_eq!(asks(&heard), (4, true));
    assert_eq!(asks(&|_| Some(Rejection::NotReady)), (ASKS, false));
    assert_eq!(asks(&|_| Some(Rejection::Unsupported)), (1, false));
}
