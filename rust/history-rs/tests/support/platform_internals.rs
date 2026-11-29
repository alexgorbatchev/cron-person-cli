use super::*;
use std::io::{Seek, SeekFrom};

#[test]
fn file_copy_preserves_offsets_raw_bytes_and_eof() {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("output.log");
    let destination = root.path().join("copied.log");
    let payload = b"line\0\xff\r\n".repeat(6000);
    fs::write(&source, [b"ignored".as_slice(), &payload].concat()).unwrap();
    fs::write(&destination, b"keepold contents").unwrap();
    let mut reader = read_output(&source).unwrap();
    reader.file.seek(SeekFrom::Start(7)).unwrap();
    let output = OpenOptions::new()
        .read(true)
        .write(true)
        .open(&destination)
        .unwrap();
    let mut writer = FileStream::new(output, &destination);
    writer.file.seek(SeekFrom::Start(4)).unwrap();

    writer.copy_from(&mut reader).unwrap();
    assert_eq!(
        reader.file.stream_position().unwrap(),
        7 + payload.len() as u64
    );
    assert_eq!(
        writer.file.stream_position().unwrap(),
        4 + payload.len() as u64
    );
    let expected = [b"keep".as_slice(), &payload].concat();
    assert_eq!(fs::read(&destination).unwrap(), expected);

    writer.copy_from(&mut reader).unwrap();
    assert_eq!(
        writer.file.stream_position().unwrap(),
        expected.len() as u64
    );
    assert_eq!(fs::read(&destination).unwrap(), expected);
    writer.write_all(b"final\n").unwrap();
    writer.flush().unwrap();
    assert_eq!(
        fs::read(&destination).unwrap(),
        [expected.as_slice(), b"final\n"].concat()
    );
}

#[test]
fn append_copy_falls_back_and_resumes_after_source_grows() {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("output.log");
    let destination = root.path().join("appended.log");
    fs::write(&source, b"skipfirst\0\xff\n").unwrap();
    fs::write(&destination, b"existing\n").unwrap();
    let mut reader = read_output(&source).unwrap();
    reader.file.seek(SeekFrom::Start(4)).unwrap();
    let output = OpenOptions::new().append(true).open(&destination).unwrap();
    let mut writer = FileStream::new(output, &destination);
    writer.file.seek(SeekFrom::Start(0)).unwrap();

    writer.copy_from(&mut reader).unwrap();
    writer.copy_from(&mut reader).unwrap();
    assert_eq!(fs::read(&destination).unwrap(), b"existing\nfirst\0\xff\n");
    let mut producer = OpenOptions::new().append(true).open(&source).unwrap();
    producer.write_all(b"later\n").unwrap();
    producer.flush().unwrap();
    writer.copy_from(&mut reader).unwrap();
    writer.flush().unwrap();
    assert_eq!(
        fs::read(&destination).unwrap(),
        b"existing\nfirst\0\xff\nlater\n"
    );
    assert_eq!(
        reader.file.stream_position().unwrap(),
        fs::metadata(&source).unwrap().len()
    );
}

#[test]
fn fallback_copy_preserves_source_read_error_and_destination() {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("write-only.log");
    let destination = root.path().join("appended.log");
    fs::write(&source, b"unreadable through this descriptor").unwrap();
    fs::write(&destination, b"untouched").unwrap();
    let input = OpenOptions::new().write(true).open(&source).unwrap();
    let mut reader = FileStream::new(input, &source);
    let raw_error = reader.file.read(&mut [0; 1]).unwrap_err();
    let expected = [
        b"reading run output: read ".as_slice(),
        &bytes(&source),
        b": ",
        Error::from_io(raw_error).error_bytes(),
    ]
    .concat();
    let output = OpenOptions::new().append(true).open(&destination).unwrap();
    let mut writer = FileStream::new(output, &destination);

    assert_eq!(
        writer.copy_from(&mut reader).unwrap_err().error_bytes(),
        expected
    );
    assert_eq!(fs::read(&destination).unwrap(), b"untouched");
    assert_eq!(reader.file.stream_position().unwrap(), 0);
}

#[test]
fn file_write_and_copy_preserve_destination_error() {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("output.log");
    let destination = root.path().join("read-only.log");
    fs::write(&source, b"captured bytes").unwrap();
    fs::write(&destination, b"untouched").unwrap();
    let mut reader = read_output(&source).unwrap();
    let mut writer = read_output(&destination).unwrap();
    let raw_error = writer.file.write(b"refused").unwrap_err();
    let native_error = Error::from_io(raw_error);
    let expected = [
        b"write ".as_slice(),
        &bytes(&destination),
        b": ",
        native_error.error_bytes(),
    ]
    .concat();
    assert_eq!(
        Error::from_io(writer.write(b"refused").unwrap_err()).error_bytes(),
        expected
    );
    let copied = writer.copy_from(&mut reader).unwrap_err();
    let generic = [b"reading run output: ".as_slice(), &expected].concat();
    #[cfg(target_os = "linux")]
    {
        let kernel = [
            b"reading run output: write ".as_slice(),
            &bytes(&destination),
            b": copy_file_range: ",
            native_error.error_bytes(),
        ]
        .concat();
        assert!(copied.error_bytes() == kernel || copied.error_bytes() == generic);
    }
    #[cfg(not(target_os = "linux"))]
    assert_eq!(copied.error_bytes(), generic);
    assert_eq!(fs::read(&destination).unwrap(), b"untouched");
}

#[test]
#[cfg(unix)]
fn rename_directory_destination_preserves_go_error_precedence() {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("source");
    let destination = root.path().join("meta.json");
    fs::create_dir(&destination).unwrap();
    assert_eq!(
        replace(&source, &destination).unwrap_err().error_bytes(),
        rename_error(
            io::Error::from_raw_os_error(libc::ENOENT),
            &source,
            &destination
        )
        .error_bytes()
    );
    fs::write(&source, b"pending").unwrap();
    let expected = rename_error(
        io::Error::from_raw_os_error(libc::EEXIST),
        &source,
        &destination,
    );
    assert_eq!(
        replace(&source, &destination).unwrap_err().error_bytes(),
        expected.error_bytes()
    );
    assert_eq!(fs::read(&source).unwrap(), b"pending");
    let same = rename_error(
        io::Error::from_raw_os_error(libc::EEXIST),
        &destination,
        &destination,
    );
    assert_eq!(
        replace(&destination, &destination)
            .unwrap_err()
            .error_bytes(),
        same.error_bytes()
    );
    let committed = write_json(&destination, b"{}").unwrap_err();
    assert!(committed.error_bytes().ends_with(b": file exists"));
    assert_eq!(
        fs::read_dir(root.path()).unwrap().count(),
        2,
        "failed commit must remove its temporary"
    );
    fs::remove_dir(&destination).unwrap();
    fs::write(&destination, b"previous").unwrap();
    replace(&source, &destination).unwrap();
    assert_eq!(fs::read(&destination).unwrap(), b"pending");
    assert!(!source.exists());
}
#[test]
fn filesystem_failures_and_owned_cleanup() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("nested");
    mkdir_all(&dir).unwrap();
    mkdir_all(&dir).unwrap();
    let file = dir.join("file");
    fs::write(&file, b"bytes").unwrap();
    assert!(
        mkdir_all(&file.join("deeper"))
            .unwrap_err()
            .to_string()
            .contains(if cfg!(windows) {
                "cannot find the path"
            } else {
                "not a directory"
            })
    );
    assert_eq!(read_json(&file).unwrap(), b"bytes");
    assert!(read_json(&dir).unwrap_err().to_string().contains("reading"));
    #[cfg(unix)]
    {
        let mut reader = read_output(&dir).unwrap();
        assert!(
            Error::from_io(reader.read(&mut [0; 8]).unwrap_err())
                .to_string()
                .contains("read")
        );
    }
    #[cfg(windows)]
    assert!(
        read_output(&dir)
            .err()
            .unwrap()
            .error_bytes()
            .ends_with(b"Access is denied.")
    );
    assert!(
        write_json(&dir.join("absent/meta.json"), b"{}")
            .unwrap_err()
            .is_missing()
    );
    assert!(
        write_json(&dir, b"{}")
            .unwrap_err()
            .to_string()
            .contains("committing")
    );
    assert_eq!(
        fs::read_dir(root.path()).unwrap().count(),
        1,
        "failed rename must remove its temporary"
    );
    assert!(dir_size(&file).is_err());
    assert_eq!(dir_size(&dir).unwrap(), 5);
    remove_all(&file).unwrap();
    remove_all(&file).unwrap();
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&dir, root.path().join("link")).unwrap();
        remove_all(&root.path().join("link")).unwrap();
        assert!(dir.exists());
    }
    remove_all(&dir).unwrap();
    assert!(!dir.exists());
    #[cfg(unix)]
    if !unsafe_is_root() {
        use std::os::unix::fs::PermissionsExt;
        let denied = root.path().join("denied");
        fs::create_dir(&denied).unwrap();
        fs::write(denied.join("file"), b"x").unwrap();
        fs::set_permissions(&denied, fs::Permissions::from_mode(0o0)).unwrap();
        let errors = (
            dir_size(&denied),
            write_json(&denied.join("meta.json"), b"{}"),
            remove_all(&denied.join("file")),
            remove_all(&denied),
        );
        fs::set_permissions(&denied, fs::Permissions::from_mode(0o700)).unwrap();
        assert!(errors.0.is_err() && errors.1.is_err() && errors.2.is_err() && errors.3.is_err());
    }
}
#[cfg(unix)]
fn unsafe_is_root() -> bool {
    // SAFETY: geteuid takes no pointers and has no preconditions.
    unsafe { libc::geteuid() == 0 }
}
