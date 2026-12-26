//! Stream framing proofs for hgl-compiler#3529. The peer below writes literal
//! wire fields so the reader's proof does not depend on the writer.

use std::time::Duration;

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
            assert!(
                decode(
                    frames[..=index]
                        .iter()
                        .map(Vec::as_slice)
                        .chain([frame.as_slice()])
                )
                .is_err(),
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
