//! The second kind of block: values of many types that are called without
//! knowing which type each one has.
//!
//! The plan of a graph has one record a node, and each kind of node has its
//! own type of record. Before a record stands the one function that knows its
//! type, and after it stands a list of numbers, the node's readers:
//!
//! ```text
//! | function | the record | count | reader | reader | ...
//! ```
//!
//! So all that one step of a walk needs lies together. A record is only ever
//! shared, by all instances of the plan and by their threads.

use std::mem::offset_of;
use std::slice;

use super::{Block, Dropped, after};
use crate::flow::{Flow, Job};

/// What a record does when it is called.
///
/// The bounds let a block outlive any borrow and be read by several threads.
/// It need not be [`Stored`](super::Stored): no exclusive view of a record is
/// ever made.
pub(crate) trait Called: 'static + Send + Sync {
    /// Does `job`. `readers` are the numbers that were given with the record.
    fn call<'p>(&'p self, readers: &'p [u32], job: Job<'_, '_>) -> Flow<'p>;
}

/// Calls the record of one type at an offset of a block. Safe where a record
/// of that type lies there, made.
type Call = for<'p> unsafe fn(&'p Block, u32, Job<'_, '_>) -> Flow<'p>;

/// How a record lies in the block. The readers begin right after `count`,
/// before the end of the struct where it is padded.
#[repr(C)]
struct Entry<T> {
    call: Call,
    record: T,
    count: u32,
}

impl<T> Entry<T> {
    /// Where the readers begin, from the start of the entry.
    const READERS: usize = offset_of!(Entry<T>, count) + size_of::<u32>();

    /// The bytes of an entry with so many readers.
    fn size(readers: usize) -> u64 {
        let end = Self::READERS as u64 + readers as u64 * size_of::<u32>() as u64;
        end.max(size_of::<Self>() as u64)
    }
}

/// The function that stands before a `T`. Safe as [`Call`] says.
unsafe fn call<'p, T: Called>(block: &'p Block, at: u32, job: Job<'_, '_>) -> Flow<'p> {
    let entry = block.at(at).cast::<Entry<T>>();
    // SAFETY: the caller's promise: the entry of a `T` lies there, and
    // `Records::push` wrote its count and as many readers after it. Nothing
    // writes to the block while it is borrowed.
    let (record, readers) = unsafe {
        let readers = entry.cast::<u8>().add(Entry::<T>::READERS).cast::<u32>();
        let count = (*entry).count as usize;
        (&(*entry).record, slice::from_raw_parts(readers, count))
    };
    record.call(readers, job)
}

/// The bytes that records will need, summed before the block is made.
#[derive(Default)]
pub(crate) struct Room {
    size: u64,
    records: usize,
}

impl Room {
    /// Counts a record of type `T` with so many readers. Panics if the block
    /// would pass 4 GiB.
    pub(crate) fn add<T: Called>(&mut self, readers: usize) {
        self.size = next::<T>(self.size, readers).1;
        self.records += 1;
    }
}

/// Where the entry of a `T` begins and ends, after the first `used` bytes.
fn next<T: Called>(used: u64, readers: usize) -> (u32, u64) {
    const { assert!(align_of::<Entry<T>>() <= super::BLOCK_ALIGN) }
    let place = after(used, Entry::<T>::size(readers), align_of::<Entry<T>>());
    place.expect("the records of a plan take less than 4 GiB")
}

/// Records in one block. Each is made when it is added, so all of them always
/// are.
pub(crate) struct Records {
    block: Block,
    /// The bytes that the block has, and how many are used.
    size: u64,
    used: u64,
    /// The offset of each record, in the order they were added.
    places: Vec<u32>,
    /// The same offsets, in the order of [`sort`](Self::sort).
    sorted: Box<[u32]>,
    drops: Vec<Dropped>,
}

// SAFETY: a block of records owns them, and each is `Send`.
unsafe impl Send for Records {}
// SAFETY: it only gives shared references, and each record is `Sync`.
unsafe impl Sync for Records {}

impl Records {
    /// A block with `room`, and no record yet.
    pub(crate) fn new(room: &Room) -> Self {
        Records {
            block: Block::new(room.size),
            size: room.size,
            used: 0,
            places: Vec::with_capacity(room.records),
            sorted: Box::default(),
            drops: Vec::new(),
        }
    }

    /// Adds a record. Panics if there is no room for it.
    pub(crate) fn push<T: Called>(&mut self, record: T, readers: &[u32]) {
        let (at, end) = next::<T>(self.used, readers.len());
        assert!(end <= self.size, "there is no room for this record");
        let count = u32::try_from(readers.len()).expect("a graph has fewer than 2^32 nodes");
        let entry = Entry {
            call: call::<T>,
            record,
            count,
        };
        let to = self.block.at(at);
        // SAFETY: `at` is aligned for the entry, and the entry with its
        // readers ends inside the block, above all that was added before. The
        // readers are written last, as they may lie in the entry's padding.
        unsafe {
            to.cast::<Entry<T>>().write(entry);
            let list = to.add(Entry::<T>::READERS).cast::<u32>();
            // One by one: most lists have a single entry.
            for (n, reader) in readers.iter().enumerate() {
                list.add(n).write(*reader);
            }
        }
        self.used = end;
        self.places.push(at);
        // The record begins inside the entry, and only it may need a `drop`.
        let record = at + offset_of!(Entry<T>, record) as u32;
        self.drops.extend(Dropped::of::<T>(record));
    }

    /// Gives the records a second order. `order[n]` is the place, in the
    /// order they were added, of the record that [`call`](Self::call) calls
    /// `n`. Panics if there is no such record.
    pub(crate) fn sort(&mut self, order: &[u32]) {
        let place = |added: &u32| self.places[*added as usize];
        self.sorted = order.iter().map(place).collect();
    }

    /// How many there are.
    pub(crate) fn len(&self) -> usize {
        self.places.len()
    }

    /// Calls the record `n` of the second order. Panics if there is none.
    pub(crate) fn call(&self, n: u32, job: Job<'_, '_>) -> Flow<'_> {
        // SAFETY: `sorted` holds offsets of `places`.
        unsafe { self.call_at(self.sorted[n as usize], job) }
    }

    /// Calls the record that was added as number `n`, from 0. Panics if there
    /// is none.
    pub(crate) fn call_added(&self, n: usize, job: Job<'_, '_>) -> Flow<'_> {
        // SAFETY: `push` gave this offset.
        unsafe { self.call_at(self.places[n], job) }
    }

    /// Calls the record at `at`. Safe where `push` made an entry there.
    unsafe fn call_at(&self, at: u32, job: Job<'_, '_>) -> Flow<'_> {
        // SAFETY: the caller's promise. An entry begins with its function,
        // which was made for its type.
        unsafe {
            let call = self.block.at(at).cast::<Call>().read();
            call(&self.block, at, job)
        }
    }
}

impl Drop for Records {
    fn drop(&mut self) {
        // SAFETY: `push` made each of these, and no view outlives this.
        unsafe { self.block.drop_values(&self.drops) }
    }
}
