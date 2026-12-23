//! Drive the webrtc-rs protocol core in the shared feed's own task. The
//! connected socket is the only network path for ICE, DTLS and SRTP.

use std::net::SocketAddr;
use std::time::{Duration, Instant};

use bytes::BytesMut;
use rtc::peer_connection::event::RTCPeerConnectionEvent;
use rtc::peer_connection::message::RTCMessage;
use rtc::peer_connection::state::RTCPeerConnectionState;
use rtc::rtcp::payload_feedbacks::picture_loss_indication::PictureLossIndication;
use rtc::sansio::Protocol;
use rtc::shared::{TaggedBytesMut, TransportContext, TransportProtocol};
use tokio::net::UdpSocket;

use super::camera::{Failure, Feed, Video};
use super::{Error, Signaling, peer};

#[cfg(test)]
mod tests;

const FRAME_WAIT: Duration = Duration::from_secs(10);

struct Connection {
    socket: UdpSocket,
    local: SocketAddr,
    remote: SocketAddr,
    session: peer::Session,
    ssrc: Option<u32>,
    video: Video,
    next_pli: Instant,
}

impl From<std::io::Error> for Error {
    fn from(_: std::io::Error) -> Self {
        Self::Unavailable
    }
}

impl From<Error> for Failure {
    fn from(error: Error) -> Self {
        match error {
            Error::Invalid => Self::Unsupported,
            Error::Unavailable => Self::Unreachable,
        }
    }
}

pub(super) async fn receive(signaling: Signaling, peer: SocketAddr, feed: &Feed) -> Failure {
    let setup = Connection::connect(signaling, peer);
    let mut connection = match tokio::time::timeout(FRAME_WAIT, setup).await {
        Ok(Ok(connection)) => connection,
        Ok(Err(error)) => return error.into(),
        Err(_) => return Failure::Unreachable,
    };
    // Only a complete, decodable frame renews the deadline, not a packet
    // flood, data channel, or a running ICE exchange with no video.
    let mut buffer = vec![0; 65536];
    loop {
        match tokio::time::timeout(FRAME_WAIT, connection.frame(feed, &mut buffer)).await {
            Ok(Ok(())) => {}
            Ok(Err(failure)) => return failure,
            Err(_) => return Failure::Unreachable,
        }
    }
}

impl Connection {
    async fn connect(signaling: Signaling, peer: SocketAddr) -> Result<Self, Error> {
        // Ask the kernel for the route to Moonraker, without sending a
        // packet. Advertise this one interface, never the host's other IPs.
        let any = if peer.is_ipv4() {
            "0.0.0.0:0"
        } else {
            "[::]:0"
        };
        let route = UdpSocket::bind(any).await?;
        route.connect(peer).await?;
        let socket = UdpSocket::bind((route.local_addr()?.ip(), 0)).await?;
        let local = socket.local_addr()?;
        let mut session = peer::negotiate(signaling, local, peer).await?;
        let remote = match session.remote {
            Some(addr) => addr,
            None => incoming_check(&socket, local, peer, &mut session).await?,
        };
        socket.connect(remote).await?;
        Ok(Self {
            socket,
            local,
            remote,
            session,
            ssrc: None,
            video: Video::default(),
            next_pli: Instant::now(),
        })
    }

    async fn frame(&mut self, feed: &Feed, buffer: &mut [u8]) -> Result<(), Failure> {
        loop {
            self.flush().await?;
            self.events()?;
            if self.media(feed)? {
                return Ok(());
            }
            self.step(buffer).await?;
        }
    }

    async fn flush(&mut self) -> Result<(), Error> {
        while let Some(out) = self.session.pc.poll_write() {
            if out.transport.peer_addr != self.remote {
                return Err(Error::Invalid);
            }
            self.socket.send(&out.message).await?;
        }
        Ok(())
    }

    fn events(&mut self) -> Result<(), Failure> {
        while let Some(event) = self.session.pc.poll_event() {
            if matches!(
                event,
                RTCPeerConnectionEvent::OnConnectionStateChangeEvent(
                    RTCPeerConnectionState::Failed | RTCPeerConnectionState::Closed
                )
            ) {
                return Err(Failure::Unreachable);
            }
        }
        Ok(())
    }

    fn media(&mut self, feed: &Feed) -> Result<bool, Failure> {
        while let Some(incoming) = self.session.pc.poll_read() {
            let RTCMessage::RtpPacket(_, packet) = incoming.message else {
                continue;
            };
            let h = packet.header;
            let format = self
                .session
                .formats
                .iter()
                .find(|f| f.payload == h.payload_type)
                .ok_or(Failure::Unsupported)?;
            if *self.ssrc.get_or_insert(h.ssrc) != h.ssrc {
                return Err(Failure::Unsupported);
            }
            let sent = self.video.push(
                feed,
                h.sequence_number,
                h.timestamp,
                h.marker,
                &packet.payload,
            )?;
            if format.pli && self.video.needs_keyframe() {
                self.request_keyframe(h.ssrc);
            }
            if sent {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Request a clean IDR at startup or after unrecoverable packet loss.
    /// Don't let a damaged stream drive feedback at packet rate.
    fn request_keyframe(&mut self, media_ssrc: u32) {
        let now = Instant::now();
        if now < self.next_pli {
            return;
        }
        self.next_pli = now + Duration::from_secs(2);
        let pc = &mut self.session.pc;
        let Some(id) = pc.get_receivers().next() else {
            return;
        };
        if let Some(mut receiver) = pc.rtp_receiver(id) {
            let pli = PictureLossIndication {
                sender_ssrc: 0,
                media_ssrc,
            };
            let _ = receiver.write_rtcp(now, vec![Box::new(pli)]);
        }
    }

    async fn step(&mut self, buffer: &mut [u8]) -> Result<(), Error> {
        let pc = &mut self.session.pc;
        let timer = pc
            .poll_timeout()
            .unwrap_or_else(|| Instant::now() + FRAME_WAIT);
        tokio::select! {
            () = tokio::time::sleep_until(timer.into()) => pc.handle_timeout(Instant::now())?,
            received = self.socket.recv_from(buffer) => {
                let (size, peer_addr) = received?;
                if peer_addr == self.remote {
                    pc.handle_read(datagram(self.local, peer_addr, &buffer[..size]))?;
                }
            }
        }
        Ok(())
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        // A viewer leaving aborts the owning task. Best-effort DTLS close
        // notification, then drop the socket even if the network is blocked.
        let _ = self.session.pc.close();
        while let Some(out) = self.session.pc.poll_write() {
            if out.transport.peer_addr == self.remote {
                let _ = self.socket.try_send(&out.message);
            }
        }
    }
}

fn datagram(local_addr: SocketAddr, peer_addr: SocketAddr, bytes: &[u8]) -> TaggedBytesMut {
    TaggedBytesMut {
        now: Instant::now(),
        transport: TransportContext {
            local_addr,
            peer_addr,
            ecn: None,
            transport_protocol: TransportProtocol::UDP,
        },
        message: BytesMut::from(bytes),
    }
}

/// paxx can send its offer before gathering any candidates. In this case,
/// wait for the printer to initiate connectivity checks against our answer.
/// Only webrtc-rs can authenticate a check and produce a reply. Never send
/// that reply anywhere except the same printer socket it arrived from.
async fn incoming_check(
    socket: &UdpSocket,
    local: SocketAddr,
    peer: SocketAddr,
    session: &mut peer::Session,
) -> Result<SocketAddr, Error> {
    let mut buf = [0; 2048];
    loop {
        let (size, from) = socket.recv_from(&mut buf).await?;
        let bytes = &buf[..size];
        if !super::permits(peer, from) || !rtc::stun::message::is_stun_message(bytes) {
            continue;
        }
        session.pc.handle_read(datagram(local, from, bytes))?;
        if let Some(reply) = session.pc.poll_write() {
            if reply.transport.peer_addr != from {
                return Err(Error::Invalid);
            }
            socket.send_to(&reply.message, from).await?;
            return Ok(from);
        }
    }
}
