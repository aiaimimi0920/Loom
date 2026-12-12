//! Borrow immutable media for the one synchronous writer of an upgraded server socket.
//! No extensions, masking, fragmentation, or concurrent sends are negotiated here.
//! Control traffic, reads and the close handshake stay with tungstenite.
use std::io::{self, IoSlice, Read, Write};
use tungstenite::{
    protocol::frame::{
        coding::{Data, OpCode},
        FrameHeader,
    },
    WebSocket,
};

// The largest unmasked RFC 6455 header and the per-viewer Wall metadata.
const PREFIX: usize = 10 + loom_protocol::wall::media::WALL_MEDIA_HEADER_LEN;

pub(super) struct Ready<'a, S>(&'a mut WebSocket<S>);

/// Drain queued control replies *before* the final grant and epoch checks.
/// Holding this borrow prevents another socket read from queuing a fresh reply.
pub(super) fn prepare<S: Read + Write>(
    socket: &mut WebSocket<S>,
) -> tungstenite::Result<Ready<'_, S>> {
    socket.flush()?;
    if !socket.can_write() {
        return Err(tungstenite::Error::ConnectionClosed);
    }
    Ok(Ready(socket))
}

/// Any error is terminal: a short frame cannot be followed by a close handshake.
pub(super) fn binary<S: Read + Write>(
    Ready(socket): Ready<'_, S>,
    metadata: &[u8],
    pixels: &[u8],
) -> tungstenite::Result<()> {
    let header = FrameHeader {
        opcode: OpCode::Data(Data::Binary),
        ..Default::default()
    };
    let length = (metadata.len() + pixels.len()) as u64;
    let mut prefix = [0; PREFIX];
    let mut cursor = &mut prefix[..];
    header.format(length, &mut cursor)?;
    cursor.write_all(metadata)?;
    let used = PREFIX - cursor.len();
    if used + pixels.len() > socket.get_config().max_write_buffer_size {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "media write exceeds socket budget",
        )
        .into());
    }
    let stream = socket.get_mut();
    let mut parts = &mut [IoSlice::new(&prefix[..used]), IoSlice::new(pixels)][..];
    // TCP can gather both slices; TLS can consume just the first or a partial
    // slice. Preserve its own deadline, cancellation and buffer limits.
    while !parts.is_empty() {
        match stream.write_vectored(parts) {
            Ok(0) => return Err(io::Error::from(io::ErrorKind::WriteZero).into()),
            Ok(n) => IoSlice::advance_slices(&mut parts, n),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error.into()),
        }
    }
    stream.flush()?;
    Ok(())
}

#[cfg(test)]
#[path = "live_media_send_tests.rs"]
mod tests;
