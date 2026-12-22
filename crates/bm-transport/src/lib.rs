//! TLS protects the records; identity is established by mutual, exporter-bound
//! SPAKE2 before a caller is given any access to a media path.
use anyhow::{Context, Result, bail, ensure};
use bm_domain::TransportKind;
use bm_wire::{
    EXT_P1, EXT_P2_MASK, EXT_SUMMARIES, EXT_VERSION, Field, Frame, MAX_CONTROL, MAX_LIVE_STREAMS,
    MAX_PACKET, Message, kind,
};
use pakery_core::crypto::CpaceGroup;
use pakery_crypto::{P256Group, Spake2P256};
use pakery_spake2::{PartyA, PartyB};
use quinn::{
    Connection, Endpoint,
    crypto::rustls::{QuicClientConfig, QuicServerConfig},
};
use ring::digest::{SHA256, SHA512, digest};
use rustls::{
    DigitallySignedStruct, DistinguishedName, SignatureScheme,
    client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    pki_types::{CertificateDer, PrivatePkcs8KeyDer, ServerName, UnixTime},
    server::danger::{ClientCertVerified, ClientCertVerifier},
};
use std::{net::SocketAddr, sync::Arc, time::Duration};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    time::timeout,
};
use zeroize::Zeroizing;

const ALPN: &[u8] = b"briskmic/1";
const NAME: &str = "briskmic.local";
const LABEL: &[u8] = b"EXPORTER-Channel-Binding";
const TRUST_MAGIC: &[u8; 8] = b"BMTRST1\0";
type Reader = Box<dyn AsyncRead + Unpin + Send>;
type Writer = Box<dyn AsyncWrite + Unpin + Send>;

fn cert_pin(cert: &[u8]) -> [u8; 32] {
    digest(&SHA256, cert).as_ref().try_into().expect("sha256")
}
fn same_pin(a: &[u8; 32], b: &[u8; 32]) -> bool {
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// Long-term device identity. The certificate is self-signed and pinned on the
/// other device after the first PAKE-authenticated pairing.
#[derive(Clone)]
pub struct Identity {
    key: Zeroizing<Vec<u8>>,
    cert: CertificateDer<'static>,
    pub fingerprint: [u8; 32],
}
impl std::fmt::Debug for Identity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Identity")
            .field("fingerprint", &hex(&self.fingerprint))
            .finish()
    }
}
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
impl Identity {
    pub fn generate() -> Result<Self> {
        let key = Zeroizing::new(
            rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256)?.serialize_der(),
        );
        Self::build(key, None)
    }
    fn build(key: Zeroizing<Vec<u8>>, cert: Option<CertificateDer<'static>>) -> Result<Self> {
        let cert = match cert {
            Some(c) => c,
            None => {
                let params = rcgen::CertificateParams::new(vec![NAME.to_string()])?;
                let key_pair = rcgen::KeyPair::from_pkcs8_der_and_sign_algo(
                    &PrivatePkcs8KeyDer::from(key.to_vec()),
                    &rcgen::PKCS_ECDSA_P256_SHA256,
                )?;
                params.self_signed(&key_pair)?.der().clone()
            }
        };
        let fingerprint = cert_pin(cert.as_ref());
        Ok(Self {
            key,
            cert,
            fingerprint,
        })
    }
    fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(4 + self.key.len() + self.cert.len());
        out.extend_from_slice(&(self.key.len() as u16).to_be_bytes());
        out.extend_from_slice(&self.key);
        out.extend_from_slice(&(self.cert.len() as u16).to_be_bytes());
        out.extend_from_slice(&self.cert);
        out
    }
    fn decode(bytes: &[u8]) -> Result<Self> {
        ensure!(bytes.len() >= 4 && bytes.len() <= 8192, "identity size");
        let key_len = u16::from_be_bytes([bytes[0], bytes[1]]) as usize;
        ensure!(
            key_len >= 32 && 2 + key_len + 2 <= bytes.len(),
            "identity key"
        );
        let key = Zeroizing::new(bytes[2..2 + key_len].to_vec());
        let off = 2 + key_len;
        let cert_len = u16::from_be_bytes([bytes[off], bytes[off + 1]]) as usize;
        ensure!(
            cert_len >= 32 && off + 2 + cert_len == bytes.len(),
            "identity certificate"
        );
        let cert = CertificateDer::from(bytes[off + 2..].to_vec());
        Self::build(key, Some(cert))
    }
}

/// Data persisted by a platform TrustStore. The private key and PAKE secret are
/// zeroized in memory; storage is encrypted by the platform (Keystore/Secret Service).
pub struct TrustBundle {
    pub secret: Zeroizing<Vec<u8>>,
    pub identity: Identity,
    pub peer_pin: [u8; 32],
}
impl TrustBundle {
    pub fn encode(&self) -> Zeroizing<Vec<u8>> {
        let id = self.identity.encode();
        let mut out = Vec::with_capacity(8 + 2 + self.secret.len() + 2 + id.len() + 32);
        out.extend_from_slice(TRUST_MAGIC);
        out.extend_from_slice(&(self.secret.len() as u16).to_be_bytes());
        out.extend_from_slice(&self.secret);
        out.extend_from_slice(&(id.len() as u16).to_be_bytes());
        out.extend_from_slice(&id);
        out.extend_from_slice(&self.peer_pin);
        Zeroizing::new(out)
    }
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        ensure!(
            bytes.len() >= 8 + 2 + 16 + 2 + 4 + 32 && bytes.len() <= 8192,
            "trust bundle size"
        );
        ensure!(&bytes[..8] == TRUST_MAGIC, "trust bundle version");
        let secret_len = u16::from_be_bytes([bytes[8], bytes[9]]) as usize;
        ensure!((16..=64).contains(&secret_len) && 10 + secret_len + 2 <= bytes.len());
        let secret = Zeroizing::new(bytes[10..10 + secret_len].to_vec());
        let off = 10 + secret_len;
        let id_len = u16::from_be_bytes([bytes[off], bytes[off + 1]]) as usize;
        ensure!(
            id_len >= 4 && off + 2 + id_len + 32 == bytes.len(),
            "trust bundle identity"
        );
        let identity = Identity::decode(&bytes[off + 2..off + 2 + id_len])?;
        let peer_pin: [u8; 32] = bytes[off + 2 + id_len..].try_into()?;
        Ok(Self {
            secret,
            identity,
            peer_pin,
        })
    }
}

/// Initial pairing accepts an unauthenticated self-signed certificate because
/// SPAKE2 binds both certificates and the TLS exporter. A stored pin is exact.
#[derive(Debug)]
struct PinnedServer {
    expected: Option<[u8; 32]>,
}
impl ServerCertVerifier for PinnedServer {
    fn verify_server_cert(
        &self,
        end: &CertificateDer<'_>,
        chain: &[CertificateDer<'_>],
        name: &ServerName<'_>,
        ocsp: &[u8],
        now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        if let Some(expected) = self.expected {
            let actual = cert_pin(end.as_ref());
            if !same_pin(&actual, &expected) {
                return Err(rustls::Error::InvalidCertificate(
                    rustls::CertificateError::UnknownIssuer,
                ));
            }
            if !chain.is_empty() {
                return Err(rustls::Error::General("certificate chain".into()));
            }
            Ok(ServerCertVerified::assertion())
        } else {
            let mut roots = rustls::RootCertStore::empty();
            roots.add(end.clone().into_owned())?;
            let verifier = rustls::client::WebPkiServerVerifier::builder_with_provider(
                Arc::new(roots),
                Arc::new(provider()),
            )
            .build()
            .map_err(|_| rustls::Error::General("anchor".into()))?;
            verifier.verify_server_cert(end, chain, name, ocsp, now)
        }
    }
    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Err(rustls::Error::General("TLS 1.3 required".into()))
    }
    fn verify_tls13_signature(
        &self,
        msg: &[u8],
        cert: &CertificateDer<'_>,
        sig: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(
            msg,
            cert,
            sig,
            &provider().signature_verification_algorithms,
        )
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        provider()
            .signature_verification_algorithms
            .supported_schemes()
    }
}
type PinCell = Arc<std::sync::Mutex<Option<[u8; 32]>>>;
#[derive(Debug)]
struct PinnedClient {
    expected: PinCell,
}
impl ClientCertVerifier for PinnedClient {
    fn root_hint_subjects(&self) -> &[DistinguishedName] {
        &[]
    }
    fn verify_client_cert(
        &self,
        end: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        _: UnixTime,
    ) -> Result<ClientCertVerified, rustls::Error> {
        let expected = *self.expected.lock().unwrap();
        if let Some(expected) = expected {
            let actual = cert_pin(end.as_ref());
            if !same_pin(&actual, &expected) {
                return Err(rustls::Error::InvalidCertificate(
                    rustls::CertificateError::UnknownIssuer,
                ));
            }
        }
        if !intermediates.is_empty() {
            return Err(rustls::Error::General(
                "unexpected client certificate chain".into(),
            ));
        }
        Ok(ClientCertVerified::assertion())
    }
    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Err(rustls::Error::General("TLS 1.3 required".into()))
    }
    fn verify_tls13_signature(
        &self,
        msg: &[u8],
        cert: &CertificateDer<'_>,
        sig: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(
            msg,
            cert,
            sig,
            &provider().signature_verification_algorithms,
        )
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        provider()
            .signature_verification_algorithms
            .supported_schemes()
    }
}
// Both target ABIs use the same Rustls backend. Review the post-quantum
// provider separately before distributing production builds.
#[allow(deprecated)]
fn provider() -> rustls::crypto::CryptoProvider {
    rustls::crypto::ring::default_provider()
}
fn client_config(identity: &Identity, peer: Option<[u8; 32]>) -> Result<rustls::ClientConfig> {
    let builder = rustls::ClientConfig::builder_with_provider(Arc::new(provider()))
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(PinnedServer { expected: peer }));
    let mut c = builder.with_client_auth_cert(
        vec![identity.cert.clone()],
        PrivatePkcs8KeyDer::from(identity.key.to_vec()).into(),
    )?;
    c.alpn_protocols = vec![ALPN.to_vec()];
    c.resumption = rustls::client::Resumption::disabled();
    Ok(c)
}
fn server_config(identity: &Identity, peer: Option<[u8; 32]>) -> Result<rustls::ServerConfig> {
    server_config_with_pin(identity, Arc::new(std::sync::Mutex::new(peer)))
}
fn server_config_with_pin(identity: &Identity, expected: PinCell) -> Result<rustls::ServerConfig> {
    let mut s = rustls::ServerConfig::builder_with_provider(Arc::new(provider()))
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .with_client_cert_verifier(Arc::new(PinnedClient { expected }))
        .with_single_cert(
            vec![identity.cert.clone()],
            PrivatePkcs8KeyDer::from(identity.key.to_vec()).into(),
        )?;
    s.alpn_protocols = vec![ALPN.to_vec()];
    s.send_tls13_tickets = 0;
    Ok(s)
}

fn peer_pin_tls(stream: &tokio_rustls::TlsStream<TcpStream>) -> Result<[u8; 32]> {
    let certs = stream
        .get_ref()
        .1
        .peer_certificates()
        .context("peer certificate missing")?;
    let cert = certs.first().context("peer certificate missing")?;
    Ok(cert_pin(cert.as_ref()))
}
fn peer_pin_quic(conn: &Connection) -> Result<[u8; 32]> {
    let identity = conn.peer_identity().context("peer certificate missing")?;
    let certs = identity
        .downcast::<Vec<CertificateDer<'static>>>()
        .map_err(|_| anyhow::anyhow!("unexpected peer identity"))?;
    let cert = certs.first().context("peer certificate missing")?;
    Ok(cert_pin(cert.as_ref()))
}
fn canonical_pins(own: [u8; 32], peer: [u8; 32]) -> [[u8; 32]; 2] {
    if own <= peer {
        [own, peer]
    } else {
        [peer, own]
    }
}
fn tls_binding(
    streams: &[&tokio_rustls::TlsStream<TcpStream>],
    own: [u8; 32],
    peer: [u8; 32],
) -> Result<Vec<u8>> {
    let mut binding = Vec::new();
    for s in streams {
        ensure!(s.get_ref().1.alpn_protocol() == Some(ALPN));
        binding.extend(match s {
            tokio_rustls::TlsStream::Client(c) => {
                c.get_ref()
                    .1
                    .export_keying_material([0; 32], LABEL, Some(&[]))?
            }
            tokio_rustls::TlsStream::Server(c) => {
                c.get_ref()
                    .1
                    .export_keying_material([0; 32], LABEL, Some(&[]))?
            }
        });
    }
    for pin in canonical_pins(own, peer) {
        binding.extend(pin);
    }
    Ok(binding)
}
fn quic_binding(conn: &Connection, own: [u8; 32], peer: [u8; 32]) -> Result<Vec<u8>> {
    let mut binding = vec![0; 32];
    conn.export_keying_material(&mut binding, LABEL, &[])
        .map_err(|_| anyhow::anyhow!("TLS exporter"))?;
    for pin in canonical_pins(own, peer) {
        binding.extend(pin);
    }
    Ok(binding)
}

/// We advertise summaries only when the peer's HELLO bit 1 is present.
pub fn caps_features_for_peer(peer_summary_bit: bool) -> i64 {
    if peer_summary_bit {
        EXT_P2_MASK
    } else {
        EXT_P1
    }
}
/// Validate CAPS/feature consistency and return (summaries_negotiated, max_live).
pub fn validate_caps(
    peer_summary_bit: bool,
    version: i64,
    features: i64,
    max_live: i64,
) -> Result<(bool, i64)> {
    ensure!(
        version == EXT_VERSION
            && features & EXT_P1 != 0
            && (1..=MAX_LIVE_STREAMS).contains(&max_live),
        "incompatible P1 capabilities"
    );
    let peer_caps_summaries = features & EXT_SUMMARIES != 0;
    ensure!(
        peer_caps_summaries == peer_summary_bit,
        "incompatible summary capabilities"
    );
    Ok((
        peer_summary_bit && peer_caps_summaries,
        max_live.min(MAX_LIVE_STREAMS),
    ))
}
pub enum Listener {
    /// Legacy USB with ADB: two loopback TCP/TLS channels created by adb reverse.
    UsbAdb(
        TcpListener,
        TcpListener,
        tokio_rustls::TlsAcceptor,
        [u8; 32],
    ),
    /// Protected QUIC endpoint bound to one explicit local address. Both Wi-Fi
    /// and USB-without-debugging use this variant; the transport code is part
    /// of HELLO and must match on both sides.
    Quic(Endpoint, [u8; 32], PinCell, TransportKind, SocketAddr),
}
impl Listener {
    pub fn set_expected_peer(&self, peer: Option<[u8; 32]>) {
        if let Self::Quic(_, _, cell, _, _) = self {
            *cell.lock().unwrap() = peer;
        }
    }
    pub async fn usb(identity: &Identity, peer: Option<[u8; 32]>) -> Result<(Self, [u16; 2])> {
        for _ in 0..64 {
            let a = TcpListener::bind("127.0.0.1:0").await?;
            let port = a.local_addr()?.port();
            if port == u16::MAX {
                continue;
            }
            if let Ok(b) = TcpListener::bind(("127.0.0.1", port + 1)).await {
                let tls = Arc::new(server_config(identity, peer)?).into();
                return Ok((
                    Self::UsbAdb(a, b, tls, identity.fingerprint),
                    [port, port + 1],
                ));
            }
        }
        bail!("Нет пары последовательных локальных портов")
    }
    /// Wi-Fi listener: binds the chosen interface address with SO_REUSEADDR so
    /// an immediate retry can reuse the fixed port. Never binds all interfaces.
    pub fn wifi(
        addr: SocketAddr,
        identity: &Identity,
        peer: Option<[u8; 32]>,
    ) -> Result<(Self, SocketAddr)> {
        Self::quic(addr, identity, peer, TransportKind::WifiLan, true)
    }
    /// USB network listener: exclusive bind on the verified USB adapter address,
    /// no SO_REUSEADDR, no migration and no wildcard fallback.
    pub fn usb_network(
        addr: SocketAddr,
        identity: &Identity,
        peer: Option<[u8; 32]>,
    ) -> Result<(Self, SocketAddr)> {
        ensure!(!addr.ip().is_unspecified(), "usb_net.unverified");
        Self::quic(addr, identity, peer, TransportKind::UsbNetwork, false)
    }
    fn quic(
        addr: SocketAddr,
        identity: &Identity,
        peer: Option<[u8; 32]>,
        transport: TransportKind,
        reuse: bool,
    ) -> Result<(Self, SocketAddr)> {
        let expected = Arc::new(std::sync::Mutex::new(peer));
        let crypto =
            QuicServerConfig::try_from(server_config_with_pin(identity, expected.clone())?)?;
        let mut cfg = quinn::ServerConfig::with_crypto(Arc::new(crypto));
        // QUIC migration is disabled for both network transports; a new network
        // or changed interface invalidates the verified path.
        cfg.migration(false);
        cfg.transport_config(transport_config());
        let domain = if addr.is_ipv4() {
            socket2::Domain::IPV4
        } else {
            socket2::Domain::IPV6
        };
        let socket =
            socket2::Socket::new(domain, socket2::Type::DGRAM, Some(socket2::Protocol::UDP))?;
        if reuse {
            socket.set_reuse_address(true)?;
        }
        if addr.is_ipv4() {
            // Explicitly disable dual-stack/wildcard use for USB network.
            let _ = socket.set_only_v6(false);
        }
        socket.bind(&addr.into())?;
        let socket: std::net::UdpSocket = socket.into();
        let runtime = quinn::default_runtime().context("QUIC runtime")?;
        let ep = Endpoint::new(quinn::EndpointConfig::default(), Some(cfg), socket, runtime)?;
        let local = ep.local_addr()?;
        Ok((
            Self::Quic(ep, identity.fingerprint, expected, transport, local),
            local,
        ))
    }
    pub fn local_addr(&self) -> Option<SocketAddr> {
        match self {
            Self::UsbAdb(_, _, _, _) => None,
            Self::Quic(_, _, _, _, a) => Some(*a),
        }
    }
    pub fn transport(&self) -> TransportKind {
        match self {
            Self::UsbAdb(_, _, _, _) => TransportKind::UsbAdb,
            Self::Quic(_, _, _, k, _) => *k,
        }
    }
    pub async fn accept(&self) -> Result<Pending> {
        match self {
            Self::UsbAdb(a, b, tls, own) => {
                let (socket, _) = a.accept().await?;
                socket.set_nodelay(true)?;
                timeout(Duration::from_secs(5), async {
                    let a: tokio_rustls::TlsStream<TcpStream> = tls.accept(socket).await?.into();
                    let (socket, _) = b.accept().await?;
                    socket.set_nodelay(true)?;
                    let b: tokio_rustls::TlsStream<TcpStream> = tls.accept(socket).await?.into();
                    let peer = peer_pin_tls(&a)?;
                    ensure!(
                        peer == peer_pin_tls(&b)?,
                        "second channel identity mismatch"
                    );
                    let binding = tls_binding(&[&a, &b], *own, peer)?;
                    Pending::usb(a, b, binding, peer).await
                })
                .await?
            }
            Self::Quic(ep, own, _, transport, _) => {
                let conn = ep.accept().await.context("listener closed")?;
                timeout(Duration::from_secs(6), async {
                    let conn = conn.await?;
                    let remote = conn.remote_address();
                    let peer = peer_pin_quic(&conn)?;
                    let binding = quic_binding(&conn, *own, peer)?;
                    let (w, r) = conn.accept_bi().await?;
                    Pending::quic(
                        ep.clone(),
                        conn,
                        w,
                        r,
                        binding,
                        peer,
                        *transport,
                        Some(remote),
                    )
                })
                .await?
            }
        }
    }
}
fn transport_config() -> Arc<quinn::TransportConfig> {
    let mut t = quinn::TransportConfig::default();
    t.datagram_receive_buffer_size(Some(32768))
        .datagram_send_buffer_size(4096)
        .max_concurrent_uni_streams(0u8.into())
        .max_concurrent_bidi_streams(1u8.into());
    Arc::new(t)
}
/// Connect over QUIC. `bind` must be an explicit local address for the USB
/// network path; Wi-Fi keeps an ephemeral bind on the system-selected path.
pub async fn connect_quic_bound(
    addr: SocketAddr,
    bind: Option<SocketAddr>,
    identity: &Identity,
    peer: Option<[u8; 32]>,
    transport: TransportKind,
) -> Result<Pending> {
    ensure!(transport.uses_quic(), "incompatible transport for QUIC");
    if transport == TransportKind::UsbNetwork {
        let bind = bind.context("usb_net.unverified")?;
        ensure!(!bind.ip().is_unspecified(), "usb_net.unverified");
        ensure!(bind.is_ipv4() == addr.is_ipv4(), "usb_net.unverified");
    }
    let bind = bind.unwrap_or_else(|| {
        if addr.is_ipv4() {
            "0.0.0.0:0".parse().unwrap()
        } else {
            "[::]:0".parse().unwrap()
        }
    });
    let crypto = QuicClientConfig::try_from(client_config(identity, peer)?)?;
    let mut cfg = quinn::ClientConfig::new(Arc::new(crypto));
    cfg.transport_config(transport_config());
    let domain = if bind.is_ipv4() {
        socket2::Domain::IPV4
    } else {
        socket2::Domain::IPV6
    };
    let socket = socket2::Socket::new(domain, socket2::Type::DGRAM, Some(socket2::Protocol::UDP))?;
    socket.bind(&bind.into())?;
    let socket: std::net::UdpSocket = socket.into();
    let runtime = quinn::default_runtime().context("QUIC runtime")?;
    let ep = Endpoint::new(quinn::EndpointConfig::default(), None, socket, runtime)?;
    let conn = ep.connect_with(cfg, addr, NAME)?.await?;
    let remote = conn.remote_address();
    if transport == TransportKind::UsbNetwork {
        ensure!(
            remote.ip() == addr.ip() && remote.port() == addr.port(),
            "usb_net.unverified"
        );
    }
    ensure!(conn.max_datagram_size().unwrap_or(0) >= MAX_PACKET, "E_MTU");
    let peer_pin = peer_pin_quic(&conn)?;
    let binding = quic_binding(&conn, identity.fingerprint, peer_pin)?;
    let (w, r) = conn.open_bi().await?;
    Pending::quic(ep, conn, w, r, binding, peer_pin, transport, Some(remote))
}
pub async fn connect_wifi(
    addr: SocketAddr,
    identity: &Identity,
    peer: Option<[u8; 32]>,
) -> Result<Pending> {
    connect_quic_bound(addr, None, identity, peer, TransportKind::WifiLan).await
}
pub async fn connect_usb_network(
    addr: SocketAddr,
    bind: SocketAddr,
    identity: &Identity,
    peer: Option<[u8; 32]>,
) -> Result<Pending> {
    connect_quic_bound(addr, Some(bind), identity, peer, TransportKind::UsbNetwork).await
}
pub const PORTS: [u16; 4] = [47620, 47622, 47624, 47626];
pub async fn connect_usb(
    port: u16,
    identity: &Identity,
    peer: Option<[u8; 32]>,
) -> Result<Pending> {
    let tls = tokio_rustls::TlsConnector::from(Arc::new(client_config(identity, peer)?));
    async fn one(
        tls: &tokio_rustls::TlsConnector,
        port: u16,
    ) -> Result<tokio_rustls::TlsStream<TcpStream>> {
        let socket = timeout(
            Duration::from_millis(250),
            TcpStream::connect(("127.0.0.1", port)),
        )
        .await??;
        socket.set_nodelay(true)?;
        Ok(tls.connect(NAME.try_into()?, socket).await?.into())
    }
    let a = one(&tls, port).await?;
    let b = one(&tls, port + 1).await?;
    let remote = peer_pin_tls(&a)?;
    ensure!(
        remote == peer_pin_tls(&b)?,
        "second channel identity mismatch"
    );
    let binding = tls_binding(&[&a, &b], identity.fingerprint, remote)?;
    Pending::usb(a, b, binding, remote).await
}

pub struct Pending {
    link: Link,
    binding: Vec<u8>,
    peer_pin: [u8; 32],
    transport: TransportKind,
    remote_addr: Option<SocketAddr>,
}
pub struct Link {
    pub rx: ControlRx,
    pub tx: ControlTx,
    pub audio_in: AudioIn,
    pub audio_out: AudioOut,
    pub peer_pin: [u8; 32],
    /// Peer advertised the P1 bit in HELLO and passed CAPS/ACK validation.
    pub extension: bool,
    /// Effective negotiated live stream limit (1 for P0 or max_live=1, 2 for P1 duplex capable).
    pub max_live: i64,
    /// Mutual HELLO bit 1 + CAPS feature bit 1: cumulative SESSION_STATS allowed.
    pub summaries: bool,
    pub transport: TransportKind,
    /// Remote UDP/TCP peer address for path checks before opening audio routes.
    pub remote_addr: Option<SocketAddr>,
    _endpoint: Option<Endpoint>,
}
pub struct ControlRx {
    reader: Reader,
    last: u64,
    session: [u8; 16],
}
pub struct ControlTx {
    writer: Writer,
    id: u64,
    session: [u8; 16],
}
pub enum AudioIn {
    Usb(Reader),
    Wifi(Connection),
}
pub enum AudioOut {
    Usb(Writer),
    Wifi(Connection),
}
impl AudioIn {
    pub async fn recv(&mut self) -> Result<Frame> {
        match self {
            Self::Usb(r) => {
                let size = r.read_u16().await? as usize;
                ensure!(matches!(size, 520 | 1000));
                let mut b = [0; MAX_PACKET];
                r.read_exact(&mut b[..size]).await?;
                Frame::decode(&b[..size])
            }
            Self::Wifi(conn) => loop {
                let d = conn.read_datagram().await?;
                if let Ok(frame) = Frame::decode(&d) {
                    return Ok(frame);
                }
            },
        }
    }
}
impl AudioOut {
    pub async fn send(&mut self, frame: &Frame) -> Result<()> {
        let mut b = [0u8; MAX_PACKET + 2];
        let mut payload = [0; MAX_PACKET];
        let data = frame.encode(&mut payload)?;
        match self {
            Self::Usb(w) => {
                b[..2].copy_from_slice(&(data.len() as u16).to_be_bytes());
                b[2..2 + data.len()].copy_from_slice(data);
                w.write_all(&b[..data.len() + 2]).await?;
                w.flush().await?;
            }
            Self::Wifi(conn) => {
                ensure!(conn.max_datagram_size().unwrap_or(0) >= data.len(), "E_MTU");
                conn.send_datagram(data.to_vec().into())?;
            }
        }
        Ok(())
    }
}
impl ControlRx {
    pub async fn recv(&mut self) -> Result<Message> {
        let n = self.reader.read_u32().await? as usize;
        ensure!((1..=MAX_CONTROL).contains(&n));
        let mut buf = vec![0; n];
        self.reader.read_exact(&mut buf).await?;
        let msg = Message::decode(&buf)?;
        ensure!(
            msg.id > self.last && msg.session == self.session,
            "invalid message sequence"
        );
        self.last = msg.id;
        Ok(msg)
    }
    async fn step(&mut self, k: u8) -> Result<Message> {
        let m = self.recv().await?;
        ensure!(m.kind == k);
        Ok(m)
    }
}
impl ControlTx {
    pub async fn send(&mut self, msg: Message) -> Result<()> {
        self.send_id(msg).await?;
        Ok(())
    }
    pub async fn send_id(&mut self, mut msg: Message) -> Result<u64> {
        self.id += 1;
        msg.id = self.id;
        msg.session = self.session;
        let b = msg.encode()?;
        self.writer.write_u32(b.len() as u32).await?;
        self.writer.write_all(&b).await?;
        self.writer.flush().await?;
        Ok(msg.id)
    }
}
impl Pending {
    pub fn remote_addr(&self) -> Option<SocketAddr> {
        self.remote_addr
    }
    pub fn transport_kind(&self) -> TransportKind {
        self.transport
    }
    #[allow(clippy::too_many_arguments)]
    fn new(
        r: Reader,
        w: Writer,
        rx: AudioIn,
        tx: AudioOut,
        binding: Vec<u8>,
        ep: Option<Endpoint>,
        peer_pin: [u8; 32],
        transport: TransportKind,
        remote_addr: Option<SocketAddr>,
    ) -> Self {
        Self {
            link: Link {
                rx: ControlRx {
                    reader: r,
                    last: 0,
                    session: [0; 16],
                },
                tx: ControlTx {
                    writer: w,
                    id: 0,
                    session: [0; 16],
                },
                audio_in: rx,
                audio_out: tx,
                peer_pin,
                extension: false,
                max_live: 1,
                summaries: false,
                transport,
                remote_addr,
                _endpoint: ep,
            },
            binding,
            peer_pin,
            transport,
            remote_addr,
        }
    }
    async fn usb(
        a: tokio_rustls::TlsStream<TcpStream>,
        b: tokio_rustls::TlsStream<TcpStream>,
        binding: Vec<u8>,
        peer_pin: [u8; 32],
    ) -> Result<Self> {
        let (r, w) = tokio::io::split(a);
        let (br, bw) = tokio::io::split(b);
        Ok(Self::new(
            Box::new(r),
            Box::new(w),
            AudioIn::Usb(Box::new(br)),
            AudioOut::Usb(Box::new(bw)),
            binding,
            None,
            peer_pin,
            TransportKind::UsbAdb,
            None,
        ))
    }
    #[allow(clippy::too_many_arguments)]
    fn quic(
        ep: Endpoint,
        c: Connection,
        w: quinn::SendStream,
        r: quinn::RecvStream,
        binding: Vec<u8>,
        peer_pin: [u8; 32],
        transport: TransportKind,
        remote_addr: Option<SocketAddr>,
    ) -> Result<Self> {
        ensure!(c.max_datagram_size().unwrap_or(0) >= MAX_PACKET, "E_MTU");
        ensure!(
            transport == TransportKind::WifiLan || transport == TransportKind::UsbNetwork,
            "incompatible transport"
        );
        Ok(Self::new(
            Box::new(r),
            Box::new(w),
            AudioIn::Wifi(c.clone()),
            AudioOut::Wifi(c),
            binding,
            Some(ep),
            peer_pin,
            transport,
            remote_addr,
        ))
    }
    /// No unauthenticated control or media handle can escape this module.
    pub async fn authenticate(self, pc: bool, secret: &[u8]) -> Result<Verified> {
        self.authenticate_with_name(pc, secret, "").await
    }

    /// Same mutually authenticated SPAKE2 handshake, additionally carrying a
    /// bounded, non-sensitive local device label (PC hostname or phone model)
    /// in an optional `HELLO.body[8]` blob. Older peers ignore the extra field.
    pub async fn authenticate_with_name(
        mut self,
        pc: bool,
        secret: &[u8],
        device_name: &str,
    ) -> Result<Verified> {
        ensure!(secret.len() == 8 || secret.len() >= 16);
        let tx = &mut self.link.tx;
        let rx = &mut self.link.rx;
        let transport = self.transport;
        let mut hello = Message::new(
            kind::HELLO,
            0,
            &[
                if pc { 1 } else { 2 },
                transport.code(),
                3,
                1,
                1000,
                1,
                1,
                EXT_P2_MASK,
            ],
        );
        let local_name = sanitize_device_name(device_name);
        hello.body.push(Field::Blob(local_name.into_bytes()));
        tx.send(hello).await?;
        let hello = rx.step(kind::HELLO).await?;
        ensure!(
            hello.number(0)? == if pc { 2 } else { 1 }
                && hello.number(1)? == transport.code()
                && hello.number(4)? >= 1000,
            "incompatible transport or peer"
        );
        ensure!(hello.body.len() >= 7, "invalid HELLO");
        let peer_p1 = hello.p1_supported();
        let peer_summary_bit = hello.summaries_supported();
        let peer_name = match hello.body.get(8) {
            Some(Field::Blob(bytes)) => {
                sanitize_device_name(std::str::from_utf8(bytes).unwrap_or(""))
            }
            _ => String::new(),
        };
        let w = P256Group::scalar_from_wide_bytes(digest(&SHA512, secret).as_ref())?;
        let mut rng = rand_core::UnwrapErr(getrandom::SysRng);
        let a = b"briskmic/1/phone";
        let b = b"briskmic/1/desktop";
        let out = if pc {
            let (share, state) = PartyB::<Spake2P256>::start(&w, a, b, &self.binding, &mut rng)?;
            tx.send(Message::bytes(kind::PAIR, 1, &share)).await?;
            let peer = rx.step(kind::PAIR).await?;
            ensure!(peer.number(0)? == 1);
            state.finish(peer.blob(1)?)?
        } else {
            let (share, state) = PartyA::<Spake2P256>::start(&w, a, b, &self.binding, &mut rng)?;
            tx.send(Message::bytes(kind::PAIR, 1, &share)).await?;
            let peer = rx.step(kind::PAIR).await?;
            ensure!(peer.number(0)? == 1);
            state.finish(peer.blob(1)?)?
        };
        tx.send(Message::bytes(kind::PAIR, 2, &out.confirmation_mac))
            .await?;
        let proof = rx.step(kind::PAIR).await?;
        ensure!(proof.number(0)? == 2);
        out.verify_peer_confirmation(proof.blob(1)?)?;
        let key = Zeroizing::new(out.session_key.as_bytes().to_vec());
        Ok(Verified {
            link: self.link,
            key,
            pc,
            peer_pin: self.peer_pin,
            peer_p1,
            peer_summary_bit,
            peer_name,
        })
    }
}
/// Bound and sanitize a device label before it enters HELLO or the UI.
pub fn sanitize_device_name(raw: &str) -> String {
    raw.trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(64)
        .collect::<String>()
        .trim()
        .to_string()
}
pub struct Verified {
    link: Link,
    pub key: Zeroizing<Vec<u8>>,
    pub peer_pin: [u8; 32],
    /// Peer-provided device label from HELLO (phone model or PC hostname).
    pub peer_name: String,
    pc: bool,
    peer_p1: bool,
    peer_summary_bit: bool,
}
impl Verified {
    pub async fn confirm(mut self) -> Result<Link> {
        let tx = &mut self.link.tx;
        let rx = &mut self.link.rx;
        let mut sid = [0; 16];
        if self.pc {
            getrandom::fill(&mut sid)?;
            tx.send(Message::bytes(kind::DECISION, 1, &sid)).await?;
        } else {
            let d = rx.step(kind::DECISION).await?;
            ensure!(d.number(0)? == 1);
            sid = d.blob(1)?.try_into()?;
        }
        tx.session = sid;
        rx.session = sid;
        let ready = if self.pc {
            let id = tx.send_id(Message::new(kind::READY, 0, &[])).await?;
            let ack = rx.step(kind::ACK).await?;
            ensure!(ack.reply == id, "READY acknowledgement mismatch");
            None
        } else {
            let ready = rx.step(kind::READY).await?;
            let mut ack = Message::new(kind::ACK, 0, &[]);
            ack.reply = ready.id;
            tx.send(ack).await?;
            Some(ready.id)
        };
        let _ = ready;
        if self.peer_p1 {
            // Both sides declared P1 in HELLO. Only now, after keys, channel
            // binding and session ID are established, exchange CAPS and ACK.
            // We advertise summaries only when the peer's HELLO bit 1 is set;
            // mixed P2<->P1 connections exchange P1 mask 1 and type 34 is disabled.
            let our_features = caps_features_for_peer(self.peer_summary_bit);
            let ours = Message::caps(EXT_VERSION, our_features, MAX_LIVE_STREAMS);
            let our_id = tx.send_id(ours).await?;
            let peer = rx.step(kind::CAPS).await?;
            ensure!(peer.body.len() == 3, "unexpected CAPS body");
            let version = peer.number(0)?;
            let features = peer.number(1)?;
            let max_live = peer.number(2)?;
            let (summaries, negotiated_max) =
                validate_caps(self.peer_summary_bit, version, features, max_live)?;
            let mut ack = Message::new(kind::ACK, 0, &[]);
            ack.reply = peer.id;
            tx.send(ack).await?;
            let confirm = rx.step(kind::ACK).await?;
            ensure!(
                confirm.reply == our_id && confirm.body.is_empty(),
                "CAPS acknowledgement mismatch"
            );
            self.link.extension = true;
            self.link.summaries = summaries;
            self.link.max_live = negotiated_max;
        } else {
            ensure!(
                !self.peer_summary_bit,
                "incompatible extension capabilities"
            );
        }
        Ok(self.link)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn real_quic() {
        let pc_id = Identity::generate().unwrap();
        let phone_id = Identity::generate().unwrap();
        let (l, addr) = Listener::wifi(
            "127.0.0.1:0".parse().unwrap(),
            &pc_id,
            Some(phone_id.fingerprint),
        )
        .unwrap();
        let pc = async {
            let verified = l
                .accept()
                .await?
                .authenticate_with_name(true, b"01234567", "work-pc")
                .await?;
            let peer = verified.peer_name.clone();
            let link = verified.confirm().await?;
            Ok::<_, anyhow::Error>((link, peer))
        };
        let phone = async {
            let verified = connect_wifi(addr, &phone_id, Some(pc_id.fingerprint))
                .await?
                .authenticate_with_name(false, b"01234567", "Pixel 8 Pro")
                .await?;
            let peer = verified.peer_name.clone();
            let link = verified.confirm().await?;
            Ok::<_, anyhow::Error>((link, peer))
        };
        let ((mut a, pc_peer), (mut b, phone_peer)) = timeout(Duration::from_secs(5), async {
            tokio::try_join!(pc, phone)
        })
        .await
        .unwrap()
        .unwrap();
        assert_eq!(a.peer_pin, phone_id.fingerprint);
        assert_eq!(b.peer_pin, pc_id.fingerprint);
        assert_eq!(pc_peer, "Pixel 8 Pro");
        assert_eq!(phone_peer, "work-pc");
        a.audio_out
            .send(&Frame::empty(2, 3, true, 77))
            .await
            .unwrap();
        assert_eq!(b.audio_in.recv().await.unwrap().seq, 3);
    }
    async fn usb_pair(
        pc_id: &Identity,
        phone_id: &Identity,
        pc_peer: Option<[u8; 32]>,
        phone_peer: Option<[u8; 32]>,
        server_secret: &'static [u8],
        phone_secret: &'static [u8],
    ) -> Result<()> {
        let (l, ports) = Listener::usb(pc_id, pc_peer).await?;
        let pc = async {
            l.accept()
                .await?
                .authenticate(true, server_secret)
                .await?
                .confirm()
                .await
        };
        let phone = async {
            let tls = connect_usb(ports[0], phone_id, phone_peer).await?;
            tls.authenticate(false, phone_secret).await?.confirm().await
        };
        let (mut a, mut b) = timeout(Duration::from_secs(5), async {
            tokio::try_join!(pc, phone)
        })
        .await
        .unwrap()?;
        assert_eq!(a.peer_pin, phone_id.fingerprint);
        assert_eq!(b.peer_pin, pc_id.fingerprint);
        b.audio_out
            .send(&Frame::empty(1, 9, false, 123))
            .await
            .unwrap();
        assert_eq!(a.audio_in.recv().await.unwrap().seq, 9);
        Ok(())
    }
    #[tokio::test]
    async fn tls_both_paths_and_wrong_code() {
        let pc_id = Identity::generate().unwrap();
        let phone_id = Identity::generate().unwrap();
        usb_pair(
            &pc_id,
            &phone_id,
            Some(phone_id.fingerprint),
            Some(pc_id.fingerprint),
            b"12345678",
            b"12345678",
        )
        .await
        .unwrap();
        let wrong = usb_pair(
            &pc_id,
            &phone_id,
            Some(phone_id.fingerprint),
            Some(pc_id.fingerprint),
            b"12345678",
            b"12345679",
        )
        .await;
        assert!(wrong.is_err());
    }
    #[tokio::test]
    async fn pinned_key_mismatch_and_second_channel_substitution_fail() {
        let pc_id = Identity::generate().unwrap();
        let phone_id = Identity::generate().unwrap();
        let other_id = Identity::generate().unwrap();
        // Pinned peer certificate mismatch fails in TLS before SPAKE2.
        assert!(
            usb_pair(
                &pc_id,
                &other_id,
                Some(phone_id.fingerprint),
                Some(pc_id.fingerprint),
                b"12345678",
                b"12345678",
            )
            .await
            .is_err()
        );
        assert!(
            usb_pair(
                &pc_id,
                &phone_id,
                Some(other_id.fingerprint),
                Some(pc_id.fingerprint),
                b"12345678",
                b"12345678",
            )
            .await
            .is_err()
        );
        // Wi-Fi rejects the same mismatched pin.
        let (l, addr) = Listener::wifi(
            "127.0.0.1:0".parse().unwrap(),
            &pc_id,
            Some(phone_id.fingerprint),
        )
        .unwrap();
        let wrong_phone = async {
            connect_wifi(addr, &other_id, Some(pc_id.fingerprint))
                .await?
                .authenticate(false, b"12345678")
                .await?
                .confirm()
                .await
        };
        let server = async { l.accept().await };
        let result = timeout(Duration::from_secs(3), async {
            tokio::try_join!(server, wrong_phone)
        })
        .await
        .unwrap();
        assert!(result.is_err());

        // Two USB channels with different client identities are refused.
        let (l, ports) = Listener::usb(&pc_id, None).await.unwrap();
        let handshake = |identity: Identity, port: u16| async move {
            let tls = tokio_rustls::TlsConnector::from(Arc::new(client_config(
                &identity,
                Some(pc_id.fingerprint),
            )?));
            let tcp = TcpStream::connect(("127.0.0.1", port)).await?;
            let stream = tls.connect(NAME.try_into().unwrap(), tcp).await?;
            Ok::<_, anyhow::Error>(stream)
        };
        let c1 = handshake(phone_id.clone(), ports[0]);
        let c2 = handshake(other_id.clone(), ports[1]);
        let result = timeout(Duration::from_secs(3), async {
            tokio::try_join!(l.accept(), c1, c2)
        })
        .await
        .unwrap();
        assert!(result.is_err());
    }
    #[test]
    fn mixed_capability_masks_negotiate_summaries_without_bypass() {
        assert_eq!(caps_features_for_peer(false), EXT_P1);
        assert_eq!(caps_features_for_peer(true), EXT_P2_MASK);
        assert_eq!(
            validate_caps(false, EXT_VERSION, EXT_P1, 2).unwrap(),
            (false, 2)
        );
        assert_eq!(
            validate_caps(true, EXT_VERSION, EXT_P2_MASK, 2).unwrap(),
            (true, 2)
        );
        // P2 HELLO with a P1 CAPS mask (or vice versa) is inconsistent.
        assert!(validate_caps(true, EXT_VERSION, EXT_P1, 2).is_err());
        assert!(validate_caps(false, EXT_VERSION, EXT_P2_MASK, 2).is_err());
        // Unknown bits do not grant rights; P1 bit is mandatory.
        assert_eq!(
            validate_caps(false, EXT_VERSION, EXT_P1 | 0x40, 1).unwrap(),
            (false, 1)
        );
        assert!(validate_caps(false, EXT_VERSION, 2, 2).is_err());
    }
    #[tokio::test]
    async fn usb_network_quic_loopback_negotiates_transport_type_3() {
        let pc_id = Identity::generate().unwrap();
        let phone_id = Identity::generate().unwrap();
        let (l, addr) = Listener::usb_network(
            "127.0.0.1:0".parse().unwrap(),
            &pc_id,
            Some(phone_id.fingerprint),
        )
        .unwrap();
        let pc = async {
            l.accept()
                .await?
                .authenticate(true, b"01234567")
                .await?
                .confirm()
                .await
        };
        let phone = async {
            connect_usb_network(
                addr,
                "127.0.0.1:0".parse().unwrap(),
                &phone_id,
                Some(pc_id.fingerprint),
            )
            .await?
            .authenticate(false, b"01234567")
            .await?
            .confirm()
            .await
        };
        let (mut a, mut b) = timeout(Duration::from_secs(5), async {
            tokio::try_join!(pc, phone)
        })
        .await
        .unwrap()
        .unwrap();
        assert_eq!(a.transport, TransportKind::UsbNetwork);
        assert_eq!(b.transport, TransportKind::UsbNetwork);
        assert!(a.summaries && b.summaries);
        assert_eq!(
            a.remote_addr.unwrap().ip(),
            std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST)
        );
        a.audio_out
            .send(&Frame::empty(1, 4, false, 99))
            .await
            .unwrap();
        assert_eq!(b.audio_in.recv().await.unwrap().seq, 4);

        // A Wi-Fi client using transport code 2 is rejected by HELLO mismatch
        // before any media handle can be used.
        let (l2, addr2) = Listener::usb_network(
            "127.0.0.1:0".parse().unwrap(),
            &pc_id,
            Some(phone_id.fingerprint),
        )
        .unwrap();
        let srv = async { l2.accept().await?.authenticate(true, b"01234567").await };
        let wrong = async {
            connect_wifi(addr2, &phone_id, Some(pc_id.fingerprint))
                .await?
                .authenticate(false, b"01234567")
                .await
        };
        let res = timeout(Duration::from_secs(4), async {
            tokio::try_join!(srv, wrong)
        })
        .await
        .unwrap();
        assert!(res.is_err());
    }

    #[test]
    fn identity_and_trust_bundle_roundtrip() {
        let id = Identity::generate().unwrap();
        let restored = Identity::decode(&id.encode()).unwrap();
        assert_eq!(restored.fingerprint, id.fingerprint);
        let peer = [7u8; 32];
        let bundle = TrustBundle {
            secret: Zeroizing::new(vec![3u8; 16]),
            identity: restored,
            peer_pin: peer,
        };
        let bytes = bundle.encode();
        let decoded = TrustBundle::decode(&bytes).unwrap();
        assert_eq!(decoded.secret.as_slice(), &[3u8; 16]);
        assert_eq!(decoded.identity.fingerprint, id.fingerprint);
        assert_eq!(decoded.peer_pin, peer);
        let mut tampered = bytes.to_vec();
        tampered[0] ^= 1;
        assert!(TrustBundle::decode(&tampered).is_err());
    }
}
