use super::{ClipboardStamp, Expiry, LockedText, PreparedText};

#[test]
fn stale_expiry_never_retires_the_latest_copy() {
    let now = std::time::Instant::now();
    let previous = ClipboardStamp::new(11, &[1, 0]);
    let latest = ClipboardStamp::new(12, &[1, 0]);
    let mut state = Expiry {
        pending: Some((latest, now)),
        worker: true,
    };
    state.finish(previous, true);
    assert!(state.pending == Some((latest, now)));
    state.finish(latest, false);
    assert!(state.pending.is_some_and(|(_, until)| until > now));
    state.finish(latest, true);
    assert!(state.pending.is_none());
}

#[test]
fn local_text_allocation_rejects_invalid_locks_without_opening_clipboard() -> crate::core::Result<()>
{
    let text = PreparedText::new(&[123, 0])?;
    assert!(LockedText::lock(text.handle, 2).is_some());
    assert!(LockedText::lock(text.handle, usize::MAX).is_none());
    assert!(LockedText::lock(std::ptr::null_mut(), 2).is_none());
    Ok(())
}

#[test]
fn subsequent_copy_kept_even_for_identical_text() {
    let old = ClipboardStamp::new(1, &[42, 0]);
    assert!(old == ClipboardStamp::new(1, &[42, 0]));
    assert!(old != ClipboardStamp::new(1, &[43, 0]));
    assert!(old != ClipboardStamp::new(2, &[42, 0]));
}
