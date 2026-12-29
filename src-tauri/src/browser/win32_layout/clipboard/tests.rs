use super::ClipboardStamp;

#[test]
fn subsequent_copy_kept_even_for_identical_text() {
    let old = ClipboardStamp::new(1, &[42, 0]);
    assert!(old == ClipboardStamp::new(1, &[42, 0]));
    assert!(old != ClipboardStamp::new(1, &[43, 0]));
    assert!(old != ClipboardStamp::new(2, &[42, 0]));
}
