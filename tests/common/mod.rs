//! A phone made of a few lines: it reads the code of the card and speaks
//! https, taking any certificate as someone who pressed "continue".

#![allow(dead_code)]

use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::time::Duration;

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{ClientConfig, ClientConnection, DigitallySignedStruct, SignatureScheme, StreamOwned};
use serde_json::Value;

#[derive(Debug)]
struct Anyone;

impl ServerCertVerifier for Anyone {
    fn verify_server_cert(
        &self,
        _: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Ok(HandshakeSignatureValid::assertion())
    }

    fn verify_tls13_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Ok(HandshakeSignatureValid::assertion())
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        vec![SignatureScheme::ECDSA_NISTP256_SHA256]
    }
}

/// One connection of the phone.
pub struct Line {
    stream: StreamOwned<ClientConnection, TcpStream>,
    host: String,
}

impl Line {
    /// Connect to the plugin on this computer, at `port`.
    pub fn to(port: u16) -> io::Result<Self> {
        #[allow(deprecated)]
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let config = ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(io::Error::other)?
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(Anyone))
            .with_no_client_auth();
        let name = ServerName::try_from("localhost").map_err(io::Error::other)?;
        let session = ClientConnection::new(Arc::new(config), name).map_err(io::Error::other)?;
        let stream = TcpStream::connect(("127.0.0.1", port))?;
        stream.set_read_timeout(Some(Duration::from_secs(10)))?;
        Ok(Self {
            stream: StreamOwned::new(session, stream),
            host: format!("localhost:{port}"),
        })
    }

    /// Send a request as it is written; the status and the body.
    pub fn raw(&mut self, request: &[u8]) -> io::Result<(u16, String)> {
        self.stream.write_all(request)?;
        self.stream.flush()?;
        let mut got = Vec::new();
        let mut piece = [0; 4096];
        loop {
            let text = String::from_utf8_lossy(&got).into_owned();
            if let Some((head, body)) = text.split_once("\r\n\r\n") {
                let length = head
                    .lines()
                    .find_map(|line| line.strip_prefix("Content-Length: "))
                    .and_then(|length| length.parse::<usize>().ok())
                    .ok_or(io::ErrorKind::InvalidData)?;
                if body.len() >= length {
                    let status = head.get(9..12).and_then(|status| status.parse().ok());
                    return Ok((status.ok_or(io::ErrorKind::InvalidData)?, body.to_owned()));
                }
            }
            let count = self.stream.read(&mut piece)?;
            if count == 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            got.extend_from_slice(&piece[..count]);
        }
    }

    pub fn get(&mut self, path: &str) -> io::Result<(u16, String)> {
        let request = format!("GET {path} HTTP/1.1\r\nHost: {}\r\n\r\n", self.host);
        self.raw(request.as_bytes())
    }

    pub fn post(&mut self, path: &str, more: &str, body: &[u8]) -> io::Result<(u16, Value)> {
        let mut request = format!(
            "POST {path} HTTP/1.1\r\nHost: {host}\r\nOrigin: https://{host}\r\n{more}Content-Length: {}\r\n\r\n",
            body.len(),
            host = self.host,
        )
        .into_bytes();
        request.extend_from_slice(body);
        let (status, body) = self.raw(&request)?;
        Ok((status, serde_json::from_str(&body).unwrap_or_default()))
    }

    /// Join with the code of a card, which ends with the secret.
    pub fn join(&mut self, code: &str) -> io::Result<Option<String>> {
        let secret = code.split('#').nth(1).unwrap_or(code);
        let body = serde_json::json!({ "code": secret }).to_string();
        let (status, answer) = self.post("/hello", "", body.as_bytes())?;
        let run = answer["run"].as_str().map(str::to_owned);
        Ok(run.filter(|_| status == 200))
    }

    pub fn feed(&mut self, run: &str, turn: u64, body: &[u8]) -> io::Result<(u16, Value)> {
        let more = format!("X-Run: {run}\r\nX-Turn: {turn}\r\n");
        self.post("/feed", &more, body)
    }
}

/// One record of a body, as `src/wire.rs` says.
pub fn record(kind: u8, flags: u8, at: f64, data: &[u8]) -> Vec<u8> {
    let mut out = vec![kind, flags, 0, 0];
    out.extend(u32::try_from(data.len()).unwrap().to_le_bytes());
    out.extend(at.to_le_bytes());
    out.extend(data);
    out
}

/// The code in a card, read from its pixels.
pub fn code_of(rgba: &[u8], width: u32, height: u32) -> Option<String> {
    let light = |x: usize, y: usize| rgba[(y * width as usize + x) * 4 + 1];
    let (width, height) = (width as usize, height as usize);
    let mut image = rqrr::PreparedImage::prepare_from_greyscale(width, height, light);
    let grid = image.detect_grids().into_iter().next()?;
    grid.decode().ok().map(|(_, text)| text)
}

/// Whether the picture is red on the left and blue on the right.
pub fn is_red_and_blue(rgba: &[u8], width: u32) -> bool {
    let left = &rgba[8..12];
    let right = &rgba[(width as usize - 3) * 4..][..4];
    left[0] > 220 && left[2] < 35 && right[2] > 220 && right[0] < 35
}
