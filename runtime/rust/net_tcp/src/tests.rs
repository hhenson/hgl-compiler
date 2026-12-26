//! Script the engine's socket and clock without a TCP peer (#3652).
use super::*;
use std::collections::VecDeque;

#[derive(Default)]
struct Socket {
    // An empty queue blocks. A zero byte stands for EOF.
    input: VecDeque<u8>,
    space: usize,
    written: Vec<u8>,
}

impl Read for Socket {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        buf[0] = self.input.pop_front().ok_or(io::ErrorKind::WouldBlock)?;
        Ok(usize::from(buf[0] != 0))
    }
}

impl Write for Socket {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.space == 0 {
            return Err(io::ErrorKind::WouldBlock.into());
        }
        let n = buf.len().min(self.space);
        self.space -= n;
        self.written.extend_from_slice(&buf[..n]);
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        unreachable!()
    }
}

#[derive(Default)]
struct Source {
    blocks: VecDeque<Vec<u8>>,
    sent: Vec<usize>,
    finished: bool,
}

impl Endpoint for Source {
    fn finished(&self) -> bool {
        self.finished
    }

    fn receive(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.finished = bytes == b"!";
        Ok(())
    }

    fn produce(&mut self, block: &mut [u8]) -> io::Result<usize> {
        assert!(!self.finished);
        let Some(bytes) = self.blocks.pop_front() else {
            return Ok(0);
        };
        block[..bytes.len()].copy_from_slice(&bytes);
        Ok(bytes.len())
    }

    fn sent(&mut self, bytes: usize) -> io::Result<()> {
        self.sent.push(bytes);
        Ok(())
    }
}

fn turn(driver: &mut Driver<Socket>, source: &mut Source) -> bool {
    let now = Instant::now();
    driver
        .turn_at(source, now + Duration::from_millis(1), || now)
        .unwrap()
}

#[test]
fn full_socket_and_every_staged_byte_fit_before_urgent() {
    // hgl_std#134 §4. Fill the socket, then keep it full as each
    // partial write replaces exactly the bytes drained by the network.
    assert!(Driver::with_buffer(Socket::default(), SOCKET_LIMIT + 1).is_err());
    let mut driver = Driver::with_buffer(Socket::default(), SOCKET_LIMIT).unwrap();
    let mut source = Source::default();
    driver.stream.space = SOCKET_LIMIT;
    source.blocks.extend(vec![vec![1; BLOCK]; 4]);
    assert!(!turn(&mut driver, &mut source));
    assert_eq!(driver.stream.written.len(), SOCKET_LIMIT);
    assert_eq!(source.sent, [BLOCK; 3]);
    source.sent.clear();
    assert_eq!(driver.interest(), PollFlags::IN | PollFlags::OUT);
    assert_eq!(driver.end - driver.start, BLOCK);
    let ahead = SOCKET_LIMIT + BLOCK + CONTROL;
    assert_eq!(ahead, 68 * 1024);
    assert_eq!(ahead.div_ceil(4096), 17);
    for n in [1, 4095, 8192, 4095] {
        driver.stream.space = n;
        assert!(!turn(&mut driver, &mut source));
        let staged = driver.end - driver.start;
        assert_eq!(
            SOCKET_LIMIT + staged + CONTROL + source.sent.iter().sum::<usize>(),
            ahead
        );
    }
    assert_eq!(driver.end - driver.start, 1);
    assert_eq!(driver.stream.written, vec![1; SOCKET_LIMIT + BLOCK - 1]);
    // Spend the entire control allowance. The very next byte is urgent.
    source.blocks.push_back(vec![2; CONTROL]);
    source.blocks.push_back(vec![3; 99]);
    driver.stream.space = 1 + CONTROL;
    assert!(!turn(&mut driver, &mut source));
    assert_eq!(driver.stream.written.len(), ahead);
    assert_eq!(driver.stream.written[SOCKET_LIMIT + BLOCK..], [2; CONTROL]);
    driver.stream.space = 1;
    assert!(!turn(&mut driver, &mut source));
    assert_eq!(driver.stream.written[ahead..], [3]);
    assert!(driver.into_stream().is_err());
}

#[test]
fn finishing_read_flushes_then_drains_across_peer_eof_once() {
    let mut driver = Driver::with_buffer(Socket::default(), SOCKET_LIMIT).unwrap();
    let mut source = Source::default();
    source.blocks.push_back(b"abcdef".to_vec());
    driver.stream.space = 1;
    assert!(!turn(&mut driver, &mut source));
    driver.stream.input.extend([b'!', 0]);
    driver.stream.space = 2;
    assert!(!turn(&mut driver, &mut source));
    assert_eq!(driver.stream.written, b"abc");
    assert_eq!(driver.interest(), PollFlags::OUT);
    driver.stream.space = 3;
    assert!(!turn(&mut driver, &mut source));
    assert!(!turn(&mut driver, &mut source));
    assert_eq!(driver.byte_counts(), (6, 1));
    assert_eq!(source.sent, [1, 2, 3]);
    let stream = driver.into_stream().unwrap();
    assert_eq!(stream.input, [0]);
    assert_eq!(stream.written, b"abcdef");
}

#[test]
fn premature_eof_still_fails() {
    let mut driver = Driver::with_buffer(Socket::default(), SOCKET_LIMIT).unwrap();
    driver.stream.input.push_back(0);
    let now = Instant::now();
    let error = driver
        .turn_at(&mut Source::default(), now + Duration::from_secs(1), || now)
        .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::UnexpectedEof);
}

#[test]
fn deadline_and_four_operations_per_direction_bound_a_turn() {
    let mut driver = Driver::with_buffer(Socket::default(), SOCKET_LIMIT).unwrap();
    let mut source = Source::default();
    driver.stream.input.extend([1; 5]);
    driver.stream.space = 5;
    source.blocks.extend(vec![vec![2]; 5]);
    let now = Instant::now();
    assert!(driver.turn_at(&mut source, now, || now).unwrap());
    assert_eq!(driver.byte_counts(), (0, 0));
    assert!(turn(&mut driver, &mut source));
    assert_eq!(driver.byte_counts(), (4, 4));
    assert!(!turn(&mut driver, &mut source));
    assert_eq!(driver.byte_counts(), (5, 5));
}

#[test]
fn readable_input_cannot_wake_a_write_only_wait() {
    assert!(!operation(true).intersects(PollFlags::IN));
    assert_eq!(operation(true), PollFlags::OUT);
    assert_eq!(operation(false), PollFlags::IN);
}
