use sheprd_chat_protocol::{Entry, EntryId, EntryKind, NoticeLevel, QuestionAnswer};

pub(super) fn entries() -> Vec<Entry> {
    let answers = vec![
        QuestionAnswer {
            question: "Which model should we use for $y=x^2$?".into(), // i18n: data
            answer: "Use the **quadratic** model with $x=2$.".into(),  // i18n: data
        },
        QuestionAnswer {
            question: "How should the example print the result?".into(), // i18n: data
            answer: "```python\nprint(2 ** 2)\n```".into(),
        },
    ];
    let records: Vec<_> = answers
        .iter()
        .enumerate()
        .map(|(index, answer)| {
            serde_json::json!({
                "question": answer.question,
                "answer": answer.answer,
                "questionItemId": format!("synthetic-question-{index}"),
            })
        })
        .collect();
    let details = format!(
        "<send_user_message_question_reply>{}</send_user_message_question_reply>",
        serde_json::json!(records)
    );
    vec![
        Entry {
            id: EntryId(1),
            kind: EntryKind::Notice {
                answers,
                details: Some(details),
                level: NoticeLevel::Info,
                text: "Questions answered".into(), // i18n: data
            },
        },
        Entry {
            id: EntryId(2),
            kind: EntryKind::Agent {
                text: "I will use these choices in the example.".into(), // i18n: data
            },
        },
    ]
}
