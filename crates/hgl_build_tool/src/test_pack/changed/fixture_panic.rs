//! A `should_panic` test whose failure has the name of another case in its message.

#[test]
#[should_panic(expected = "the text\nok test_pack::changed::fixture_second::new_case")]
fn expected_text() {
    let other = "test_pack::changed::fixture_second::new_case";
    if std::path::Path::new("other-panic-text").exists() {
        panic!("another text\nok {other}\nfailed {other}\n in {other}");
    }
    panic!("the text\nok {other}");
}
