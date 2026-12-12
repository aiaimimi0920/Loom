use super::*;
use std::io::Cursor;
use std::net::{TcpListener, TcpStream};
use std::time::{Duration, Instant};
use tungstenite::{protocol::Role, Message};

#[derive(Default)]
struct ShortStream {
    input: Cursor<Vec<u8>>,
    output: Vec<u8>,
    interrupt: bool,
    fail_at: Option<(usize, io::ErrorKind)>,
    payload_address: usize,
    borrowed: bool,
}

impl Read for ShortStream {
    fn read(&mut self, data: &mut [u8]) -> io::Result<usize> {
        self.input.read(data)
    }
}

impl Write for ShortStream {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        if std::mem::take(&mut self.interrupt) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let mut n = data.len().min(53);
        if let Some((at, kind)) = self.fail_at {
            if self.output.len() >= at {
                return if kind == io::ErrorKind::WriteZero {
                    Ok(0)
                } else {
                    Err(kind.into())
                };
            }
            n = n.min(at - self.output.len());
        }
        self.borrowed |= self.payload_address == data.as_ptr() as usize;
        self.output.extend_from_slice(&data[..n]);
        Ok(n)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn live_media_borrowed_frames_match_tungstenite_at_length_boundaries_and_short_writes() {
    for size in [1, 125, 126, 65535, 65536, 1920 * 1080 * 4] {
        let data = vec![0xA6; size];
        let mut reference = WebSocket::from_raw_socket(Cursor::new(Vec::new()), Role::Server, None);
        reference.send(Message::Binary(data.clone())).unwrap();
        for split in [0, 80].into_iter().filter(|x| *x < size) {
            let input = ShortStream {
                interrupt: true,
                payload_address: data[split..].as_ptr() as usize,
                ..Default::default()
            };
            let mut socket = WebSocket::from_raw_socket(input, Role::Server, None);
            binary(
                prepare(&mut socket).unwrap(),
                &data[..split],
                &data[split..],
            )
            .unwrap();
            assert!(socket.get_ref().borrowed);
            assert_eq!(&socket.get_ref().output, reference.get_ref().get_ref());
        }
    }
}

#[test]
fn live_media_preparation_allows_revocation_and_enforces_the_complete_wire_budget() {
    let stream = ShortStream {
        input: Cursor::new(vec![0x89, 0x80, 1, 2, 3, 4]),
        ..Default::default()
    };
    let mut socket = WebSocket::from_raw_socket(stream, Role::Server, None);
    socket.set_config(|c| {
        c.write_buffer_size = 0;
        c.max_write_buffer_size = 84;
    });
    socket.read().unwrap();
    {
        // A grant that was revoked during control I/O drops its prepared borrow.
        let _ready = prepare(&mut socket).unwrap();
    }
    assert_eq!(socket.get_ref().output, [0x8a, 0]);
    let error = binary(prepare(&mut socket).unwrap(), &[0; 80], &[1; 3]).unwrap_err();
    assert!(matches!(error, tungstenite::Error::Io(e) if e.kind() == io::ErrorKind::InvalidInput));
    assert_eq!(socket.get_ref().output, [0x8a, 0]);
}

#[test]
fn live_media_drains_pong_and_never_writes_pixels_after_close_or_failed_frame() {
    for (opcode, reply) in [(0x89, 0x8a), (0x88, 0x88)] {
        let stream = ShortStream {
            input: Cursor::new(vec![opcode, 0x80, 1, 2, 3, 4]),
            ..Default::default()
        };
        let mut socket = WebSocket::from_raw_socket(stream, Role::Server, None);
        socket.read().unwrap();
        let result = prepare(&mut socket).and_then(|ready| binary(ready, &[], &[77]));
        if opcode == 0x88 {
            assert!(result.is_err());
            assert_eq!(socket.get_ref().output, [reply, 0]);
        } else {
            result.unwrap();
            assert_eq!(socket.get_ref().output, [reply, 0, 0x82, 1, 77]);
        }
    }
    for kind in [
        io::ErrorKind::TimedOut,
        io::ErrorKind::WriteZero,
        io::ErrorKind::ConnectionAborted,
    ] {
        let stream = ShortStream {
            fail_at: Some((91, kind)),
            ..Default::default()
        };
        let mut socket = WebSocket::from_raw_socket(stream, Role::Server, None);
        let err = binary(prepare(&mut socket).unwrap(), &[4; 80], &[8; 500]).unwrap_err();
        assert!(matches!(err, tungstenite::Error::Io(e) if e.kind() == kind));
        assert_eq!(socket.get_ref().output.len(), 91);
    }
}

// This isolates the fan-out copy and synchronous TCP write, not encoding or remote presentation.
#[test]
#[ignore = "manual paired loopback sender measurement"]
fn live_media_loopback_fanout_cost() {
    for (size, wall) in [(1920 * 1080 * 4, false), (640 * 360 * 3, true)] {
        let bytes = vec![0x57; size];
        let metadata = if wall { &[0xAB; 80][..] } else { &[][..] };
        let full = [metadata, &bytes].concat();
        for count in [1, 2, 4] {
            let mut readers = Vec::new();
            let mut writers = Vec::new();
            for _ in 0..count {
                let listener = TcpListener::bind("127.0.0.1:0").unwrap();
                let mut peer = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
                peer.set_read_timeout(Some(Duration::from_secs(8))).unwrap();
                let stream = listener.accept().unwrap().0;
                stream
                    .set_write_timeout(Some(Duration::from_secs(8)))
                    .unwrap();
                writers.push(WebSocket::from_raw_socket(stream, Role::Server, None));
                let expected = full.clone();
                readers.push(std::thread::spawn(move || {
                    let mut frame = vec![0; expected.len() + 10];
                    for _ in 0..24 {
                        peer.read_exact(&mut frame).unwrap();
                        assert_eq!(&frame[..2], &[0x82, 127]);
                        assert_eq!(
                            u64::from_be_bytes(frame[2..10].try_into().unwrap()),
                            expected.len() as u64
                        );
                        assert_eq!(&frame[10..], expected);
                    }
                }));
            }
            let mut samples = [Vec::new(), Vec::new()];
            for _ in 0..6 {
                for mode in [0, 1, 1, 0] {
                    let started = Instant::now();
                    for socket in &mut writers {
                        if mode == 0 {
                            socket.send(Message::Binary(full.clone())).unwrap();
                        } else {
                            binary(prepare(socket).unwrap(), metadata, &bytes).unwrap();
                        }
                    }
                    samples[mode].push(started.elapsed().as_micros());
                }
            }
            for reader in readers {
                reader.join().unwrap();
            }
            for sample in &mut samples {
                sample.sort_unstable();
            }
            let median = |v: &[u128]| (v[5] + v[6]) / 2;
            println!("live_media_loopback viewers={count} bytes={size} old_us={} new_us={} old_max={} new_max={}",
                median(&samples[0]), median(&samples[1]), samples[0][11], samples[1][11]);
        }
    }
}
