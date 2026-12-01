use super::*;
use std::io::{self, Cursor};

#[test]
fn nested_decoder_causes_keep_gzip_diagnostics_ahead_of_tar_fallbacks() {
    let mut reader = GzipReader::new(Cursor::new(b"not a gzip stream"));
    let error = reader.read_to_end(&mut Vec::new()).unwrap_err();
    let nested = io::Error::other(io::Error::other(error));
    assert_eq!(tar_error(&nested), "gzip: invalid header");
    assert_eq!(gzip_error(&nested), "gzip: invalid header");
    assert_eq!(
        tar_error(&io::ErrorKind::UnexpectedEof.into()),
        "unexpected EOF"
    );
    assert_eq!(
        tar_error(&io::Error::other("bad checksum")),
        "archive/tar: invalid tar header"
    );
    assert_eq!(
        gzip_error(&io::Error::other("source failed")),
        "source failed"
    );
    assert_eq!(
        zip_error(&zip::result::ZipError::Io(io::Error::other(
            "source failed"
        ))),
        "source failed"
    );
    assert_eq!(
        zip_error(&zip::result::ZipError::UnsupportedArchive(
            "unsupported method"
        )),
        "zip: unsupported compression algorithm"
    );
}

#[test]
fn failed_source_copy_preserves_partial_output_and_releases_the_destination() {
    struct FailsAfterBytes(Cursor<&'static [u8]>);
    impl Read for FailsAfterBytes {
        fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
            if bytes.is_empty() {
                return Ok(0);
            }
            if self.0.position() < self.0.get_ref().len() as u64 {
                self.0.read(bytes)
            } else {
                Err(io::Error::other("source failed after partial output"))
            }
        }
    }
    let fixture = tempfile::tempdir().unwrap();
    let path = fixture.path().join("binary");
    let error = write_executable(&path, &mut FailsAfterBytes(Cursor::new(b"partial"))).unwrap_err();
    assert_eq!(error, "source failed after partial output");
    assert_eq!(std::fs::read(&path).unwrap(), b"partial");
    std::fs::remove_file(path).unwrap();
}
