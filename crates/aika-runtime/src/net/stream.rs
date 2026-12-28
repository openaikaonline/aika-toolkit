//! Stream reassembly + packet decoding for the AIKA wire protocol.
//!
//! The client receive path expects the stream to start with a 4-byte magic
//! (`0x1F11F311`) followed by packets framed by their 12-byte header (`size`
//! is plaintext, the rest is ciphered). This decoder mirrors that logic
//! without ever touching the game's buffers: it works on copies and only
//! produces observations.

use super::protocol::{self, KeyTable, PacketHeader, HEADER_SIZE};

/// Stream prefix observed at the start of the client connection.
pub const STREAM_MAGIC: u32 = 0x1F11F311;
/// Minimum and maximum accepted packet sizes (`size - 0xC < 0x5FF5`).
pub const MIN_PACKET: usize = HEADER_SIZE;
pub const MAX_PACKET: usize = 0x6000;
/// Hard cap on buffered bytes when the stream cannot be resynchronized.
pub const MAX_BUFFER: usize = 1024 * 1024;

/// One decoded server packet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedPacket {
    pub opcode: u16,
    pub index: u16,
    pub time: u32,
    /// Full decrypted packet, header included.
    pub raw: Vec<u8>,
    /// Body after the 12-byte header.
    pub payload: Vec<u8>,
}

/// Why a chunk could not be decoded into packets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamIssue {
    /// The cipher checksum did not validate for a packet of `size` bytes.
    Checksum { size: usize },
    /// The declared size was outside the accepted bounds; the decoder skipped
    /// `skipped` bytes looking for the next plausible packet.
    InvalidSize { size: usize, skipped: usize },
    /// The buffer grew beyond the cap without finding a valid packet.
    Overflow { discarded: usize },
}

/// Incremental decoder: feed arbitrary TCP chunks, get packets back.
#[derive(Debug)]
pub struct PacketStreamDecoder {
    buffer: Vec<u8>,
    synced: bool,
    expect_magic: bool,
    keys: KeyTable,
}

impl PacketStreamDecoder {
    pub fn new(keys: KeyTable) -> Self {
        Self {
            buffer: Vec::new(),
            synced: false,
            expect_magic: true,
            keys,
        }
    }

    /// Decoder for streams that do not start with the magic (send direction).
    pub fn new_without_magic(keys: KeyTable) -> Self {
        Self {
            buffer: Vec::new(),
            synced: true,
            expect_magic: false,
            keys,
        }
    }

    /// Whether the stream magic has been seen.
    pub fn is_synced(&self) -> bool {
        self.synced
    }

    pub fn buffered(&self) -> usize {
        self.buffer.len()
    }

    pub fn reset(&mut self) {
        self.buffer.clear();
        self.synced = !self.expect_magic;
    }

    /// Feed raw bytes; returns every complete packet decoded so far.
    pub fn feed(&mut self, bytes: &[u8]) -> (Vec<DecodedPacket>, Vec<StreamIssue>) {
        self.buffer.extend_from_slice(bytes);
        let mut packets = Vec::new();
        let mut issues = Vec::new();

        if !self.synced && self.expect_magic {
            if self.buffer.len() < 4 {
                return (packets, issues);
            }
            match self.find_magic(0) {
                Some(position) => {
                    self.buffer.drain(..position + 4);
                    self.synced = true;
                }
                None => {
                    // Keep the last 3 bytes: a magic may straddle chunks.
                    let keep = self.buffer.len().saturating_sub(3);
                    self.buffer.drain(..keep);
                    return (packets, issues);
                }
            }
        }

        loop {
            if self.buffer.len() < HEADER_SIZE {
                break;
            }
            let size = u16::from_le_bytes([self.buffer[0], self.buffer[1]]) as usize;
            if !(MIN_PACKET..=MAX_PACKET).contains(&size) || !size.is_multiple_of(4) {
                // Lost framing: advance one aligned word and retry. The stream
                // is a sequence of 4-byte aligned packets, so word steps can
                // never stall and always make progress.
                issues.push(StreamIssue::InvalidSize { size, skipped: 4 });
                self.buffer.drain(..4);
                continue;
            }
            if self.buffer.len() < size {
                break;
            }
            let mut packet: Vec<u8> = self.buffer[..size].to_vec();
            match protocol::decrypt(&mut packet, &self.keys) {
                Ok(header) => {
                    packets.push(DecodedPacket {
                        opcode: header.code,
                        index: header.index,
                        time: header.time,
                        payload: packet[HEADER_SIZE..].to_vec(),
                        raw: packet,
                    });
                    self.buffer.drain(..size);
                }
                Err(_) => {
                    issues.push(StreamIssue::Checksum { size });
                    // `size` is plaintext and was bounds-checked above, so it
                    // is still the best guess for the next packet boundary.
                    self.buffer.drain(..size);
                }
            }
        }

        if self.buffer.len() > MAX_BUFFER {
            let discarded = self.buffer.len();
            self.buffer.clear();
            self.synced = false;
            issues.push(StreamIssue::Overflow { discarded });
        }
        (packets, issues)
    }

    fn find_magic(&self, from: usize) -> Option<usize> {
        let magic = STREAM_MAGIC.to_le_bytes();
        if self.buffer.len() < 4 + from {
            return None;
        }
        self.buffer[from..]
            .windows(4)
            .position(|window| window == magic)
            .map(|position| position + from)
    }
}

/// Build a decodable stream for tests/tools: magic + encrypted packets.
pub fn build_stream(packets: &[(u16, u16, &[u8])], key_seed: u8, keys: &KeyTable) -> Vec<u8> {
    let mut stream = STREAM_MAGIC.to_le_bytes().to_vec();
    for (index, opcode, body) in packets {
        let mut packet = vec![0u8; HEADER_SIZE + body.len()];
        let header = PacketHeader {
            size: packet.len() as u16,
            checksum: 0,
            key: 0,
            index: *index,
            code: *opcode,
            time: 0,
        };
        header.write(&mut packet);
        packet[HEADER_SIZE..].copy_from_slice(body);
        protocol::encrypt(&mut packet, key_seed, 1234, keys).expect("aligned packet");
        stream.extend_from_slice(&packet);
    }
    stream
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synthetic_keys() -> KeyTable {
        KeyTable::from_bytes(std::array::from_fn(|i| {
            (i.wrapping_mul(37).wrapping_add(13)) as u8
        }))
    }

    fn sample_stream() -> (KeyTable, Vec<u8>) {
        let keys = synthetic_keys();
        let stream = build_stream(
            &[
                (1, 0x0301, &[0xAA; 8]),
                (2, 0x0410, &[0xBB; 16]),
                (3, 0x7535, &[]),
            ],
            7,
            &keys,
        );
        (keys, stream)
    }

    #[test]
    fn decodes_whole_stream_at_once() {
        let (keys, stream) = sample_stream();
        let mut decoder = PacketStreamDecoder::new(keys);
        let (packets, issues) = decoder.feed(&stream);
        assert!(issues.is_empty(), "{issues:?}");
        assert_eq!(packets.len(), 3);
        assert_eq!(packets[0].opcode, 0x0301);
        assert_eq!(packets[1].opcode, 0x0410);
        assert_eq!(packets[1].payload, vec![0xBB; 16]);
        assert_eq!(packets[2].opcode, 0x7535);
        assert_eq!(packets[2].payload.len(), 0);
        assert!(decoder.is_synced());
    }

    #[test]
    fn decodes_arbitrary_chunking() {
        let (keys, stream) = sample_stream();
        let mut decoder = PacketStreamDecoder::new(keys);
        let mut collected = Vec::new();
        for chunk in stream.chunks(7) {
            let (packets, issues) = decoder.feed(chunk);
            assert!(issues.is_empty(), "{issues:?}");
            collected.extend(packets);
        }
        assert_eq!(collected.len(), 3);
        assert_eq!(collected[2].opcode, 0x7535);
    }

    #[test]
    fn resyncs_after_garbage_before_magic() {
        let (keys, sample) = sample_stream();
        let mut decoder = PacketStreamDecoder::new(keys);
        let mut stream = vec![0xDE, 0xAD, 0xBE, 0xEF, 0x00];
        stream.extend_from_slice(&sample);
        let (packets, issues) = decoder.feed(&stream);
        assert!(issues.is_empty());
        assert_eq!(packets.len(), 3);
    }

    #[test]
    fn rejects_invalid_size_and_resyncs() {
        let (keys, sample) = sample_stream();
        let mut decoder = PacketStreamDecoder::new(keys);
        let mut stream = STREAM_MAGIC.to_le_bytes().to_vec();
        stream.extend_from_slice(&[0xFF, 0xFF, 0, 0]); // absurd size
        stream.extend_from_slice(&sample[4..]);
        let (packets, issues) = decoder.feed(&stream);
        assert_eq!(
            packets.len(),
            3,
            "real packets decode after skipping garbage"
        );
        assert!(issues
            .iter()
            .any(|i| matches!(i, StreamIssue::InvalidSize { .. })));
    }

    #[test]
    fn corrupt_checksum_is_reported_not_crashing() {
        let (keys, mut stream) = sample_stream();
        let mut decoder = PacketStreamDecoder::new(keys);
        // Corrupt the key byte of the first packet (after magic).
        stream[4 + 3] = stream[4 + 3].wrapping_add(1);
        let (packets, issues) = decoder.feed(&stream);
        assert!(issues
            .iter()
            .any(|i| matches!(i, StreamIssue::Checksum { .. })));
        assert_eq!(
            packets.len(),
            2,
            "later packets are still decoded after resync"
        );
    }

    #[test]
    fn partial_stream_waits_for_more_data() {
        let (keys, stream) = sample_stream();
        let mut decoder = PacketStreamDecoder::new(keys);
        let (packets, _) = decoder.feed(&stream[..10]);
        assert!(packets.is_empty());
        let (packets, _) = decoder.feed(&stream[10..]);
        assert_eq!(packets.len(), 3);
    }

    #[test]
    fn reset_clears_state() {
        let (keys, stream) = sample_stream();
        let mut decoder = PacketStreamDecoder::new(keys);
        decoder.feed(&stream);
        decoder.reset();
        assert!(!decoder.is_synced());
        assert_eq!(decoder.buffered(), 0);
    }
}
