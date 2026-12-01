use super::*;

#[test]
fn nested_object_ranges_cannot_read_outside_the_selected_image() {
    let bytes = b"outer\0image\0tail".as_slice();
    let source = Source::new(bytes).unwrap();
    let image = source.slice(6, 6).unwrap();
    assert_eq!(ReadRef::len(image), Ok(6));
    assert_eq!(image.get(..), Some(b"image\0".as_slice()));
    assert_eq!(image.get(1..=3), Some(b"mag".as_slice()));
    assert_eq!(
        image.get((Bound::Excluded(0), Bound::Excluded(3))),
        Some(b"ma".as_slice())
    );
    assert!(
        image
            .get((Bound::Excluded(usize::MAX), Bound::Unbounded))
            .is_none()
    );
    assert!(image.get(..=usize::MAX).is_none());
    assert!(
        image
            .get((Bound::Included(4), Bound::Excluded(3)))
            .is_none()
    );
    assert_eq!(image.read_bytes_at_until(0..6, 0), Ok(b"image".as_slice()));
    assert!(image.read_bytes_at_until(0..5, 0).is_err());
    assert!(image.read_bytes_at_until(0..7, 0).is_err());
    assert!(
        image
            .read_bytes_at_until(Range { start: 5, end: 4 }, 0)
            .is_err()
    );
    assert_eq!(image.slice(1, 2).unwrap().get(..), Some(b"ma".as_slice()));
    assert!(image.slice(6, 1).is_none());
    assert!(image.slice(u64::MAX, 2).is_none());
    assert!(image.read_bytes_at(u64::MAX, 2).is_err());
}

#[test]
fn escaped_build_settings_keep_raw_bytes_and_reject_incomplete_escapes() {
    for (input, expected) in [
        (b"`a\rb`".as_slice(), b"ab".as_slice()),
        (
            b"\"\\xff\\377\\u03bb\\U0001f600\"",
            b"\xff\xff\xce\xbb\xf0\x9f\x98\x80",
        ),
        (
            b"\"\\a\\b\\f\\n\\r\\t\\v\\\\\\\"\"",
            b"\x07\x08\x0c\n\r\t\x0b\\\"",
        ),
    ] {
        assert_eq!(quoted_prefix(input), Some((input.len(), expected.to_vec())));
    }
    for input in [
        b"\"\\uD800\"".as_slice(),
        b"\"\\U00110000\"",
        b"\"\\400\"",
        b"\"\\x0\"",
        b"\"\\q\"",
        b"`unterminated",
        b"\"line\n\"",
        b"\"\\",
    ] {
        assert!(quoted_prefix(input).is_none(), "{input:?}");
    }
    assert_eq!(quote_byte(b'\''), "'\\\''");
    assert_eq!(quote_byte(b'\"'), "'\"'");
    assert_eq!(quote_byte(b'\n'), "'\\n'");
}
