//! The local endpoint: how the engine's clients reach it when the engine runs as a process of
//! its own (Phase 7; docs/api.md, section 1.2; docs/security.md, section 6; docs/roadmap.md,
//! D116).
//!
//! On Windows the endpoint is a named pipe, on Linux and macOS a Unix domain socket. Whatever it
//! is, it belongs to the user who runs the engine and to nobody else: the pipe is created with a
//! security descriptor that grants that user alone, as the first instance of its name and with
//! remote clients rejected; the socket lives in a directory of mode 0700 with mode 0600. And
//! both ends check the other: the server reads whose process connected before it reads a byte,
//! and a client reads whose process serves before it speaks. A process of another user is
//! refused by the system and, if the system let it through, by the check.
//!
//! On Unix the check reads the credentials of the peer through tokio's `peer_cred`: Linux keeps
//! them with the socket (`SO_PEERCRED`) for as long as it lives; macOS answers `LOCAL_PEEREPID`,
//! which tokio asks first, only while the peer is still connected (`ENOTCONN` once it has closed;
//! the first run of the workflow on macOS, `4772c40`, found this). So a peer that closed before
//! this end looked at it cannot be checked, and is let through at neither end: the error says
//! `ConnectionAborted`, which tells it apart from a peer that was refused.
//!
//! Two doors (D116): one for the shell and the command-line client, whose sessions ask for their
//! role in the handshake, and one for the browser's bridge, which is given the role `browser`
//! and no other, by the way it came in. Each is a name of its own.
//!
//! What goes through a door is frames: four bytes of length, little-endian, then that many
//! bytes of UTF-8 JSON, an envelope of the protocol. A length beyond [`MAX_FRAME_BYTES`] ends
//! the connection; nothing of such a frame is read.
//!
//! A [`Connection`] is read and written through shared references, so that one task can read
//! what arrives while another writes: the readiness of the pipe or the socket is waited for,
//! and then as much as is ready is taken or given. One task reads at a time and one writes at a
//! time; a frame that two tasks read or wrote together would be cut in two.

use std::io;
use std::path::Path;

/// The largest frame, in bytes (docs/api.md, section 1.2). A larger length closes the connection.
pub const MAX_FRAME_BYTES: usize = 4 * 1024 * 1024;

/// The two doors of the engine: the one for the shell and the command-line client, and the one
/// for the browser's bridge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EndpointNames {
    pub main: String,
    pub browser: String,
}

/// The hash form of a run's folder, with which a test run's endpoint keeps apart from the
/// user's: twelve hexadecimal digits of a hash of the folder's path, as the program was given
/// it. The same folder gives the same suffix in every program of the run.
pub fn run_suffix(folder: &Path) -> String {
    const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0000_0100_0000_01b3;
    let mut hash = OFFSET;
    for byte in folder.as_os_str().as_encoded_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(PRIME);
    }
    format!("{:012x}", hash & 0xffff_ffff_ffff)
}

/// Whether `suffix` is of the form [`run_suffix`] makes: twelve hexadecimal digits, lower case.
pub fn is_run_suffix(suffix: &str) -> bool {
    suffix.len() == 12
        && suffix
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
}

/// The names of the two doors of the endpoint of `identifier`, for the user who runs this
/// program: with `run`, the suffix of a run that keeps to a folder of its own, the names are
/// that run's, and the user's shell and the run's engine never meet.
///
/// # Errors
///
/// If the identifier or the suffix hold anything but letters, digits, dots and hyphens, or on
/// Windows if the user's SID cannot be read.
pub fn endpoint_names(identifier: &str, run: Option<&str>) -> io::Result<EndpointNames> {
    let plain = |text: &str| {
        !text.is_empty()
            && text
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || character == '.' || character == '-')
    };
    if !plain(identifier) || run.is_some_and(|run| !is_run_suffix(run)) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "an endpoint is named by an identifier of letters, digits and dots, and a run's suffix of twelve hexadecimal digits",
        ));
    }
    let stem = match run {
        Some(run) => format!("{identifier}.{run}"),
        None => identifier.to_owned(),
    };
    names_of_this_system(&stem)
}

#[cfg(windows)]
fn names_of_this_system(stem: &str) -> io::Result<EndpointNames> {
    let sid = crate::windows::user_sid()?;
    let user = crate::windows::sid_text(&sid)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "the user's SID could not be read"))?;
    Ok(EndpointNames {
        main: format!(r"\\.\pipe\{stem}.{user}"),
        browser: format!(r"\\.\pipe\{stem}.browser.{user}"),
    })
}

#[cfg(unix)]
fn names_of_this_system(stem: &str) -> io::Result<EndpointNames> {
    use std::os::unix::fs::MetadataExt;

    // Under the runtime directory of the user where there is one (Linux); else, as sockets of a
    // user are kept on macOS, under `/tmp` in a folder named for the user's number. Either way
    // a directory of the endpoint's own, made with mode 0700 when it is bound.
    let folder = match std::env::var_os("XDG_RUNTIME_DIR")
        .map(std::path::PathBuf::from)
        .filter(|base| base.is_absolute())
    {
        Some(base) => base.join(stem),
        None => {
            let home = directories::BaseDirs::new()
                .map(|base| base.home_dir().to_path_buf())
                .ok_or_else(|| io::Error::other("the user's home folder is not known"))?;
            let user = std::fs::metadata(home)?.uid();
            std::path::PathBuf::from("/tmp").join(format!("{stem}.{user}"))
        }
    };
    let name = |file: &str| folder.join(file).to_string_lossy().into_owned();
    Ok(EndpointNames {
        main: name("main.sock"),
        browser: name("browser.sock"),
    })
}

/// A door of the engine, bound to its name: it gives one [`Connection`] for each client that
/// the checks let through.
pub struct Listener {
    inner: system::ListenerInner,
}

impl Listener {
    /// Binds `name` for the user who runs this program. A name that is already bound, by this
    /// program or another, is refused: there is one engine for a name.
    ///
    /// # Errors
    ///
    /// If the name is bound already (the kind is `AddrInUse`, on every system), or the system
    /// refuses the pipe or the socket.
    pub fn bind(name: &str) -> io::Result<Self> {
        Ok(Self {
            inner: system::ListenerInner::bind(name)?,
        })
    }

    /// Waits for the next client, checks that its process belongs to the user who runs this
    /// program, and hands over the connection.
    ///
    /// # Errors
    ///
    /// If the system fails the wait, or the client's process is not the user's: the connection
    /// is dropped then, and the caller waits for the next. `ConnectionAborted` where the client
    /// closed its connection before the door looked at it, which is no refusal: nothing was
    /// read of it, and the caller waits for the next as well.
    pub async fn accept(&mut self) -> io::Result<Connection> {
        self.inner.accept().await
    }

    /// The name this door is bound to.
    pub fn name(&self) -> &str {
        self.inner.name()
    }
}

/// Connects to the door `name` of an engine of the user who runs this program, and checks that
/// the process that serves it is the user's before anything is said.
///
/// # Errors
///
/// If nothing serves the name, the system refuses the connection, or the server's process is
/// not the user's. Where nothing serves the name the error's kind is `NotFound`, on every
/// system; where the server closed the connection before it could be checked, which an engine
/// on its way out does, the kind is `ConnectionAborted`.
pub async fn connect(name: &str) -> io::Result<Connection> {
    Ok(Connection {
        inner: system::ConnectionInner::connect(name).await?,
    })
}

/// One client's connection to a door, as a stream of frames.
pub struct Connection {
    inner: system::ConnectionInner,
}

impl Connection {
    /// Reads one frame: `None` at a clean end of the connection before a frame begins.
    ///
    /// # Errors
    ///
    /// If the connection ends inside a frame, a frame's length is beyond [`MAX_FRAME_BYTES`],
    /// or the system fails the read.
    pub async fn read_frame(&self) -> io::Result<Option<Vec<u8>>> {
        let mut length = [0_u8; 4];
        if !self.read_fully(&mut length).await? {
            return Ok(None);
        }
        let length = u32::from_le_bytes(length) as usize;
        if length > MAX_FRAME_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("a frame of {length} bytes is longer than the {MAX_FRAME_BYTES} the endpoint takes"),
            ));
        }
        let mut frame = vec![0_u8; length];
        if !self.read_fully(&mut frame).await? {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "the connection ended inside a frame",
            ));
        }
        Ok(Some(frame))
    }

    /// Writes one frame: its length, then its bytes, in one piece.
    ///
    /// # Errors
    ///
    /// If the frame is longer than [`MAX_FRAME_BYTES`], or the system fails the write.
    pub async fn write_frame(&self, frame: &[u8]) -> io::Result<()> {
        if frame.len() > MAX_FRAME_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!(
                    "a frame of {} bytes is longer than the {MAX_FRAME_BYTES} the endpoint takes",
                    frame.len()
                ),
            ));
        }
        let mut bytes = Vec::with_capacity(4 + frame.len());
        bytes.extend_from_slice(&(frame.len() as u32).to_le_bytes());
        bytes.extend_from_slice(frame);
        self.write_fully(&bytes).await
    }

    /// Writes bytes as they are, with no frame around them: for a test that writes what no
    /// frame may be, or plays a peer that goes inside a frame (the tests of the doors here and
    /// of the engine's endpoint, `service-host/tests/endpoint.rs`, which has the feature
    /// `testing`). The product's own clients write frames, and no program is built with it
    /// (the audit of `33642b1`).
    ///
    /// # Errors
    ///
    /// If the system fails the write.
    #[cfg(any(test, feature = "testing"))]
    pub async fn write_bytes(&self, bytes: &[u8]) -> io::Result<()> {
        self.write_fully(bytes).await
    }

    /// Fills `buffer` from the connection. `false` where the connection ended before the first
    /// byte; an error where it ended after it.
    async fn read_fully(&self, buffer: &mut [u8]) -> io::Result<bool> {
        let mut filled = 0;
        while filled < buffer.len() {
            self.inner.readable().await?;
            match self.inner.try_read(&mut buffer[filled..]) {
                Ok(0) => {
                    if filled == 0 {
                        return Ok(false);
                    }
                    return Err(io::Error::new(
                        io::ErrorKind::UnexpectedEof,
                        "the connection ended inside a frame",
                    ));
                }
                Ok(read) => filled += read,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
                Err(error) => return Err(error),
            }
        }
        Ok(true)
    }

    async fn write_fully(&self, mut bytes: &[u8]) -> io::Result<()> {
        while !bytes.is_empty() {
            self.inner.writable().await?;
            match self.inner.try_write(bytes) {
                Ok(0) => {
                    return Err(io::Error::new(
                        io::ErrorKind::WriteZero,
                        "the connection takes nothing",
                    ));
                }
                Ok(written) => bytes = &bytes[written..],
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
                Err(error) => return Err(error),
            }
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------------------------
// Windows: named pipes
// ---------------------------------------------------------------------------------------------

#[cfg(windows)]
mod system {
    use std::io;
    use std::os::windows::io::AsRawHandle;
    use std::time::{Duration, Instant};

    use tokio::net::windows::named_pipe::{
        ClientOptions, NamedPipeClient, NamedPipeServer, PipeMode, ServerOptions,
    };

    use crate::windows::{self, Descriptor};

    /// What the system says when every instance of a pipe is taken for the moment
    /// (`winerror.h`): the client waits a little and tries again. What it says when nothing
    /// serves the name is `ERROR_FILE_NOT_FOUND`, which the standard library reads as
    /// `NotFound`.
    const ERROR_PIPE_BUSY: i32 = 231;
    /// What the system says to a first instance of a pipe whose name is served already.
    const ERROR_ACCESS_DENIED: i32 = 5;
    /// How long a client keeps trying while every instance is taken. The engine makes the next
    /// instance the moment one is taken, so this is a moment's wait.
    const BUSY_PATIENCE: Duration = Duration::from_secs(2);

    /// The client asks for identification-level impersonation and nothing beyond it
    /// (`winnt.h`): the server may learn who it is and may not act as it.
    const SECURITY_IDENTIFICATION: u32 = 0x0001_0000;
    const SECURITY_SQOS_PRESENT: u32 = 0x0010_0000;

    pub(super) struct ListenerInner {
        name: String,
        descriptor: Descriptor,
        /// The user who runs this program, whom every client must be.
        user: Vec<u8>,
        /// The instance that waits for the next client, made ahead so that a client that comes
        /// between two accepts finds the pipe there. `None` only while the next is being made.
        waiting: Option<NamedPipeServer>,
    }

    impl ListenerInner {
        pub(super) fn bind(name: &str) -> io::Result<Self> {
            let user = windows::user_sid()?;
            let descriptor = windows::descriptor_for_one_user(&user)?;
            let first = instance_options(true);
            // A name that is served already is refused to a first instance with
            // `ERROR_ACCESS_DENIED`; it is reported by the kind every system reports it by.
            let waiting = windows::create_pipe_server(&first, name, &descriptor).map_err(|error| {
                if error.raw_os_error() == Some(ERROR_ACCESS_DENIED) {
                    io::Error::new(io::ErrorKind::AddrInUse, "the endpoint is served already")
                } else {
                    error
                }
            })?;
            Ok(Self {
                name: name.to_owned(),
                descriptor,
                user,
                waiting: Some(waiting),
            })
        }

        pub(super) async fn accept(&mut self) -> io::Result<super::Connection> {
            if self.waiting.is_none() {
                self.waiting = Some(windows::create_pipe_server(
                    &instance_options(false),
                    &self.name,
                    &self.descriptor,
                )?);
            }
            // The instance stays in its place while it waits: a wait that is given up leaves
            // the pipe there for the client that comes next.
            if let Some(server) = &self.waiting {
                server.connect().await?;
            }
            let Some(server) = self.waiting.take() else {
                return Err(io::Error::other("the instance of the pipe is gone"));
            };
            // The next instance is made before this one is answered: a client that comes
            // meanwhile finds a pipe to connect to.
            self.waiting =
                windows::create_pipe_server(&instance_options(false), &self.name, &self.descriptor).ok();
            let process = windows::pipe_client_process(server.as_raw_handle())?;
            let client = windows::user_sid_of_process(process)?;
            if client != self.user {
                // The system should never have let it through: the descriptor grants the user
                // alone. The connection is dropped with the instance.
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "a process of another user connected to the endpoint",
                ));
            }
            Ok(super::Connection {
                inner: ConnectionInner::Server(server),
            })
        }

        pub(super) fn name(&self) -> &str {
            &self.name
        }

        /// For a test: the door as if another user ran this program, while the pipe is still
        /// this user's, so that the test's own process is a process of another user to it.
        #[cfg(test)]
        pub(super) fn expect_another_user(&mut self) {
            self.user = another_user(&self.user);
        }
    }

    /// For a test: a SID that is not `user`'s, by the last byte of its last part.
    #[cfg(test)]
    pub(super) fn another_user(user: &[u8]) -> Vec<u8> {
        let mut another = user.to_vec();
        if let Some(last) = another.last_mut() {
            *last ^= 1;
        }
        another
    }

    /// For a test: the user who runs this program, as the checks compare it.
    #[cfg(test)]
    pub(super) fn own_user_for_a_test() -> io::Result<Vec<u8>> {
        windows::user_sid()
    }

    /// The options of an instance of the pipe: bytes both ways, remote clients rejected, and the
    /// first instance marked as such, so that a second server of the name is refused.
    fn instance_options(first: bool) -> ServerOptions {
        let mut options = ServerOptions::new();
        options
            .pipe_mode(PipeMode::Byte)
            .reject_remote_clients(true)
            .first_pipe_instance(first);
        options
    }

    pub(super) enum ConnectionInner {
        Server(NamedPipeServer),
        Client(NamedPipeClient),
    }

    impl ConnectionInner {
        pub(super) async fn connect(name: &str) -> io::Result<Self> {
            Self::connect_as(name, &windows::user_sid()?).await
        }

        /// Connects, and lets the connection through only if its server's process is `user`'s.
        pub(super) async fn connect_as(name: &str, user: &[u8]) -> io::Result<Self> {
            let began = Instant::now();
            let client = loop {
                let opened = ClientOptions::new()
                    .security_qos_flags(SECURITY_IDENTIFICATION | SECURITY_SQOS_PRESENT)
                    .open(name);
                match opened {
                    Ok(client) => break client,
                    Err(error)
                        if error.raw_os_error() == Some(ERROR_PIPE_BUSY)
                            && began.elapsed() < BUSY_PATIENCE =>
                    {
                        tokio::time::sleep(Duration::from_millis(20)).await;
                    }
                    Err(error) => return Err(error),
                }
            };
            let process = windows::pipe_server_process(client.as_raw_handle())?;
            let server = windows::user_sid_of_process(process)?;
            if server != user {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "the endpoint is served by a process of another user",
                ));
            }
            Ok(Self::Client(client))
        }

        pub(super) async fn readable(&self) -> io::Result<()> {
            match self {
                Self::Server(server) => server.readable().await,
                Self::Client(client) => client.readable().await,
            }
        }

        pub(super) fn try_read(&self, buffer: &mut [u8]) -> io::Result<usize> {
            match self {
                Self::Server(server) => server.try_read(buffer),
                Self::Client(client) => client.try_read(buffer),
            }
        }

        pub(super) async fn writable(&self) -> io::Result<()> {
            match self {
                Self::Server(server) => server.writable().await,
                Self::Client(client) => client.writable().await,
            }
        }

        pub(super) fn try_write(&self, bytes: &[u8]) -> io::Result<usize> {
            match self {
                Self::Server(server) => server.try_write(bytes),
                Self::Client(client) => client.try_write(bytes),
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Linux and macOS: Unix domain sockets
// ---------------------------------------------------------------------------------------------

#[cfg(unix)]
mod system {
    use std::fs::{File, OpenOptions, TryLockError};
    use std::io;
    use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
    use std::path::{Path, PathBuf};

    use tokio::net::{UnixListener, UnixStream};

    /// The user who runs this program: the owner of the user's home folder, which is how the
    /// endpoint is named as well. Read without a call to the system that has no safe form.
    fn own_user() -> io::Result<u32> {
        let home = directories::BaseDirs::new()
            .map(|base| base.home_dir().to_path_buf())
            .ok_or_else(|| io::Error::other("the user's home folder is not known"))?;
        Ok(std::fs::metadata(home)?.uid())
    }

    pub(super) struct ListenerInner {
        name: String,
        path: PathBuf,
        listener: UnixListener,
        /// The lock on the file beside the socket, held for as long as the door is bound: by
        /// it a second server of the name is refused. Let go of with the door.
        _lock: File,
        /// The user who runs this program, whom every client must be.
        user: u32,
    }

    impl ListenerInner {
        pub(super) fn bind(name: &str) -> io::Result<Self> {
            let path = PathBuf::from(name);
            let lock_path = path.with_extension("lock");
            let folder = path.parent().ok_or_else(|| {
                io::Error::new(io::ErrorKind::InvalidInput, "a socket is named in a folder")
            })?;
            // The folder of the endpoint, for the user alone. One that is there already is
            // held to the same mode.
            std::fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(folder)?;
            std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o700))?;
            let user = own_user()?;
            if std::fs::metadata(folder)?.uid() != user {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "the folder of the endpoint belongs to another user",
                ));
            }
            // One server for a name: the one that serves it holds the system's lock on a file
            // beside the socket (`main.lock` beside `main.sock`), as the engine holds the lock
            // of its data folder. A second server finds the lock taken and is refused at once,
            // without connecting to the first to find out: a connection made for that would
            // reach the first's `accept` as a client that says nothing. The system lets go of
            // the lock when its holder ends, in whatever way it ends, so the socket of a run
            // that ended without a word is one whose lock is free: a file that nothing serves,
            // which is taken away. The file of the lock stays, as the data folder's does; it
            // holds nothing.
            let lock = OpenOptions::new()
                .create(true)
                .truncate(false)
                .write(true)
                .mode(0o600)
                .open(&lock_path)?;
            std::fs::set_permissions(&lock_path, std::fs::Permissions::from_mode(0o600))?;
            match lock.try_lock() {
                Ok(()) => {}
                Err(TryLockError::WouldBlock) => {
                    return Err(io::Error::new(
                        io::ErrorKind::AddrInUse,
                        "the endpoint is served already",
                    ));
                }
                Err(TryLockError::Error(error)) => return Err(error),
            }
            if path.exists() {
                std::fs::remove_file(&path)?;
            }
            let listener = UnixListener::bind(&path)?;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
            Ok(Self {
                name: name.to_owned(),
                path,
                listener,
                _lock: lock,
                user,
            })
        }

        pub(super) async fn accept(&mut self) -> io::Result<super::Connection> {
            let (stream, _) = self.listener.accept().await?;
            // The credentials of the client, as the system recorded them when it connected.
            // On macOS they are read only while the client is still connected: one that closed
            // before the door looked at it is told apart from one that was refused, and let
            // through no more than it, since nothing of it was checked.
            let peer = stream.peer_cred().map_err(|error| {
                peer_gone(
                    error,
                    "the client closed its connection before the door looked at it",
                )
            })?;
            if peer.uid() != self.user {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "a process of another user connected to the endpoint",
                ));
            }
            Ok(super::Connection {
                inner: ConnectionInner { stream },
            })
        }

        pub(super) fn name(&self) -> &str {
            &self.name
        }

        /// For a test: the door as if another user ran this program, while the socket is still
        /// this user's, so that the test's own process is a process of another user to it.
        #[cfg(test)]
        pub(super) fn expect_another_user(&mut self) {
            self.user = another_user(&self.user);
        }
    }

    /// For a test: a user who is not `user`.
    #[cfg(test)]
    pub(super) fn another_user(user: &u32) -> u32 {
        user.wrapping_add(1)
    }

    /// For a test: the user who runs this program, as the checks compare it.
    #[cfg(test)]
    pub(super) fn own_user_for_a_test() -> io::Result<u32> {
        own_user()
    }

    /// The error of a credential check whose peer has gone: `NotConnected` from the system,
    /// which is what macOS says of a peer that closed before its credentials were read (the
    /// module's doc says why), becomes `ConnectionAborted` with `said`; anything else is
    /// passed on as it is.
    fn peer_gone(error: io::Error, said: &'static str) -> io::Error {
        if error.kind() == io::ErrorKind::NotConnected {
            io::Error::new(io::ErrorKind::ConnectionAborted, said)
        } else {
            error
        }
    }

    impl Drop for ListenerInner {
        fn drop(&mut self) {
            // The file of a socket outlives the socket; the door takes its name with it. The
            // lock is still held here, so no other server has put a socket of its own in its
            // place: the fields are let go of after this.
            let _ = std::fs::remove_file(&self.path);
        }
    }

    pub(super) struct ConnectionInner {
        stream: UnixStream,
    }

    impl ConnectionInner {
        pub(super) async fn connect(name: &str) -> io::Result<Self> {
            Self::connect_as(name, &own_user()?).await
        }

        /// Connects, and lets the connection through only if its server's process is `user`'s.
        pub(super) async fn connect_as(name: &str, user: &u32) -> io::Result<Self> {
            let path = Path::new(name);
            let stream = UnixStream::connect(path).await?;
            // The credentials of the server, which the system recorded when it began to listen.
            // A server that took the connection and closed it before this end looked (an engine
            // on its way out, or one that holds as many silent clients as it takes) cannot be
            // checked on macOS, and is not spoken to.
            let server = stream.peer_cred().map_err(|error| {
                peer_gone(
                    error,
                    "the endpoint closed the connection before its server was looked at",
                )
            })?;
            if server.uid() != *user {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "the endpoint is served by a process of another user",
                ));
            }
            Ok(Self { stream })
        }

        pub(super) async fn readable(&self) -> io::Result<()> {
            self.stream.readable().await
        }

        pub(super) fn try_read(&self, buffer: &mut [u8]) -> io::Result<usize> {
            self.stream.try_read(buffer)
        }

        pub(super) async fn writable(&self) -> io::Result<()> {
            self.stream.writable().await
        }

        pub(super) fn try_write(&self, bytes: &[u8]) -> io::Result<usize> {
            self.stream.try_write(bytes)
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn runtime() -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
    }

    /// Names of a test's own, apart from any engine of the user: the identifier of the tests
    /// and the suffix of a folder that is this test's alone.
    fn test_names(folder: &Path) -> EndpointNames {
        endpoint_names("test.packetloom.endpoint", Some(&run_suffix(folder))).unwrap()
    }

    #[test]
    fn a_runs_suffix_is_twelve_hexadecimal_digits_of_its_folder_and_nothing_else_passes_for_one() {
        let suffix = run_suffix(Path::new("C:/somewhere/desktop-runs/e2e-1234"));
        assert!(is_run_suffix(&suffix), "{suffix}");
        assert_eq!(
            suffix,
            run_suffix(Path::new("C:/somewhere/desktop-runs/e2e-1234"))
        );
        assert_ne!(
            suffix,
            run_suffix(Path::new("C:/somewhere/desktop-runs/e2e-1235"))
        );
        for wrong in [
            "",
            "abc",
            "0123456789abcdef",
            "0123456789AB",
            "0123456789ag",
            "../abcdef0123",
        ] {
            assert!(!is_run_suffix(wrong), "{wrong}");
        }
    }

    #[test]
    fn the_doors_are_named_by_the_identifier_the_run_and_the_user() {
        let plain = endpoint_names("in.example.app", None).unwrap();
        let of_a_run = endpoint_names("in.example.app", Some("0123456789ab")).unwrap();
        assert_ne!(plain.main, plain.browser);
        assert!(plain.main.contains("in.example.app"), "{}", plain.main);
        assert!(plain.browser.contains("browser"), "{}", plain.browser);
        assert!(
            of_a_run.main.contains("in.example.app.0123456789ab"),
            "{}",
            of_a_run.main
        );
        assert_ne!(plain.main, of_a_run.main);
        if cfg!(windows) {
            assert!(plain.main.starts_with(r"\\.\pipe\"), "{}", plain.main);
            assert!(plain.main.contains("S-1-5-"), "{}", plain.main);
        }
        for wrong in ["", "with space", "a/b", "a\\b"] {
            assert!(endpoint_names(wrong, None).is_err(), "{wrong}");
        }
        assert!(endpoint_names("in.example.app", Some("not-a-suffix")).is_err());
    }

    #[test]
    fn frames_cross_a_door_both_ways_and_what_is_beyond_a_frame_is_refused() {
        let folder = PathBuf::from(format!("test-endpoint-{}", std::process::id()));
        let names = test_names(&folder);
        runtime().block_on(async {
            let mut door = Listener::bind(&names.main).unwrap();
            assert_eq!(door.name(), names.main);
            // One engine for a name: a second server of it is refused, and told by the kind of
            // the error, without a connection to the first (which would reach its `accept`).
            let refused = match Listener::bind(&names.main) {
                Ok(_) => panic!("a second server of the name was let through"),
                Err(error) => error,
            };
            assert_eq!(refused.kind(), io::ErrorKind::AddrInUse, "{refused}");

            let serving = tokio::spawn(async move {
                let connection = door.accept().await.unwrap();
                let frame = connection.read_frame().await.unwrap().unwrap();
                assert_eq!(frame, b"{\"hello\":1}");
                connection.write_frame(b"{\"answer\":2}").await.unwrap();
                // A length beyond the largest frame ends the reading with an error, and nothing
                // of the frame is read: a door that took the length would wait for its bytes,
                // which never come.
                let beyond =
                    tokio::time::timeout(std::time::Duration::from_secs(10), connection.read_frame())
                        .await
                        .expect("a length beyond the largest frame was taken, and its bytes waited for");
                assert_eq!(beyond.unwrap_err().kind(), io::ErrorKind::InvalidData);
                door
            });

            let client = connect(&names.main).await.unwrap();
            client.write_frame(b"{\"hello\":1}").await.unwrap();
            assert_eq!(client.read_frame().await.unwrap().unwrap(), b"{\"answer\":2}");
            // A frame longer than the largest is refused before a byte of it is written.
            let too_long = vec![b'x'; MAX_FRAME_BYTES + 1];
            assert_eq!(
                client.write_frame(&too_long).await.unwrap_err().kind(),
                io::ErrorKind::InvalidInput
            );
            client
                .write_bytes(&((MAX_FRAME_BYTES as u32 + 1).to_le_bytes()))
                .await
                .unwrap();
            let door = serving.await.unwrap();
            drop(client);

            // A second client, after the first: the door serves one connection after another,
            // and a connection that ends cleanly before a frame reads as none.
            let mut door = door;
            let serving = tokio::spawn(async move {
                let connection = door.accept().await.unwrap();
                assert!(connection.read_frame().await.unwrap().is_none());
            });
            let client = connect(&names.main).await.unwrap();
            drop(client);
            serving.await.unwrap();
        });
        // Nothing serves the name once the door is gone, and the client is told so by the kind
        // of the error, on which the shell decides to start the engine.
        runtime().block_on(async {
            let nothing_serves = match connect(&names.main).await {
                Ok(_) => panic!("something serves the name of a door that is gone"),
                Err(error) => error,
            };
            assert_eq!(nothing_serves.kind(), io::ErrorKind::NotFound);
        });
    }

    #[test]
    fn a_connection_is_read_and_written_at_the_same_time_and_large_frames_arrive_whole() {
        let folder = PathBuf::from(format!("test-endpoint-both-ways-{}", std::process::id()));
        let names = test_names(&folder);
        runtime().block_on(async {
            let mut door = Listener::bind(&names.browser).unwrap();
            let serving = tokio::spawn(async move {
                let connection = std::sync::Arc::new(door.accept().await.unwrap());
                // Everything that arrives is sent back, by a task that reads while another
                // writes: the connection is shared between them.
                let reader = std::sync::Arc::clone(&connection);
                let (echo, mut echoes) = tokio::sync::mpsc::channel::<Vec<u8>>(4);
                let reading = tokio::spawn(async move {
                    while let Some(frame) = reader.read_frame().await.unwrap() {
                        echo.send(frame).await.unwrap();
                    }
                });
                while let Some(frame) = echoes.recv().await {
                    connection.write_frame(&frame).await.unwrap();
                }
                reading.await.unwrap();
            });
            let client = std::sync::Arc::new(connect(&names.browser).await.unwrap());
            // A frame of the largest size and a small one after it, sent before anything is
            // read back: the client writes and reads side by side as well.
            let large: Vec<u8> = (0..MAX_FRAME_BYTES).map(|index| (index % 251) as u8).collect();
            let writer = std::sync::Arc::clone(&client);
            let sent_large = large.clone();
            let writing = tokio::spawn(async move {
                writer.write_frame(&sent_large).await.unwrap();
                writer.write_frame(b"small").await.unwrap();
            });
            assert_eq!(client.read_frame().await.unwrap().unwrap(), large);
            assert_eq!(client.read_frame().await.unwrap().unwrap(), b"small");
            writing.await.unwrap();
            drop(client);
            serving.await.unwrap();
        });
    }

    #[test]
    fn a_client_of_another_user_is_refused_at_the_door() {
        let folder = PathBuf::from(format!("test-endpoint-another-client-{}", std::process::id()));
        let names = test_names(&folder);
        runtime().block_on(async {
            let mut door = Listener::bind(&names.main).unwrap();
            // The door as if another user ran this program: to it, this test's process is a
            // process of another user, as the system's descriptor would never let one through.
            door.inner.expect_another_user();
            let serving = tokio::spawn(async move { door.accept().await.map(|_| ()) });
            let client = connect(&names.main).await.unwrap();
            let refused = serving.await.unwrap().unwrap_err();
            assert_eq!(refused.kind(), io::ErrorKind::PermissionDenied, "{refused}");
            // The connection is dropped by the door, unread: nothing comes back on it.
            assert!(!matches!(client.read_frame().await, Ok(Some(_))));
        });
    }

    #[test]
    fn a_client_speaks_to_no_server_of_another_user() {
        let folder = PathBuf::from(format!("test-endpoint-another-server-{}", std::process::id()));
        let names = test_names(&folder);
        runtime().block_on(async {
            let mut door = Listener::bind(&names.main).unwrap();
            let serving = tokio::spawn(async move { (door.accept().await.map(|_| ()), door) });
            // A client that expects the server to be of another user than the one who runs it:
            // to that client, this test's door is a server of another user.
            let own = system::own_user_for_a_test().unwrap();
            let refused =
                match system::ConnectionInner::connect_as(&names.main, &system::another_user(&own)).await {
                    Ok(_) => panic!("a server of another user was spoken to"),
                    Err(error) => error,
                };
            assert_eq!(refused.kind(), io::ErrorKind::PermissionDenied, "{refused}");
            // The door takes the connection the client refused and closed. Linux keeps the
            // credentials of a peer that has gone, so the door lets the connection through, and
            // reads nothing of it; macOS does not, and the door says the client went before it
            // looked, which is no refusal (the module's doc says why).
            let (taken, mut door) = serving.await.unwrap();
            let went_before_the_look = taken
                .as_ref()
                .is_err_and(|error| error.kind() == io::ErrorKind::ConnectionAborted);
            assert!(taken.is_ok() || went_before_the_look, "{taken:?}");
            // The same door, to a client that expects this user, is let through. The door keeps
            // the connection until the client has closed it, as the engine keeps every
            // connection it accepts: a door that closed it at once would leave the client, on
            // macOS, with a server it cannot read in place of an answer.
            let serving = tokio::spawn(async move {
                let connection = door.accept().await?;
                connection.read_frame().await.map(|_| ())
            });
            let client = system::ConnectionInner::connect_as(&names.main, &own)
                .await
                .unwrap();
            drop(client);
            serving.await.unwrap().unwrap();
        });
    }

    /// A user as the language of `sddl.h` writes it: the SID, or the name it has for the two
    /// accounts of a machine that it names, its built-in administrator (`LA`, the account of the
    /// workflow's runners) and its guest (`LG`).
    #[cfg(windows)]
    fn as_sddl_writes(sid: &str) -> String {
        if sid.starts_with("S-1-5-21-") && sid.ends_with("-500") {
            "LA".to_owned()
        } else if sid.starts_with("S-1-5-21-") && sid.ends_with("-501") {
            "LG".to_owned()
        } else {
            sid.to_owned()
        }
    }

    /// The descriptor of each door, as Windows reads it back from the pipe: the user who runs
    /// the program may do everything, nobody else anything, and the list is protected from what
    /// a container would add. A pipe made with the default descriptor grants more: on this
    /// system every user may read it, the anonymous logon among them.
    #[cfg(windows)]
    #[test]
    fn each_door_is_a_pipe_whose_descriptor_grants_the_user_alone() {
        let folder = PathBuf::from(format!("test-endpoint-descriptor-{}", std::process::id()));
        let names = test_names(&folder);
        let user = as_sddl_writes(&crate::windows::sid_text(&crate::windows::user_sid().unwrap()).unwrap());
        runtime().block_on(async {
            for name in [names.main.clone(), names.browser.clone()] {
                let mut door = Listener::bind(&name).unwrap();
                // The reader connects to the door to ask; the door lets it through, as the
                // user's own process.
                let serving = tokio::spawn(async move {
                    let _ = door.accept().await;
                });
                let asked = name.clone();
                let said =
                    tokio::task::spawn_blocking(move || crate::processes::pipe_descriptor_for_a_test(&asked))
                        .await
                        .unwrap()
                        .unwrap();
                assert_eq!(said, format!("D:P(A;;FA;;;{user})"), "{name}");
                serving.await.unwrap();
            }
        });
    }
}
