//! Sockets for the test server, the test proxy and the catch-all listener.
//!
//! This is the only file of the crate that names a socket type, and it is on the short list of lint
//! exceptions that `cargo xtask check-architecture` verifies. Nothing here is part of a product
//! build, and every listener is bound to the loopback interface: the tests never accept a
//! connection from another machine and never open one to it. The one thing here that connects by
//! itself, for the test proxy on its way to a source, refuses every address that is not a loopback
//! address.
#![allow(clippy::disallowed_types)]

use std::io::{self, Read, Write};
use std::net::{IpAddr, Ipv4Addr, Shutdown, SocketAddr};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio_rustls::TlsAcceptor;
use tokio_rustls::server::TlsStream;

/// A listening socket on the loopback interface, on a port the system chooses.
pub struct LoopbackListener {
    listener: TcpListener,
    address: SocketAddr,
}

impl LoopbackListener {
    /// Listens on `127.0.0.1`.
    ///
    /// # Errors
    ///
    /// If the socket cannot be bound.
    pub async fn bind() -> io::Result<Self> {
        Self::bind_at(IpAddr::V4(Ipv4Addr::LOCALHOST)).await
    }

    /// Listens on a loopback address of the caller's choice, for example `::1`, on a port the
    /// system gives nobody (Phase 11, subphase 11D; docs/roadmap.md, section 2.1, the row of
    /// the port a server of the tests can lose): one of the ports [`unused_port`] draws from,
    /// which no system hands to a socket that asks for any port. A server or a proxy that stops
    /// listening for a while and takes its port up again ([`LoopbackListener::bind_exactly`])
    /// cannot find it given to a listener of another test meanwhile, since every listener of
    /// the tests is given its port here, each a different one, and the system gives none of
    /// them out by itself.
    ///
    /// # Errors
    ///
    /// If the address is not a loopback address, or none of the ports can be bound.
    pub async fn bind_at(address: IpAddr) -> io::Result<Self> {
        if !address.is_loopback() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "the test server listens on the loopback interface only",
            ));
        }
        let mut refused = None;
        for port in ports_nobody_is_given() {
            match TcpListener::bind(SocketAddr::new(address, port)).await {
                Ok(listener) => {
                    let address = listener.local_addr()?;
                    return Ok(Self { listener, address });
                }
                Err(error) => refused = Some(error),
            }
        }
        Err(refused.unwrap_or_else(|| {
            io::Error::new(
                io::ErrorKind::AddrInUse,
                "every port that the system chooses for nobody is listened on",
            )
        }))
    }

    /// Listens on exactly that address and port: for a server that stopped listening for a while
    /// and takes the same port up again. Connections it accepted earlier may still be open.
    ///
    /// # Errors
    ///
    /// If the address is not a loopback address, or the socket cannot be bound.
    pub async fn bind_exactly(address: SocketAddr) -> io::Result<Self> {
        if !address.ip().is_loopback() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "the test server listens on the loopback interface only",
            ));
        }
        let listener = TcpListener::bind(address).await?;
        let address = listener.local_addr()?;
        Ok(Self { listener, address })
    }

    pub const fn address(&self) -> SocketAddr {
        self.address
    }

    /// Waits for the next connection.
    ///
    /// # Errors
    ///
    /// If accepting fails.
    pub async fn accept(&self) -> io::Result<Connection> {
        let (stream, peer) = self.listener.accept().await?;
        send_small_writes_at_once(&stream);
        Ok(Connection {
            stream: Stream::Plain(stream),
            peer,
        })
    }
}

/// Asks that small writes, such as the head of a response, are sent at once.
///
/// The answer is not looked at. macOS refuses the setting, with "invalid argument", for a
/// connection that the other side has already reset. Such a connection was made all the same,
/// and whoever asked for it has to be shown its end, at the next read or write, and not be told
/// that it never was: the side that reset it has counted a connection.
fn send_small_writes_at_once(stream: &TcpStream) {
    let _ = stream.set_nodelay(true);
}

/// The first of the ports [`unused_port`] hands out, and how many of them there are.
///
/// No system gives one of them to a socket that asks for any port: as they are installed,
/// Windows and macOS choose such a port from 49152 on, and Linux from 32768 on. A test below
/// holds that against the system it runs on.
const FIRST_PORT_NOBODY_IS_GIVEN: u16 = 20_000;
const PORTS_NOBODY_IS_GIVEN: u16 = 10_000;

/// How many ports this process has been handed as unused.
static UNUSED_PORTS_HANDED_OUT: AtomicU32 = AtomicU32::new(0);

/// The ports the system chooses for nobody, each handed out once before any is handed out
/// twice: for a port that is to stay closed ([`unused_port`]) and, since Phase 11, subphase
/// 11D, for every listener of the tests ([`LoopbackListener::bind_at`]), from one count, so
/// that a port handed out as closed is not given to a listener until the count has gone round.
/// Two test programs that run at the same time do not go through the ports from the same one.
fn ports_nobody_is_given() -> impl Iterator<Item = u16> {
    let ports = u32::from(PORTS_NOBODY_IS_GIVEN);
    let begins_at = std::process::id().wrapping_mul(257) % ports;
    (0..PORTS_NOBODY_IS_GIVEN).map(move |_| {
        let handed_out = UNUSED_PORTS_HANDED_OUT.fetch_add(1, Ordering::Relaxed);
        let place = (begins_at + handed_out % ports) % ports;
        FIRST_PORT_NOBODY_IS_GIVEN + u16::try_from(place).unwrap_or_default()
    })
}

/// A port on `127.0.0.1` on which nothing listens: connecting to it is refused.
///
/// It is a port the system chooses for nobody, so that it stays closed for as long as a test
/// counts on that. This function once asked for any port, let it go, and handed it out, and
/// one day the system gave that port to the proxy of another test while the test that had
/// asked was still connecting to it: one test was answered where it was to be refused, and the
/// other counted a connection it had not made.
///
/// Each call hands out another port, and one on which this process could listen for a moment,
/// so that nobody else listened on it then. What is left is a program that asks for exactly this
/// port before the test is done with it. The listeners of the tests draw from the same ports
/// and the same count ([`LoopbackListener::bind_at`]), so none of them is given a port that was
/// handed out as closed.
///
/// # Errors
///
/// If none of the ports can be listened on.
pub fn unused_port() -> io::Result<u16> {
    for port in ports_nobody_is_given() {
        if std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, port)).is_ok() {
            return Ok(port);
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AddrInUse,
        "every port that the system chooses for nobody is listened on",
    ))
}

enum Stream {
    Plain(TcpStream),
    Tls(Box<TlsStream<TcpStream>>),
}

/// One accepted connection, with or without TLS.
pub struct Connection {
    stream: Stream,
    peer: SocketAddr,
}

impl Connection {
    /// Opens a connection to `address`, as the test proxy does on its way to a source. The
    /// address must be on the loopback interface: nothing in the tests connects anywhere else,
    /// whatever a client asks a proxy for.
    ///
    /// # Errors
    ///
    /// If the address is not a loopback address, or the connection fails or takes longer than
    /// ten seconds. A failure that says "connection reset" is one of a connection that was made:
    /// Linux reports it when the other side took the connection and aborted it before this side
    /// had looked at it. Other systems return such a connection as made, and its end shows at
    /// the first read or write.
    pub async fn open(address: SocketAddr) -> io::Result<Self> {
        if !address.ip().is_loopback() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "the test proxy connects to the loopback interface only",
            ));
        }
        let stream = tokio::time::timeout(Duration::from_secs(10), TcpStream::connect(address))
            .await
            .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "the source did not answer"))??;
        send_small_writes_at_once(&stream);
        Ok(Self {
            stream: Stream::Plain(stream),
            peer: address,
        })
    }

    pub const fn peer(&self) -> SocketAddr {
        self.peer
    }

    /// Performs the server side of a TLS handshake on a connection that has none yet.
    ///
    /// # Errors
    ///
    /// If the handshake fails, which is what happens when the client rejects the certificate.
    pub async fn secure(self, acceptor: &TlsAcceptor) -> io::Result<Self> {
        match self.stream {
            Stream::Plain(stream) => {
                let stream = acceptor.accept(stream).await?;
                Ok(Self {
                    stream: Stream::Tls(Box::new(stream)),
                    peer: self.peer,
                })
            }
            Stream::Tls(_) => Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "the connection is already secured",
            )),
        }
    }

    /// Reads what has arrived, up to the length of `buffer`. Zero means the peer closed.
    ///
    /// # Errors
    ///
    /// If the connection fails.
    pub async fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        match &mut self.stream {
            Stream::Plain(stream) => stream.read(buffer).await,
            Stream::Tls(stream) => stream.read(buffer).await,
        }
    }

    /// Writes all of `bytes`, and over TLS hands them to the socket as well before it returns. A
    /// TLS stream keeps the end of what it was given when the socket takes no more at that
    /// moment, until it is written to again or flushed: a peer that reads slowly and then waits
    /// for the end of an answer would wait for good.
    ///
    /// # Errors
    ///
    /// If the connection fails.
    pub async fn write_all(&mut self, bytes: &[u8]) -> io::Result<()> {
        match &mut self.stream {
            Stream::Plain(stream) => stream.write_all(bytes).await,
            Stream::Tls(stream) => {
                stream.write_all(bytes).await?;
                stream.flush().await
            }
        }
    }

    /// # Errors
    ///
    /// If the connection fails.
    pub async fn flush(&mut self) -> io::Result<()> {
        match &mut self.stream {
            Stream::Plain(stream) => stream.flush().await,
            Stream::Tls(stream) => stream.flush().await,
        }
    }

    /// Completes when the peer has closed or reset the connection.
    ///
    /// For the time between a request and the end of its answer, in which a client has nothing to
    /// say. On a plain connection, bytes that arrive in that time are a request sent early and not
    /// an end, and the wait then never completes. Over TLS the one thing a client sends in that
    /// time is the notice that it is leaving, so anything that arrives counts as the end.
    pub async fn peer_gone(&self) {
        let (stream, secured) = match &self.stream {
            Stream::Plain(stream) => (stream, false),
            Stream::Tls(stream) => (stream.get_ref().0, true),
        };
        let mut byte = [0_u8; 1];
        match stream.peek(&mut byte).await {
            Ok(count) if count > 0 && !secured => std::future::pending().await,
            _ => {}
        }
    }

    /// Completes when the peer has aborted the connection. A peer that closes in an orderly way
    /// or that sends something has not, and the wait then never completes.
    pub async fn peer_aborted(&self) {
        let stream = match &self.stream {
            Stream::Plain(stream) => stream,
            Stream::Tls(stream) => stream.get_ref().0,
        };
        let mut byte = [0_u8; 1];
        if stream.peek(&mut byte).await.is_ok() {
            std::future::pending::<()>().await;
        }
    }

    /// Whether the peer is known to have closed or reset the connection, without waiting.
    pub async fn peer_is_gone(&self) -> bool {
        tokio::select! {
            biased;
            () = self.peer_gone() => true,
            () = std::future::ready(()) => false,
        }
    }

    /// Says that nothing more will be sent, and keeps reading: what one side of a relay does
    /// when the other side has finished. Everything written before is delivered first.
    pub async fn finish_sending(&mut self) {
        let _ = match &mut self.stream {
            Stream::Plain(stream) => stream.shutdown().await,
            Stream::Tls(stream) => stream.shutdown().await,
        };
    }

    /// Closes the connection in an orderly way: everything written is delivered first.
    pub async fn close(mut self) {
        let _ = match &mut self.stream {
            Stream::Plain(stream) => stream.shutdown().await,
            Stream::Tls(stream) => stream.shutdown().await,
        };
    }

    /// Aborts the connection: the peer sees a reset, not an orderly end.
    pub fn reset(self) {
        let stream = match &self.stream {
            Stream::Plain(stream) => stream,
            Stream::Tls(stream) => stream.get_ref().0,
        };
        // With a linger time of zero, closing discards unsent data and sends a reset.
        let _ = stream.set_zero_linger();
        drop(self);
    }
}

/// A plain, blocking client for the tests of the test server itself, and for measuring how fast
/// the server can send when nothing but a socket reads from it.
pub struct RawClient {
    stream: std::net::TcpStream,
}

impl RawClient {
    /// # Errors
    ///
    /// If the address is not a loopback address or the connection fails.
    pub fn connect(address: SocketAddr) -> io::Result<Self> {
        if !address.ip().is_loopback() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "the raw client connects to the loopback interface only",
            ));
        }
        let stream = std::net::TcpStream::connect_timeout(&address, Duration::from_secs(10))?;
        stream.set_read_timeout(Some(Duration::from_secs(20)))?;
        // As `send_small_writes_at_once` does, and for its reason: a server that resets the
        // connection at once is one this client is there to look at.
        let _ = stream.set_nodelay(true);
        Ok(Self { stream })
    }

    /// # Errors
    ///
    /// If the connection fails.
    pub fn send(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.stream.write_all(bytes)?;
        self.stream.flush()
    }

    /// Reads up to and including the blank line that ends a response head.
    ///
    /// # Errors
    ///
    /// If the connection ends or fails first.
    pub fn read_head(&mut self) -> io::Result<String> {
        let mut head = Vec::new();
        let mut byte = [0_u8; 1];
        while !head.ends_with(b"\r\n\r\n") {
            if self.stream.read(&mut byte)? == 0 {
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "the connection ended inside the response head",
                ));
            }
            head.push(byte[0]);
        }
        Ok(String::from_utf8_lossy(&head).into_owned())
    }

    /// # Errors
    ///
    /// If the connection ends or fails before `count` bytes arrived.
    pub fn read_exact(&mut self, count: usize) -> io::Result<Vec<u8>> {
        let mut bytes = vec![0; count];
        self.stream.read_exact(&mut bytes)?;
        Ok(bytes)
    }

    /// Reads until the peer closes. A reset is an error; the bytes that arrived before it are lost
    /// to the caller, as they would be to any client.
    ///
    /// # Errors
    ///
    /// If the connection fails.
    pub fn read_until_closed(&mut self) -> io::Result<Vec<u8>> {
        let mut bytes = Vec::new();
        self.stream.read_to_end(&mut bytes)?;
        Ok(bytes)
    }

    /// Reads and discards until the peer closes or `limit` bytes have arrived, and returns how many
    /// bytes that was.
    ///
    /// # Errors
    ///
    /// If the connection fails.
    pub fn discard(&mut self, limit: u64) -> io::Result<u64> {
        let mut buffer = vec![0_u8; 1024 * 1024];
        let mut total = 0_u64;
        while total < limit {
            let wanted = (limit - total).min(buffer.len() as u64) as usize;
            let count = self.stream.read(&mut buffer[..wanted])?;
            if count == 0 {
                break;
            }
            total += count as u64;
        }
        Ok(total)
    }

    /// Whether the peer has closed or reset the connection, waiting at most `patience` to find out.
    pub fn is_closed_within(&mut self, patience: Duration) -> bool {
        let _ = self.stream.set_read_timeout(Some(patience));
        let mut byte = [0_u8; 1];
        match self.stream.read(&mut byte) {
            Ok(0) => true,
            Ok(_) => false,
            Err(error) => !matches!(error.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut),
        }
    }

    /// Stops sending, as a client does that has nothing more to say.
    pub fn finish_sending(&mut self) {
        let _ = self.stream.shutdown(Shutdown::Write);
    }

    /// Completes a TLS handshake on this connection, with whatever has been said on it so far
    /// left as it is: what a client does when a proxy has opened a tunnel for it.
    ///
    /// # Errors
    ///
    /// If the handshake fails, or the certificate that arrives does not lead to one of `trusted`
    /// for `server_name`.
    pub fn secure(self, server_name: &str, trusted: &[Vec<u8>]) -> io::Result<RawTlsClient> {
        RawTlsClient::over(Box::new(self.stream), server_name, trusted)
    }
}

/// What a TLS client of the tests runs over: a socket, or the stream of another TLS client.
trait Transport: Read + Write + Send {}

impl<T: Read + Write + Send> Transport for T {}

/// A blocking TLS client for the tests of the test server itself. It trusts exactly the
/// certificates it is given and nothing else: not the system's list, and no built-in one.
pub struct RawTlsClient {
    stream: rustls::StreamOwned<rustls::ClientConnection, Box<dyn Transport>>,
}

impl RawTlsClient {
    /// Connects and completes the handshake.
    ///
    /// # Errors
    ///
    /// If the address is not a loopback address, the connection fails, or the server's certificate
    /// does not lead to one of `trusted` for `server_name`.
    pub fn connect(address: SocketAddr, server_name: &str, trusted: &[Vec<u8>]) -> io::Result<Self> {
        RawClient::connect(address)?.secure(server_name, trusted)
    }

    /// Completes a second TLS handshake inside this connection: what a client does when a proxy
    /// that is itself reached over TLS has opened a tunnel to a source that speaks TLS.
    ///
    /// # Errors
    ///
    /// If the handshake fails, or the certificate that arrives does not lead to one of `trusted`
    /// for `server_name`.
    pub fn secure(self, server_name: &str, trusted: &[Vec<u8>]) -> io::Result<Self> {
        Self::over(Box::new(self.stream), server_name, trusted)
    }

    /// The client side of a TLS handshake over `plain`.
    fn over(plain: Box<dyn Transport>, server_name: &str, trusted: &[Vec<u8>]) -> io::Result<Self> {
        let invalid = |error: String| io::Error::new(io::ErrorKind::InvalidInput, error);

        let mut roots = rustls::RootCertStore::empty();
        for certificate in trusted {
            roots
                .add(rustls::pki_types::CertificateDer::from(certificate.clone()))
                .map_err(|error| invalid(error.to_string()))?;
        }
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let configuration = rustls::ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(|error| invalid(error.to_string()))?
            .with_root_certificates(roots)
            .with_no_client_auth();
        let name = rustls::pki_types::ServerName::try_from(server_name.to_owned())
            .map_err(|error| invalid(error.to_string()))?;
        let connection = rustls::ClientConnection::new(Arc::new(configuration), name)
            .map_err(|error| invalid(error.to_string()))?;

        let mut stream = rustls::StreamOwned::new(connection, plain);
        // Nothing is exchanged until the first read or write; do the handshake now, so that a
        // rejected certificate is reported here.
        while stream.conn.is_handshaking() {
            stream.conn.complete_io(&mut stream.sock)?;
        }
        Ok(Self { stream })
    }

    /// Reads until the peer closes. A connection that ends without the notice TLS ends with is an
    /// error, as is a reset.
    ///
    /// # Errors
    ///
    /// If the connection fails.
    pub fn read_until_closed(&mut self) -> io::Result<Vec<u8>> {
        let mut bytes = Vec::new();
        self.stream.read_to_end(&mut bytes)?;
        Ok(bytes)
    }

    /// The TLS version the two sides agreed on, for example `TLSv1_3`.
    pub fn protocol_version(&self) -> String {
        self.stream
            .conn
            .protocol_version()
            .map_or_else(|| "none".to_owned(), |version| format!("{version:?}"))
    }

    /// # Errors
    ///
    /// If the connection fails.
    pub fn send(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.stream.write_all(bytes)?;
        self.stream.flush()
    }

    /// Reads up to and including the blank line that ends a response head.
    ///
    /// # Errors
    ///
    /// If the connection ends or fails first.
    pub fn read_head(&mut self) -> io::Result<String> {
        let mut head = Vec::new();
        let mut byte = [0_u8; 1];
        while !head.ends_with(b"\r\n\r\n") {
            if self.stream.read(&mut byte)? == 0 {
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "the connection ended inside the response head",
                ));
            }
            head.push(byte[0]);
        }
        Ok(String::from_utf8_lossy(&head).into_owned())
    }

    /// # Errors
    ///
    /// If the connection ends or fails before `count` bytes arrived.
    pub fn read_exact(&mut self, count: usize) -> io::Result<Vec<u8>> {
        let mut bytes = vec![0; count];
        self.stream.read_exact(&mut bytes)?;
        Ok(bytes)
    }

    /// Reads and discards until the peer closes or `limit` bytes have arrived, and returns how many
    /// bytes that was.
    ///
    /// # Errors
    ///
    /// If the connection fails.
    pub fn discard(&mut self, limit: u64) -> io::Result<u64> {
        let mut buffer = vec![0_u8; 1024 * 1024];
        let mut total = 0_u64;
        while total < limit {
            let wanted = (limit - total).min(buffer.len() as u64) as usize;
            let count = self.stream.read(&mut buffer[..wanted])?;
            if count == 0 {
                break;
            }
            total += count as u64;
        }
        Ok(total)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    fn the_system_chooses_it_for_nobody(port: u16) -> bool {
        (FIRST_PORT_NOBODY_IS_GIVEN..FIRST_PORT_NOBODY_IS_GIVEN + PORTS_NOBODY_IS_GIVEN).contains(&port)
    }

    #[test]
    fn a_port_that_is_handed_out_as_unused_refuses_a_connection() {
        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, unused_port().unwrap()));

        // Windows takes about two seconds to say that a connection was refused.
        let refused = std::net::TcpStream::connect_timeout(&address, Duration::from_secs(20)).unwrap_err();

        assert_eq!(refused.kind(), io::ErrorKind::ConnectionRefused, "{refused}");
    }

    #[test]
    fn each_call_hands_out_another_port_of_those_the_system_chooses_for_nobody() {
        let ports: Vec<u16> = (0..16).map(|_| unused_port().unwrap()).collect();

        let different: BTreeSet<u16> = ports.iter().copied().collect();
        assert_eq!(different.len(), ports.len(), "{ports:?}");
        assert!(
            ports.iter().all(|port| the_system_chooses_it_for_nobody(*port)),
            "{ports:?}"
        );
    }

    #[tokio::test]
    async fn a_listener_of_the_tests_is_given_a_port_the_system_chooses_for_nobody_and_keeps_it_while_away() {
        let first = LoopbackListener::bind().await.unwrap();
        let second = LoopbackListener::bind().await.unwrap();
        for listener in [&first, &second] {
            assert!(
                the_system_chooses_it_for_nobody(listener.address().port()),
                "{}",
                listener.address()
            );
        }
        assert_ne!(first.address().port(), second.address().port());
        // A port handed out as closed is not given to a listener next.
        let closed = unused_port().unwrap();
        let third = LoopbackListener::bind().await.unwrap();
        assert_ne!(third.address().port(), closed);

        // Let go and taken up again, as a server of the tests that is away for a while takes
        // its port up: no listener that asked for a port meanwhile was given it.
        let address = first.address();
        drop(first);
        let mut meanwhile = Vec::new();
        for _ in 0..8 {
            meanwhile.push(LoopbackListener::bind().await.unwrap());
        }
        assert!(meanwhile.iter().all(|listener| listener.address() != address));
        let again = LoopbackListener::bind_exactly(address).await.unwrap();
        assert_eq!(again.address(), address);
    }

    #[test]
    fn a_listener_that_asks_for_any_port_is_given_none_of_those_that_are_handed_out_as_unused() {
        // What every listener of the tests does. All of them are kept until the end, so that the
        // system has to choose a hundred ports that differ.
        let listeners: Vec<std::net::TcpListener> = (0..100)
            .map(|_| std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap())
            .collect();

        let given: BTreeSet<u16> = listeners
            .iter()
            .map(|listener| listener.local_addr().unwrap().port())
            .collect();

        assert_eq!(given.len(), listeners.len());
        let unused: Vec<u16> = given
            .iter()
            .copied()
            .filter(|port| the_system_chooses_it_for_nobody(*port))
            .collect();
        assert!(
            unused.is_empty(),
            "this system gives listeners ports that are handed out as unused: {unused:?}"
        );
    }
}
