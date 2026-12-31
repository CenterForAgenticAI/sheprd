use super::*;

#[test]
#[allow(clippy::unwrap_used)]
fn provider_history_can_stand_alone_but_an_empty_day_cannot() {
    let mut credit = crate::native::tests::fixtures::chat_credit();
    credit.basis = chat::Basis::Plan;
    credit.prompt = None;
    credit.chat = None;
    credit.hour.clear();
    credit.pace = None;
    assert!(has_usage(&credit));
    let day = credit.day.as_mut().unwrap();
    for hour in &mut day.hours {
        hour.used = 0.;
    }
    assert!(!has_usage(&credit));
    credit.day = None;
    assert!(!has_usage(&credit));
}
