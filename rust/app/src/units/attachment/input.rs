//! Terminal input that can be stopped before the foreground command returns.

pub enum Event {
    Data(Vec<u8>),
    End,
    Closed,
}

#[cfg(unix)]
mod native {
    use super::Event;
    use std::{
        fs::File,
        io::{self, Read},
        os::fd::{AsFd, AsRawFd, RawFd},
    };
    use tokio::io::unix::AsyncFd;

    struct Terminal {
        file: File,
        flags: i32,
    }

    impl AsRawFd for Terminal {
        fn as_raw_fd(&self) -> RawFd {
            self.file.as_raw_fd()
        }
    }

    impl Drop for Terminal {
        fn drop(&mut self) {
            // SAFETY: the duplicate is still owned here. O_NONBLOCK belongs to
            // the shared open-file description, so restore it before closing.
            unsafe {
                libc::fcntl(self.as_raw_fd(), libc::F_SETFL, self.flags);
            }
        }
    }

    pub struct Input {
        terminal: AsyncFd<Terminal>,
        ended: bool,
    }

    impl Input {
        pub fn new() -> io::Result<Self> {
            let file = File::from(io::stdin().as_fd().try_clone_to_owned()?);
            // SAFETY: File owns this descriptor; F_GETFL takes no third value.
            let flags = unsafe { libc::fcntl(file.as_raw_fd(), libc::F_GETFL) };
            if flags == -1 {
                return Err(io::Error::last_os_error());
            }
            let terminal = Terminal { file, flags };
            // SAFETY: the original flags are retained and restored by Drop.
            if unsafe {
                libc::fcntl(
                    terminal.as_raw_fd(),
                    libc::F_SETFL,
                    flags | libc::O_NONBLOCK,
                )
            } == -1
            {
                return Err(io::Error::last_os_error());
            }
            // SAFETY: Terminal owns its File and always returns that descriptor;
            // it remains open until AsyncFd releases the owned Terminal.
            let terminal = unsafe { AsyncFd::register(terminal) }.map_err(io::Error::from)?;
            Ok(Self {
                terminal,
                ended: false,
            })
        }

        pub async fn next(&mut self) -> Event {
            let mut bytes = vec![0; 4096];
            loop {
                let mut ready = match self.terminal.readable().await {
                    Ok(ready) => ready,
                    Err(_) => return Event::Closed,
                };
                match ready.try_io(|terminal| (&terminal.get_ref().file).read(&mut bytes)) {
                    Ok(Ok(0)) => {
                        // Canonical terminal EOF is recoverable. Clear this
                        // readiness before waiting for the next input event.
                        ready.clear_ready();
                        if self.ended {
                            return Event::Closed;
                        }
                        self.ended = true;
                        return Event::End;
                    }
                    Ok(Ok(count)) => {
                        self.ended = false;
                        bytes.truncate(count);
                        return Event::Data(bytes);
                    }
                    Ok(Err(error)) if error.kind() == io::ErrorKind::Interrupted => continue,
                    Ok(Err(_)) => return Event::Closed,
                    Err(_) => continue,
                }
            }
        }
    }
}

#[cfg(windows)]
mod native {
    use super::Event;
    use std::{
        fs::File,
        io::{self, Read},
        os::windows::io::{AsHandle, AsRawHandle},
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        },
        thread::{self, JoinHandle},
        time::Duration,
    };
    use tokio::sync::mpsc;
    use windows_sys::Win32::System::IO::CancelSynchronousIo;

    pub struct Input {
        receiver: mpsc::Receiver<Event>,
        stop: Arc<AtomicBool>,
        worker: Option<JoinHandle<()>>,
    }

    impl Input {
        pub fn new() -> io::Result<Self> {
            let mut file = File::from(io::stdin().as_handle().try_clone_to_owned()?);
            let (sender, receiver) = mpsc::channel(super::super::BACKLOG);
            let stop = Arc::new(AtomicBool::new(false));
            let worker_stop = stop.clone();
            let worker = thread::Builder::new()
                .name("task-terminal-input".into())
                .spawn(move || {
                    let mut ended = false;
                    while !worker_stop.load(Ordering::Acquire) {
                        let mut bytes = vec![0; 4096];
                        let event = match file.read(&mut bytes) {
                            Ok(0) if ended => break,
                            Ok(0) => {
                                ended = true;
                                Event::End
                            }
                            Ok(count) => {
                                ended = false;
                                bytes.truncate(count);
                                Event::Data(bytes)
                            }
                            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                            Err(_) => break,
                        };
                        if sender.blocking_send(event).is_err() {
                            break;
                        }
                    }
                })?;
            Ok(Self {
                receiver,
                stop,
                worker: Some(worker),
            })
        }

        pub async fn next(&mut self) -> Event {
            self.receiver.recv().await.unwrap_or(Event::Closed)
        }
    }

    impl Drop for Input {
        fn drop(&mut self) {
            self.receiver.close(); // Release a blocked bounded-channel sender.
            self.stop.store(true, Ordering::Release);
            if let Some(worker) = self.worker.take() {
                while !worker.is_finished() {
                    // SAFETY: this is the owned live worker's thread handle.
                    // Retry across the race between its stop check and ReadFile:
                    // ERROR_NOT_FOUND can mean the read has not started yet.
                    unsafe {
                        CancelSynchronousIo(worker.as_raw_handle());
                    }
                    thread::sleep(Duration::from_millis(1));
                }
                let _ = worker.join();
            }
        }
    }
}

pub use native::Input;
