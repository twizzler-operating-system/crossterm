use std::io;

#[cfg(feature = "libc")]
use libc::size_t;
#[cfg(not(feature = "libc"))]
use rustix::fd::{AsFd, AsRawFd, BorrowedFd, OwnedFd, RawFd};
#[cfg(feature = "libc")]
use std::{
    fs,
    marker::PhantomData,
    os::fd::{
        IntoRawFd, RawFd, AsRawFd,
    },
};

/// A file descriptor wrapper.
///
/// It allows to retrieve raw file descriptor, write to the file descriptor and
/// mainly it closes the file descriptor once dropped.
#[derive(Debug)]
#[cfg(feature = "libc")]
pub struct FileDesc<'a> {
    fd: RawFd,
    close_on_drop: bool,
    phantom: PhantomData<&'a ()>,
}

#[cfg(not(feature = "libc"))]
pub enum FileDesc<'a> {
    Owned(OwnedFd),
    Borrowed(BorrowedFd<'a>),
}

#[cfg(feature = "libc")]
impl FileDesc<'_> {
    /// Constructs a new `FileDesc` with the given `RawFd`.
    ///
    /// # Arguments
    ///
    /// * `fd` - raw file descriptor
    /// * `close_on_drop` - specify if the raw file descriptor should be closed once the `FileDesc` is dropped
    pub fn new(fd: RawFd, close_on_drop: bool) -> FileDesc<'static> {
        FileDesc {
            fd,
            close_on_drop,
            phantom: PhantomData,
        }
    }

    pub fn read(&self, buffer: &mut [u8]) -> io::Result<usize> {
        let result = unsafe {
            libc::read(
                self.fd,
                buffer.as_mut_ptr() as *mut libc::c_void,
                buffer.len() as size_t,
            )
        };

        if result < 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(result as usize)
        }
    }

    /// Returns the underlying file descriptor.
    pub fn raw_fd(&self) -> RawFd {
        self.fd
    }
}

#[cfg(not(feature = "libc"))]
impl FileDesc<'_> {
    pub fn read(&self, buffer: &mut [u8]) -> io::Result<usize> {
        let fd = match self {
            FileDesc::Owned(fd) => fd.as_fd(),
            FileDesc::Borrowed(fd) => fd.as_fd(),
        };
        let result = rustix::io::read(fd, buffer)?;
        Ok(result)
    }

    pub fn raw_fd(&self) -> RawFd {
        match self {
            FileDesc::Owned(fd) => fd.as_raw_fd(),
            FileDesc::Borrowed(fd) => fd.as_raw_fd(),
        }
    }
}

#[cfg(feature = "libc")]
impl Drop for FileDesc<'_> {
    fn drop(&mut self) {
        if self.close_on_drop {
            // Note that errors are ignored when closing a file descriptor. The
            // reason for this is that if an error occurs we don't actually know if
            // the file descriptor was closed or not, and if we retried (for
            // something like EINTR), we might close another valid file descriptor
            // opened after we closed ours.
            let _ = unsafe { libc::close(self.fd) };
        }
    }
}

impl AsRawFd for FileDesc<'_> {
    fn as_raw_fd(&self) -> RawFd {
        self.raw_fd()
    }
}

#[cfg(not(feature = "libc"))]
impl AsFd for FileDesc<'_> {
    fn as_fd(&self) -> BorrowedFd<'_> {
        match self {
            FileDesc::Owned(fd) => fd.as_fd(),
            FileDesc::Borrowed(fd) => fd.as_fd(),
        }
    }
}

#[cfg(feature = "libc")]
/// Creates a file descriptor pointing to the standard input, `/dev/tty`, or — where there is no
/// controlling-terminal device, as on Twizzler — whichever output descriptor is still a terminal.
pub fn tty_fd() -> io::Result<FileDesc<'static>> {
    if unsafe { libc::isatty(libc::STDIN_FILENO) == 1 } {
        return Ok(FileDesc::new(libc::STDIN_FILENO, false));
    }

    if let Ok(file) = fs::OpenOptions::new().read(true).write(true).open("/dev/tty") {
        return Ok(FileDesc::new(file.into_raw_fd(), true));
    }

    // Stdin was redirected and there is no `/dev/tty` to fall back on. An output descriptor still
    // pointing at the terminal is enough to drive termios and to read the terminal's replies, so
    // use it rather than failing raw mode and event reading outright.
    for fd in [libc::STDOUT_FILENO, libc::STDERR_FILENO] {
        if unsafe { libc::isatty(fd) == 1 } {
            return Ok(FileDesc::new(fd, false));
        }
    }

    Err(io::Error::new(
        io::ErrorKind::NotFound,
        "no terminal descriptor available",
    ))
}

#[cfg(not(feature = "libc"))]
/// Creates a file descriptor pointing to the standard input, `/dev/tty`, or — where there is no
/// controlling-terminal device, as on Twizzler — whichever output descriptor is still a terminal.
pub fn tty_fd() -> io::Result<FileDesc<'static>> {
    use std::fs::File;

    let stdin = rustix::stdio::stdin();
    if rustix::termios::isatty(stdin) {
        return Ok(FileDesc::Borrowed(stdin));
    }

    if let Ok(dev_tty) = File::options().read(true).write(true).open("/dev/tty") {
        return Ok(FileDesc::Owned(dev_tty.into()));
    }

    // See the `libc` variant above: an output descriptor still on the terminal beats failing.
    for fd in [rustix::stdio::stdout(), rustix::stdio::stderr()] {
        if rustix::termios::isatty(fd) {
            return Ok(FileDesc::Borrowed(fd));
        }
    }

    Err(io::Error::new(
        io::ErrorKind::NotFound,
        "no terminal descriptor available",
    ))
}
