//! Stream framing proofs for hgl-compiler#3529. The peer below writes literal
//! wire fields so the reader's proof does not depend on the writer.

use std::time::Duration;

use hgl_alloc_count::allocations;
use hgl_net::frame::{HEADER_LEN, Kind, MessageHead, Reader, Settings, Writer};
use hgl_net::{ChannelId, Error, SessionId, Time};

const SETTINGS: Settings = Settings {
    max_frame_bytes: HEADER_LEN as u32 + 4,
    max_message_bytes: 8,
    max_pending_bytes: 12,
    max_pending_messages: 3,
};

fn time(step: usize) -> Time {
    Time(Duration::from_millis(step as u64))
}

fn head(sequence: u64, channel: u64) -> MessageHead {
    MessageHead {
        kind: Kind::Data,
        session: SessionId(37),
        channel: ChannelId(channel),
        sequence,
    }
}

#[derive(Clone, Copy, Debug)]
struct Piece {
    message: MessageHead,
    offset: u32,
    total: u32,
    bytes: &'static [u8],
}

impl Piece {
    fn wire(self) -> Vec<u8> {
        let mut result = vec![1, self.message.kind as u8];
        result.extend_from_slice(&self.message.session.0.to_be_bytes());
        result.extend_from_slice(&self.message.channel.0.to_be_bytes());
        result.extend_from_slice(&self.message.sequence.to_be_bytes());
        result.extend_from_slice(&(self.bytes.len() as u32).to_be_bytes());
        result.extend_from_slice(&self.offset.to_be_bytes());
        result.extend_from_slice(&self.total.to_be_bytes());
        result.extend_from_slice(self.bytes);
        result
    }
}

type Delivered = (MessageHead, Vec<u8>);

fn arrived(
    reader: &mut Reader,
    now: Time,
    mut bytes: &[u8],
    seen: &mut Vec<Delivered>,
) -> Result<(), Error> {
    while !bytes.is_empty() {
        let used = reader.read(now, bytes)?;
        assert!(used > 0);
        bytes = &bytes[used..];
        if let Some(message) = reader.poll() {
            seen.push((message.head, message.bytes.to_vec()));
        }
    }
    Ok(())
}

fn decode(chunks: impl IntoIterator<Item = impl AsRef<[u8]>>) -> Result<Vec<Delivered>, Error> {
    let mut reader = Reader::new(SETTINGS).unwrap();
    let mut seen = Vec::new();
    for (step, chunk) in chunks.into_iter().enumerate() {
        arrived(&mut reader, time(step), chunk.as_ref(), &mut seen)?;
    }
    reader.finish(time(1_000))?;
    Ok(seen)
}

struct Stream {
    channel: u64,
    fragments: &'static [&'static [u8]],
    body: &'static [u8],
}

const STREAMS: [Stream; 3] = [
    Stream {
        channel: 11,
        fragments: &[b"ab", b"cd", b"ef"],
        body: b"abcdef",
    },
    Stream {
        channel: 7,
        fragments: &[b"ghi", b"jk"],
        body: b"ghijk",
    },
    Stream {
        channel: 3,
        fragments: &[b"l"],
        body: b"l",
    },
];

/// Walk every merge of three streams that keeps the fragment order of each.
/// First fragments receive their sequences in the order they are sent.
fn each_order(visit: &mut impl FnMut(&[Piece], &[Delivered])) {
    fn walk(
        sent: &mut [usize; 3],
        messages: &mut [Option<MessageHead>; 3],
        pieces: &mut Vec<Piece>,
        expected: &mut Vec<Delivered>,
        visit: &mut impl FnMut(&[Piece], &[Delivered]),
    ) {
        if expected.len() == STREAMS.len() {
            visit(pieces, expected);
            return;
        }
        for (
            stream,
            &Stream {
                channel,
                fragments,
                body,
            },
        ) in STREAMS.iter().enumerate()
        {
            let index = sent[stream];
            let Some(bytes) = fragments.get(index) else {
                continue;
            };
            if index == 0 {
                let sequence = messages.iter().flatten().count() as u64;
                messages[stream] = Some(head(sequence, channel));
            }
            let message = messages[stream].unwrap();
            let offset = fragments[..index]
                .iter()
                .map(|part| part.len())
                .sum::<usize>();
            pieces.push(Piece {
                message,
                offset: offset as u32,
                total: body.len() as u32,
                bytes,
            });
            sent[stream] += 1;
            let complete = sent[stream] == fragments.len();
            if complete {
                expected.push((message, body.to_vec()));
            }
            walk(sent, messages, pieces, expected, visit);
            if complete {
                expected.pop();
            }
            sent[stream] -= 1;
            pieces.pop();
            if index == 0 {
                messages[stream] = None;
            }
        }
    }
    walk(
        &mut [0; 3],
        &mut [None; 3],
        &mut Vec::new(),
        &mut Vec::new(),
        visit,
    );
}

#[test]
fn every_fragment_order_and_two_read_cut_delivers_the_same_messages() {
    let mut orders = 0;
    each_order(&mut |pieces, expected| {
        orders += 1;
        let stream: Vec<_> = pieces.iter().flat_map(|piece| piece.wire()).collect();
        assert_eq!(decode(stream.chunks(1)).unwrap(), expected);
        for cut in 0..=stream.len() {
            assert_eq!(
                decode([&stream[..cut], &stream[cut..]]).unwrap(),
                expected,
                "order {pieces:?}, cut {cut}"
            );
        }
    });
    assert_eq!(orders, 60);
}

#[test]
fn every_frame_cut_loss_repeat_and_arrival_after_eof() {
    each_order(&mut |pieces, expected| {
        let frames: Vec<_> = pieces.iter().map(|piece| piece.wire()).collect();
        for (index, frame) in frames.iter().enumerate() {
            for cut in 1..frame.len() {
                assert_eq!(
                    decode(
                        frames[..index]
                            .iter()
                            .map(Vec::as_slice)
                            .chain([&frame[..cut]])
                    ),
                    Err(Error::Short),
                    "order {pieces:?}, frame {index}, cut {cut}"
                );
            }

            let mut reader = Reader::new(SETTINGS).unwrap();
            let mut seen = Vec::new();
            let loss = frames
                .iter()
                .enumerate()
                .filter(|(i, _)| *i != index)
                .try_for_each(|(step, bytes)| arrived(&mut reader, time(step), bytes, &mut seen))
                .and_then(|()| reader.finish(time(100)));
            let piece = pieces[index];
            let detectable = piece.bytes.len() != piece.total as usize
                || pieces[index + 1..].iter().any(|later| later.offset == 0);
            if detectable {
                assert!(loss.is_err(), "lost {piece:?} in {pieces:?}");
            } else {
                // A whole missing message with no later start leaves no wire evidence.
                loss.unwrap();
                let others: Vec<_> = expected
                    .iter()
                    .filter(|(head, _)| *head != piece.message)
                    .cloned()
                    .collect();
                assert_eq!(seen, others);
            }
            assert!(reader.read(time(101), frame).is_err());
            assert!(reader.poll().is_none());

            let mut reader = Reader::new(SETTINGS).unwrap();
            seen.clear();
            for (step, bytes) in frames[..=index].iter().enumerate() {
                arrived(&mut reader, time(step), bytes, &mut seen).unwrap();
            }
            let error = if piece.offset == 0 {
                Error::Malformed("message sequence")
            } else {
                Error::Malformed("fragment continuation")
            };
            assert_eq!(
                reader.read(time(index + 1), &frame[..HEADER_LEN]),
                Err(error),
                "repeated {piece:?} in {pieces:?}"
            );
            assert!(decode(frames.iter().map(Vec::as_slice).chain([frame.as_slice()])).is_err());
        }
    });
}

#[test]
fn writer_finishes_a_partial_frame_before_accepting_another() {
    let mut writer = Writer::new(SETTINGS).unwrap();
    let message = head(0, 11);
    let frames = [
        Piece {
            message,
            offset: 0,
            total: 6,
            bytes: b"abcd",
        },
        Piece {
            message: head(1, 7),
            offset: 0,
            total: 1,
            bytes: b"X",
        },
        Piece {
            message,
            offset: 4,
            total: 6,
            bytes: b"ef",
        },
    ];
    for piece in frames {
        writer
            .start(
                time(0),
                piece.message,
                piece.offset,
                piece.total,
                piece.bytes,
            )
            .unwrap();
        assert_eq!(writer.write(time(1), &mut []), 0);
        let mut stream = [0; HEADER_LEN + 4];
        let first = writer.write(time(2), &mut stream[..1]);
        assert_eq!(first, 1);
        assert!(writer.start(time(2), head(2, 3), 0, 1, b"Y").is_err());
        let second = writer.write(time(3), &mut stream[first..]);
        assert_eq!(&stream[..first + second], piece.wire());
        assert_eq!(writer.write(time(4), &mut stream), 0);
    }
}

#[test]
fn idle_writer_rejects_invalid_lengths_and_ranges_and_can_start_again() {
    let mut writer = Writer::new(SETTINGS).unwrap();
    let message = head(0, 11);
    let bad = [
        (
            0,
            5,
            &b"abcde"[..],
            Error::TooLong {
                asked: HEADER_LEN as u64 + 5,
                limit: SETTINGS.max_frame_bytes.into(),
            },
        ),
        (0, 9, &b"a"[..], Error::TooLong { asked: 9, limit: 8 }),
        (u32::MAX, 8, &b"a"[..], Error::Malformed("fragment range")),
        (7, 8, &b"ab"[..], Error::Malformed("fragment range")),
        (0, 1, &b""[..], Error::Malformed("fragment range")),
    ];
    for (offset, total, bytes, error) in bad {
        assert_eq!(
            writer.start(time(0), message, offset, total, bytes),
            Err(error)
        );
        assert_eq!(writer.pending_bytes(), 0);
    }

    let valid = Piece {
        message,
        offset: 0,
        total: 4,
        bytes: b"abcd",
    };
    writer
        .start(time(1), message, valid.offset, valid.total, valid.bytes)
        .unwrap();
    let mut out = [0; HEADER_LEN + 4];
    assert_eq!(writer.write(time(2), &mut out), out.len());
    assert_eq!(out.as_slice(), valid.wire());
    assert_eq!(writer.pending_bytes(), 0);
}

#[test]
fn two_channels_replenish_credit_before_either_message_completes() {
    // The simulated sender debits frame payload only. This exercises the
    // reader's progress reports with a frame payload window.
    const WINDOW: usize = 64 * 1024;
    const MESSAGE: usize = 1024 * 1024;
    const BLOCK: usize = 16 * 1024 - HEADER_LEN;
    static PAYLOADS: [[u8; BLOCK]; 2] = [[b'a'; BLOCK], [b'b'; BLOCK]];

    let heads = [head(0, 11), head(1, 7)];
    let mut reader = Reader::new(Settings::default()).unwrap();
    let mut credit = [WINDOW; 2];
    let mut delivered = Vec::new();

    for start in (0..MESSAGE).step_by(WINDOW) {
        let mut input = Vec::new();
        let mut expected = vec![(heads[0], 1)];
        for pos in (0..WINDOW).step_by(BLOCK) {
            for (channel, message) in heads.into_iter().enumerate() {
                let count = credit[channel].min(BLOCK);
                assert!(count > 0);
                credit[channel] -= count;
                input.extend(
                    Piece {
                        message,
                        offset: (start + pos) as u32,
                        total: MESSAGE as u32,
                        bytes: &PAYLOADS[channel][..count],
                    }
                    .wire(),
                );
                expected.push((message, count - usize::from(pos == 0 && channel == 0)));
            }
        }
        assert_eq!(credit, [0; 2]);

        let now = time(start / WINDOW);
        assert_eq!(
            reader.read_with_progress(now, &input[..HEADER_LEN], |_, _| {
                panic!("header credited as payload");
            }),
            Ok(HEADER_LEN)
        );
        assert!(reader.poll().is_none());
        let mut observed = Vec::new();
        assert_eq!(
            reader.read_with_progress(now, &input[HEADER_LEN..HEADER_LEN + 1], |head, count| {
                observed.push((head, count));
            }),
            Ok(1)
        );
        assert_eq!(observed, [(heads[0], 1)]);
        assert!(reader.poll().is_none());

        let mut suffix = &input[HEADER_LEN + 1..];
        while !suffix.is_empty() {
            let used = reader
                .read_with_progress(now, suffix, |head, count| {
                    observed.push((head, count));
                })
                .unwrap();
            assert!(used > 0);
            suffix = &suffix[used..];
            if let Some(message) = reader.poll() {
                let channel = delivered.len();
                assert_eq!(message.head, heads[channel]);
                assert_eq!(message.bytes.len(), MESSAGE);
                assert!(
                    message
                        .bytes
                        .iter()
                        .all(|&byte| byte == PAYLOADS[channel][0])
                );
                delivered.push(message.head);
            }
        }
        assert_eq!(observed, expected);
        for (head, count) in observed {
            let index = usize::from(head == heads[1]);
            credit[index] += count;
        }
        assert_eq!(credit, [WINDOW; 2]);
        if start + WINDOW < MESSAGE {
            assert!(delivered.is_empty());
        }
    }
    assert_eq!(delivered, heads);
    assert_eq!(reader.finish(time(MESSAGE / WINDOW)), Ok(()));
}

#[test]
fn malformed_headers_are_refused_before_the_payload() {
    let piece = Piece {
        message: head(0, 11),
        offset: 0,
        total: 1,
        bytes: b"a",
    };
    let header = &piece.wire()[..HEADER_LEN];
    let corruptions = [
        (0, &[2][..], Error::Malformed("frame version")),
        (1, &[255][..], Error::Malformed("frame kind")),
        (
            18,
            &1_u64.to_be_bytes(),
            Error::Malformed("message sequence"),
        ),
        (
            26,
            &u32::MAX.to_be_bytes(),
            Error::TooLong {
                asked: u64::from(u32::MAX) + HEADER_LEN as u64,
                limit: u64::from(SETTINGS.max_frame_bytes),
            },
        ),
        (26, &0_u32.to_be_bytes(), Error::Malformed("fragment range")),
        (
            30,
            &u32::MAX.to_be_bytes(),
            Error::Malformed("fragment range"),
        ),
        (30, &1_u32.to_be_bytes(), Error::Malformed("fragment range")),
        (
            34,
            &9_u32.to_be_bytes(),
            Error::TooLong { asked: 9, limit: 8 },
        ),
    ];
    for (start, replacement, error) in corruptions {
        let mut reader = Reader::new(SETTINGS).unwrap();
        let mut invalid = header.to_vec();
        invalid[start..start + replacement.len()].copy_from_slice(replacement);
        assert_eq!(
            reader.read(time(0), &invalid[..HEADER_LEN - 1]),
            Ok(HEADER_LEN - 1)
        );
        assert_eq!(
            reader.read_with_progress(time(1), &invalid[HEADER_LEN - 1..], |_, _| {
                panic!("invalid header credited as payload");
            }),
            Err(error.clone())
        );
        assert_eq!(reader.read(time(2), &piece.wire()), Err(error.clone()));
        assert_eq!(reader.finish(time(3)), Err(error));
        assert!(reader.poll().is_none());
    }
}

#[test]
fn bad_header_after_payload_progress_fails_the_same_read() {
    let message = head(0, 11);
    let mut input = Piece {
        message,
        offset: 0,
        total: 4,
        bytes: b"ab",
    }
    .wire();
    input.extend_from_within(..HEADER_LEN);

    let mut reader = Reader::new(SETTINGS).unwrap();
    let mut copied = Vec::new();
    assert_eq!(
        reader.read_with_progress(time(0), &input, |head, count| copied.push((head, count))),
        Err(Error::Malformed("message sequence"))
    );
    assert_eq!(copied, [(message, 2)]);
    assert!(reader.poll().is_none());

    assert_eq!(
        reader.read_with_progress(time(1), &input, |head, count| copied.push((head, count))),
        Err(Error::Malformed("message sequence"))
    );
    assert_eq!(copied, [(message, 2)]);
    assert!(reader.poll().is_none());
}

#[test]
fn a_continuation_requires_the_next_offset_and_same_message() {
    let first = Piece {
        message: head(0, 11),
        offset: 0,
        total: 5,
        bytes: b"ab",
    };
    let next = Piece {
        offset: 2,
        bytes: b"c",
        ..first
    };
    let variants = [
        Piece { offset: 3, ..next },
        Piece { offset: 1, ..next },
        Piece { total: 6, ..next },
        Piece {
            message: MessageHead {
                kind: Kind::Control,
                ..next.message
            },
            ..next
        },
        Piece {
            message: MessageHead {
                session: SessionId(38),
                ..next.message
            },
            ..next
        },
        Piece {
            message: head(0, 7),
            ..next
        },
        Piece {
            message: head(1, 11),
            ..next
        },
    ];
    for bad in variants {
        let mut reader = Reader::new(SETTINGS).unwrap();
        let first_wire = first.wire();
        assert_eq!(reader.read(time(0), &first_wire), Ok(first_wire.len()));
        assert!(reader.poll().is_none());
        assert_eq!(
            reader.read(time(1), &bad.wire()[..HEADER_LEN]),
            Err(Error::Malformed("fragment continuation")),
            "{bad:?}"
        );
    }
    assert!(decode([next.wire(), first.wire()]).is_err());
}

#[test]
fn assembly_admission_charges_whole_lengths_and_message_slots() {
    let first = Piece {
        message: head(0, 11),
        offset: 0,
        total: 8,
        bytes: b"a",
    }
    .wire();
    let second = Piece {
        message: head(1, 7),
        offset: 0,
        total: 5,
        bytes: b"b",
    }
    .wire();
    let mut reader = Reader::new(SETTINGS).unwrap();
    assert_eq!(reader.read(time(0), &first), Ok(first.len()));
    assert_eq!(
        reader.read(time(1), &second[..HEADER_LEN]),
        Err(Error::TooLong {
            asked: 13,
            limit: 12
        })
    );

    let mut reader = Reader::new(Settings {
        max_pending_messages: 1,
        ..SETTINGS
    })
    .unwrap();
    assert_eq!(reader.read(time(0), &first), Ok(first.len()));
    let empty = Piece {
        message: head(1, 7),
        offset: 0,
        total: 0,
        bytes: b"",
    }
    .wire();
    assert_eq!(
        reader.read(time(1), &empty),
        Err(Error::TooLong { asked: 2, limit: 1 })
    );
}

#[test]
fn both_directions_reuse_storage_even_when_assembly_compacts() {
    let ((mut reader, mut writer), setup) = allocations(|| {
        (
            Reader::new(SETTINGS).unwrap(),
            Writer::new(SETTINGS).unwrap(),
        )
    });
    assert!(setup > 0, "the test allocator must see setup");
    let ((), steady) = allocations(|| {
        for turn in 0..256 {
            let a = head(turn * 4, 11);
            let b = head(turn * 4 + 1, 7);
            let c = head(turn * 4 + 2, 3);
            let d = MessageHead {
                kind: Kind::Control,
                ..head(turn * 4 + 3, 0)
            };
            // A releases a hole ahead of B. C fits only after that hole is
            // recovered, and B still needs its already received bytes.
            let turns = [
                (a, 0, 4, &b"ab"[..], None),
                (b, 0, 7, &b"ghi"[..], None),
                (a, 2, 4, &b"cd"[..], Some(&b"abcd"[..])),
                (c, 0, 5, &b"lmno"[..], None),
                (c, 4, 5, &b"p"[..], Some(&b"lmnop"[..])),
                (b, 3, 7, &b"jklq"[..], Some(&b"ghijklq"[..])),
                (d, 0, 0, &b""[..], Some(&b""[..])),
            ];
            for (head, offset, total, bytes, expected) in turns {
                let now = time(turn as usize);
                writer.start(now, head, offset, total, bytes).unwrap();
                let mut payload = 0;
                while writer.pending_bytes() != 0 {
                    let mut out = [0; 3];
                    let written = writer.write(now, &mut out);
                    assert_eq!(
                        reader.read_with_progress(now, &out[..written], |reported, count| {
                            assert_eq!(reported, head);
                            assert!(count > 0);
                            payload += count;
                        }),
                        Ok(written)
                    );
                }
                assert_eq!(payload, bytes.len());
                assert_eq!(
                    reader.poll().map(|msg| (msg.head, msg.bytes)),
                    expected.map(|body| (head, body))
                );
            }
        }
    });
    assert_eq!(steady, 0);
    assert_eq!(reader.finish(time(256)), Ok(()));
}
