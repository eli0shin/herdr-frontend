//! `hc connect` on a machine through SSH: a remote core, as `core:schema/README.md` "Connecting"
//! puts it ("`ssh box hc connect` is a remote core"). The iOS app reaches its cores this way
//! (`docs/ios.md` "Connections"); the protocol over the channel is the socket's.
//!
//! A pure-Rust client (russh), since iOS has no `ssh` to run. The app has its own key
//! ([`Identity`]), which the person adds to the machine's `authorized_keys` once. The machine's
//! host key is trusted on first use and pinned after ([`Target::host_key`]): a changed key fails
//! the connect.
//!
//! The channel is bridged to one end of a Unix socket pair, so the connection reads and writes it
//! as plain byte streams, as it does a core's socket. The bridge runs on a small Tokio runtime of
//! its own. Closing the connection shuts the socket, which ends the remote `hc connect`; a dropped
//! SSH session ends the socket, which the connection reads as a lost core, and the supervisor
//! reconnects. Keepalives find a session that went quiet (a phone off Wi-Fi) within a minute.
//!
//! The session is compressed (zlib, after authentication, as OpenSSH's sshd offers by default):
//! the snapshot and scrollback a reconnect downloads shrink several times over, which is most of
//! a reconnect's time on a slow link (`docs/research/durable-transport.md` §1).

use std::fmt;
use std::io::{self, Write};
use std::net::IpAddr;
use std::os::unix::net::UnixStream;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::Duration;

use russh::client::{self, AuthResult};
use russh::keys::{PrivateKey, PrivateKeyWithHashAlg, PublicKey, ssh_key};
use russh::{ChannelMsg, Preferred, compression};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::error::Error;
use crate::transport::{Closer, Opened, StderrLog};

/// What runs on the machine: `hc connect`, found where herdr-core's installers put it, else on the
/// login shell's `PATH` (a non-interactive SSH command doesn't load the profile that sets it). It's
/// one `sh -c` line so it means the same under any login shell, fish included.
pub const HC_CONNECT: &str = r#"sh -c 'for hc in "$HOME/.local/bin/hc" /opt/homebrew/bin/hc /usr/local/bin/hc "$HOME/.local/share/herdr-core/current/Contents/MacOS/herdr-core" "$HOME/.cargo/bin/hc"; do [ -x "$hc" ] && exec "$hc" connect; done; exec "${SHELL:-/bin/sh}" -lc "exec hc connect"'"#;

/// How long a connect may take, to the channel's start.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);

/// How often a dial under way checks whether it should give up.
const STOP_CHECK: Duration = Duration::from_millis(50);

/// A keepalive this often, and the session counts as gone after this many go unanswered.
const KEEPALIVE: Duration = Duration::from_secs(15);
const KEEPALIVE_MAX: usize = 3;

/// The compression the client asks for, first choice first: OpenSSH's `zlib@openssh.com`, which
/// starts after authentication (sshd's default `Compression yes` offers only that), then RFC 4253
/// `zlib`, then none for a server that compresses nothing. The client's order decides.
const COMPRESSION: &[compression::Name] = &[
    compression::ZLIB_LEGACY,
    compression::ZLIB,
    compression::NONE,
];

/// The session's settings: keepalives, no Nagle delay on keys, and compression.
fn config() -> client::Config {
    client::Config {
        keepalive_interval: Some(KEEPALIVE),
        keepalive_max: KEEPALIVE_MAX,
        inactivity_timeout: None,
        nodelay: true,
        preferred: Preferred {
            compression: COMPRESSION.into(),
            ..Preferred::DEFAULT
        },
        ..client::Config::default()
    }
}

/// The app's own SSH key: Ed25519, made on the device.
#[derive(Clone)]
pub struct Identity(Arc<PrivateKey>);

impl Identity {
    /// A new key from the system's random source, commented `comment` (it shows in the machine's
    /// `authorized_keys`).
    pub fn generate(comment: &str) -> io::Result<Identity> {
        let mut seed = [0u8; 32];
        getrandom::fill(&mut seed).map_err(|e| io::Error::other(e.to_string()))?;
        let pair = ssh_key::private::Ed25519Keypair::from_seed(&seed);
        let mut key = PrivateKey::from(pair);
        key.set_comment(comment);
        Ok(Identity(Arc::new(key)))
    }

    /// A key saved by [`Identity::to_openssh`].
    pub fn from_openssh(text: &str) -> Result<Identity, String> {
        PrivateKey::from_openssh(text)
            .map(|key| Identity(Arc::new(key)))
            .map_err(|e| e.to_string())
    }

    /// The private key in OpenSSH's format, unencrypted, to keep in the app's container.
    pub fn to_openssh(&self) -> String {
        self.0
            .to_openssh(ssh_key::LineEnding::LF)
            .map(|text| text.to_string())
            .unwrap_or_default()
    }

    /// The public key as an `authorized_keys` line.
    pub fn public_line(&self) -> String {
        self.0.public_key().to_openssh().unwrap_or_default()
    }

    /// The command that adds this key to a machine's `authorized_keys`, to run there once.
    pub fn authorize_command(&self) -> String {
        format!(
            "mkdir -p ~/.ssh && chmod 700 ~/.ssh && echo '{}' >> ~/.ssh/authorized_keys && chmod 600 ~/.ssh/authorized_keys",
            self.public_line()
        )
    }
}

impl fmt::Debug for Identity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Identity({})", self.public_line())
    }
}

/// A machine to reach: where, as whom, with which key, and its pinned host key.
#[derive(Clone)]
pub struct Target {
    pub host: String,
    pub port: u16,
    pub user: String,
    pub identity: Identity,
    /// The machine's host key as an OpenSSH public key line, once known. Empty, the first
    /// connect trusts the key it sees and puts it here, for the app to save; after that only
    /// that key is accepted.
    pub host_key: Arc<Mutex<Option<String>>>,
    /// The command that speaks the protocol on stdin and stdout ([`HC_CONNECT`]).
    pub command: String,
}

impl Target {
    pub fn new(
        host: impl Into<String>,
        port: u16,
        user: impl Into<String>,
        identity: Identity,
    ) -> Self {
        Target {
            host: host.into(),
            port,
            user: user.into(),
            identity,
            host_key: Arc::new(Mutex::new(None)),
            command: HC_CONNECT.to_owned(),
        }
    }

    /// The pinned host key, if any.
    pub fn pinned(&self) -> Option<String> {
        self.host_key
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Dials the machine and starts `hc connect` there, giving up after [`CONNECT_TIMEOUT`], or
    /// with `Closed` as soon as `stopped` says so (checked every 50 ms): the app letting its core
    /// go never waits out a dial to a machine that sleeps.
    pub(crate) fn open(&self, stopped: &dyn Fn() -> bool) -> Result<Opened, Error> {
        let rt = runtime()?;
        let target = self.clone();
        rt.block_on(async move {
            let stop = async {
                while !stopped() {
                    tokio::time::sleep(STOP_CHECK).await;
                }
            };
            tokio::select! {
                opened = tokio::time::timeout(CONNECT_TIMEOUT, target.connect()) => {
                    opened.unwrap_or_else(|_| {
                        Err(Error::from(io::Error::new(
                            io::ErrorKind::TimedOut,
                            "no answer in 15 s",
                        )))
                    })
                }
                () = stop => Err(Error::Closed),
            }
        })
        .map_err(|e| self.say(e))
    }

    /// `e`, saying which machine it's about.
    fn say(&self, e: Error) -> Error {
        match e {
            Error::Io(io) => Error::from(io::Error::new(
                io.kind(),
                format!("ssh {}@{}:{}: {io}", self.user, self.host, self.port),
            )),
            other => other,
        }
    }

    async fn connect(self) -> Result<Opened, Error> {
        let config = Arc::new(config());
        let checker = HostCheck {
            pinned: self.host_key.clone(),
        };
        // Dialed here rather than by russh, to know the address the connection leaves from.
        let socket = tokio::net::TcpStream::connect((self.host.as_str(), self.port)).await?;
        socket.set_nodelay(config.nodelay)?;
        let local = socket.local_addr().ok().map(|a| a.ip());
        let mut session = client::connect_stream(config, socket, checker)
            .await
            .map_err(ssh_error)?;
        let key = PrivateKeyWithHashAlg::new(self.identity.0.clone(), None);
        match session
            .authenticate_publickey(self.user.clone(), key)
            .await
            .map_err(ssh_error)?
        {
            AuthResult::Success => {}
            AuthResult::Failure { .. } => {
                return Err(Error::from(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "the machine refused the app's key: add it to ~/.ssh/authorized_keys there",
                )));
            }
        }
        let channel = session.channel_open_session().await.map_err(ssh_error)?;
        channel
            .exec(true, self.command.clone())
            .await
            .map_err(ssh_error)?;

        let (ours, theirs) = UnixStream::pair()?;
        let (stderr_ours, stderr_theirs) = UnixStream::pair()?;
        let stderr = StderrLog::capture(stderr_ours)?;
        theirs.set_nonblocking(true)?;
        let theirs = tokio::net::UnixStream::from_std(theirs)?;
        tokio::spawn(bridge(session, channel, theirs, stderr_theirs));
        let read = ours.try_clone()?;
        let write = ours.try_clone()?;
        Ok(Opened {
            read: Box::new(read),
            write: Box::new(write),
            closer: Box::new(SocketCloser(ours)),
            stderr: Some(stderr),
            local: local.map(unmapped),
        })
    }
}

impl fmt::Debug for Target {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ssh {}@{}:{}", self.user, self.host, self.port)
    }
}

/// Copies between the channel and the socket until either side ends, then ends the session.
async fn bridge(
    session: client::Handle<HostCheck>,
    channel: russh::Channel<client::Msg>,
    socket: tokio::net::UnixStream,
    mut stderr: UnixStream,
) {
    let (mut from_core, writer_half) = channel.split();
    let mut to_core = writer_half.make_writer();
    let (mut socket_read, mut socket_write) = socket.into_split();
    let up = async {
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            match socket_read.read(&mut buf).await {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if to_core.write_all(&buf[..n]).await.is_err() {
                        break;
                    }
                }
            }
        }
        let _ = writer_half.eof().await;
    };
    let down = async {
        while let Some(msg) = from_core.wait().await {
            match msg {
                ChannelMsg::Data { data } => {
                    if socket_write.write_all(&data).await.is_err() {
                        break;
                    }
                }
                ChannelMsg::ExtendedData { data, ext: 1 } => {
                    let _ = stderr.write_all(&data);
                }
                ChannelMsg::Eof | ChannelMsg::Close => break,
                _ => {}
            }
        }
        let _ = socket_write.shutdown().await;
    };
    tokio::select! {
        () = up => {}
        () = down => {}
    }
    drop(stderr);
    let _ = session
        .disconnect(russh::Disconnect::ByApplication, "", "en")
        .await;
}

/// `ip`, an IPv4 address in IPv6 form (a dual-stack socket's) as plain IPv4, as the device's
/// interfaces list it.
fn unmapped(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or(ip, IpAddr::V4),
        v4 => v4,
    }
}

struct SocketCloser(UnixStream);

impl Closer for SocketCloser {
    fn close(&mut self) {
        let _ = self.0.shutdown(std::net::Shutdown::Both);
    }
}

/// Trusts the first host key it sees and pins it; after that, accepts only that key.
struct HostCheck {
    pinned: Arc<Mutex<Option<String>>>,
}

impl client::Handler for HostCheck {
    type Error = russh::Error;

    async fn check_server_key(
        &mut self,
        key: &russh::keys::PublicKeyOrCertificate,
    ) -> Result<bool, Self::Error> {
        let russh::keys::PublicKeyOrCertificate::PublicKey { key, .. } = key else {
            return Ok(false);
        };
        Ok(pin(&self.pinned, key))
    }
}

/// Whether `key` is the pinned host key, pinning it if none is.
fn pin(pinned: &Mutex<Option<String>>, key: &PublicKey) -> bool {
    let Ok(line) = key.to_openssh() else {
        return false;
    };
    let mut pinned = pinned.lock().unwrap_or_else(PoisonError::into_inner);
    match pinned.as_deref() {
        Some(known) => same_key(known, &line),
        None => {
            *pinned = Some(line);
            true
        }
    }
}

/// Two `authorized_keys`-style lines name the same key: type and data, whatever the comments.
fn same_key(a: &str, b: &str) -> bool {
    let fields = |s: &str| {
        s.split_whitespace()
            .take(2)
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    fields(a) == fields(b)
}

fn ssh_error(e: russh::Error) -> Error {
    let kind = match &e {
        russh::Error::UnknownKey => {
            return Error::from(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "the machine's host key changed since it was added; remove the machine and add it again if that's expected",
            ));
        }
        russh::Error::IO(io) => io.kind(),
        russh::Error::ConnectionTimeout | russh::Error::KeepaliveTimeout => io::ErrorKind::TimedOut,
        _ => io::ErrorKind::Other,
    };
    Error::from(io::Error::new(kind, e.to_string()))
}

/// The runtime every SSH connection's tasks run on: one worker thread.
fn runtime() -> Result<&'static tokio::runtime::Runtime, Error> {
    static RUNTIME: OnceLock<Result<tokio::runtime::Runtime, String>> = OnceLock::new();
    RUNTIME
        .get_or_init(|| {
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(1)
                .thread_name("hc-ssh")
                .enable_all()
                .build()
                .map_err(|e| e.to_string())
        })
        .as_ref()
        .map_err(|e| Error::from(io::Error::other(e.clone())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_identity_round_trips_and_authorizes_itself() {
        let id = Identity::generate("herdr-frontend on test").unwrap();
        let line = id.public_line();
        assert!(line.starts_with("ssh-ed25519 "), "{line}");
        assert!(line.ends_with(" herdr-frontend on test"), "{line}");
        let again = Identity::from_openssh(&id.to_openssh()).unwrap();
        assert_eq!(again.public_line(), line);
        let command = id.authorize_command();
        assert!(command.contains(&format!("echo '{line}' >> ~/.ssh/authorized_keys")));
        assert_ne!(
            Identity::generate("x").unwrap().public_line(),
            Identity::generate("x").unwrap().public_line()
        );
    }

    #[test]
    fn the_first_host_key_is_pinned_and_another_is_refused() {
        let a = Identity::generate("a").unwrap();
        let b = Identity::generate("b").unwrap();
        let pinned = Mutex::new(None);
        assert!(pin(&pinned, a.0.public_key()));
        assert_eq!(
            pinned
                .lock()
                .unwrap()
                .as_deref()
                .map(|l| same_key(l, &a.public_line())),
            Some(true)
        );
        assert!(pin(&pinned, a.0.public_key()));
        assert!(!pin(&pinned, b.0.public_key()));
    }

    #[test]
    fn keys_compare_without_their_comments() {
        assert!(same_key("ssh-ed25519 AAAA one", "ssh-ed25519 AAAA two"));
        assert!(!same_key("ssh-ed25519 AAAA", "ssh-ed25519 BBBB"));
    }

    /// An SSH server in the test: it accepts `allowed`, and runs every exec by bridging the channel
    /// to `core`'s socket, as sshd runs `hc connect` and it bridges to the core.
    struct Server {
        allowed: String,
        core: std::path::PathBuf,
        channels: std::collections::HashMap<russh::ChannelId, russh::Channel<russh::server::Msg>>,
        commands: Arc<Mutex<Vec<String>>>,
    }

    impl russh::server::Handler for Server {
        type Error = russh::Error;

        async fn auth_publickey(
            &mut self,
            _user: &str,
            key: russh::server::VerifiedPublicKey<'_>,
        ) -> Result<russh::server::Auth, Self::Error> {
            let line = key.public_key.to_openssh().unwrap();
            Ok(if same_key(&line, &self.allowed) {
                russh::server::Auth::Accept
            } else {
                russh::server::Auth::reject()
            })
        }

        async fn channel_open_session(
            &mut self,
            channel: russh::Channel<russh::server::Msg>,
            reply: russh::server::ChannelOpenHandle,
            _session: &mut russh::server::Session,
        ) -> Result<(), Self::Error> {
            reply.accept().await;
            self.channels.insert(channel.id(), channel);
            Ok(())
        }

        async fn exec_request(
            &mut self,
            id: russh::ChannelId,
            data: &[u8],
            session: &mut russh::server::Session,
        ) -> Result<(), Self::Error> {
            self.commands
                .lock()
                .unwrap()
                .push(String::from_utf8_lossy(data).into_owned());
            session.channel_success(id)?;
            let channel = self.channels.remove(&id).unwrap();
            let core = tokio::net::UnixStream::connect(&self.core).await?;
            tokio::spawn(async move {
                let mut stream = channel.into_stream();
                let mut core = core;
                let _ = tokio::io::copy_bidirectional(&mut stream, &mut core).await;
            });
            Ok(())
        }
    }

    /// Serves SSH on a local port for each connection; returns the port, the host key's line and
    /// the commands each exec ran.
    fn serve(
        allowed: &Identity,
        core: std::path::PathBuf,
    ) -> (u16, String, Arc<Mutex<Vec<String>>>) {
        serve_compressing(allowed, core, &[compression::NONE])
    }

    /// [`serve`], offering only the compression in `offered`, as sshd offers per its
    /// `Compression` setting.
    fn serve_compressing(
        allowed: &Identity,
        core: std::path::PathBuf,
        offered: &'static [compression::Name],
    ) -> (u16, String, Arc<Mutex<Vec<String>>>) {
        let host = Identity::generate("host").unwrap();
        let host_line = host.public_line();
        let mut config = russh::server::Config {
            preferred: Preferred {
                compression: offered.into(),
                ..Preferred::DEFAULT
            },
            ..Default::default()
        };
        config.keys.push((*host.0).clone());
        config.auth_rejection_time = Duration::from_millis(10);
        config.auth_rejection_time_initial = Some(Duration::ZERO);
        let config = Arc::new(config);
        let commands = Arc::new(Mutex::new(Vec::new()));
        let listener = runtime()
            .unwrap()
            .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
            .unwrap();
        let port = listener.local_addr().unwrap().port();
        let allowed = allowed.public_line();
        let seen = commands.clone();
        runtime().unwrap().spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                let server = Server {
                    allowed: allowed.clone(),
                    core: core.clone(),
                    channels: Default::default(),
                    commands: seen.clone(),
                };
                let config = config.clone();
                tokio::spawn(async move {
                    if let Ok(running) = russh::server::run_stream(config, socket, server).await {
                        let _ = running.await;
                    }
                });
            }
        });
        (port, host_line, commands)
    }

    fn core() -> crate::test_core::FakeCore {
        crate::test_core::FakeCore::serve(|mut peer| {
            if peer.answer_hello().is_some() {
                peer.ignore();
            }
        })
    }

    #[test]
    fn a_connection_through_ssh_runs_hc_connect_and_says_hello() {
        let core = core();
        let app = Identity::generate("app").unwrap();
        let (port, host_line, commands) = serve(&app, core.path().to_owned());
        let target = Target::new("127.0.0.1", port, "eli", app);
        let connection = crate::Connection::open(
            &crate::Transport::Ssh(target.clone()),
            &crate::ConnectOptions::default(),
        )
        .unwrap();
        assert_eq!(connection.hello().version.to_string(), "0.1.22");
        assert_eq!(*commands.lock().unwrap(), [HC_CONNECT]);
        // The host key was trusted on first use, and pinned.
        assert!(same_key(&target.pinned().unwrap(), &host_line));
        connection.close();
    }

    #[test]
    fn the_session_is_compressed_wherever_the_machine_offers_it() {
        // A server that offers only one method connects only if the client asks for it.
        for offered in [
            &[compression::ZLIB_LEGACY][..],
            &[compression::ZLIB],
            &[compression::NONE],
        ] {
            let core = core();
            let app = Identity::generate("app").unwrap();
            let (port, _, _) = serve_compressing(&app, core.path().to_owned(), offered);
            let target = Target::new("127.0.0.1", port, "eli", app);
            let connection = crate::Connection::open(
                &crate::Transport::Ssh(target),
                &crate::ConnectOptions::default(),
            )
            .unwrap_or_else(|e| panic!("{offered:?}: {e}"));
            assert_eq!(connection.hello().version.to_string(), "0.1.22");
            assert_eq!(
                connection.local_ip(),
                Some(IpAddr::V4(std::net::Ipv4Addr::LOCALHOST))
            );
            connection.close();
        }
        assert_eq!(config().preferred.compression[0], compression::ZLIB_LEGACY);
    }

    #[test]
    fn a_key_the_machine_doesnt_know_is_refused_with_how_to_fix_it() {
        let core = core();
        let known = Identity::generate("known").unwrap();
        let (port, _, commands) = serve(&known, core.path().to_owned());
        let stranger = Identity::generate("stranger").unwrap();
        let target = Target::new("127.0.0.1", port, "eli", stranger);
        let error = crate::Connection::open(
            &crate::Transport::Ssh(target),
            &crate::ConnectOptions::default(),
        )
        .err()
        .unwrap();
        assert!(error.to_string().contains("authorized_keys"), "{error}");
        assert!(commands.lock().unwrap().is_empty());
    }

    #[test]
    fn a_dial_that_gets_no_answer_gives_up_as_soon_as_it_is_stopped() {
        // A machine that takes the connection and never says a word, as a sleeping one's
        // network stack can.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let held = std::thread::spawn(move || listener.accept().map(|(s, _)| s));
        let target = Target::new("127.0.0.1", port, "eli", Identity::generate("app").unwrap());
        let started = std::time::Instant::now();
        let stop_at = Duration::from_millis(300);
        let result = target.open(&|| started.elapsed() > stop_at);
        assert!(matches!(result, Err(Error::Closed)), "{:?}", result.err());
        assert!(
            started.elapsed() < stop_at + Duration::from_secs(1),
            "waited {:?}",
            started.elapsed()
        );
        drop(held);
    }

    #[test]
    fn a_changed_host_key_is_refused() {
        let core = core();
        let app = Identity::generate("app").unwrap();
        let (port, _, commands) = serve(&app, core.path().to_owned());
        let target = Target::new("127.0.0.1", port, "eli", app);
        *target.host_key.lock().unwrap() = Some(Identity::generate("other").unwrap().public_line());
        let error = crate::Connection::open(
            &crate::Transport::Ssh(target),
            &crate::ConnectOptions::default(),
        )
        .err()
        .unwrap();
        assert!(error.to_string().contains("host key changed"), "{error}");
        assert!(commands.lock().unwrap().is_empty());
    }
}
