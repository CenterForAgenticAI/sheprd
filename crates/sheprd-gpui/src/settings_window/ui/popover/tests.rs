#![allow(clippy::unwrap_used)]
use super::*;
use core::prelude::v1::test;

#[test]
fn follow_herdr_value_finds_the_value_in_the_message() {
    let label = crate::i18n::fl!("settings-use-herdr", value = "Top left");
    let value = follow_herdr_value(&label).unwrap();
    assert_eq!(&label[value], "Top left");
    assert_eq!(follow_herdr_value("Top left"), None);
}
