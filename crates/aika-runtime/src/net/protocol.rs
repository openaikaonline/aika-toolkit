//! AIKA wire protocol codec (private-server format).
//!
//! Derived from the private server source (`EncDec.pas`, `Packets.pas` in the
//! user's Delphi project) - never guessed:
//!
//! ```text
//! packet header (12 bytes):
//!   u16 size      total packet length (header included)
//!   u8  checksum  byte 2 - written by the cipher
//!   u8  key       byte 3 - random key selector
//!   u16 index
//!   u16 code      opcode
//!   u32 time      client uptime in ms
//! ```
//!
//! The cipher keeps the first 4 bytes plaintext and positionally transforms
//! every following 32-bit word using a 512-byte key table selected by the
//! random key byte. `checksum = (sum2 - sum1) & 0xFF` where `sum1` is the sum
//! of the words before the transform and `sum2` after it.

/// Positional key table from the server source (`EncDecKeys`).
const ENCDEC_KEYS: [u8; 512] = [
    0x52, 0xB3, 0xF7, 0x20, 0x34, 0xFB, 0x8E, 0x4C, 0x21, 0x2A, 0x64, 0xE9, 0x2F, 0x89, 0xE7, 0xB9,
    0xF1, 0xF2, 0xDF, 0x79, 0xF9, 0x40, 0x09, 0xFF, 0x9A, 0x04, 0x02, 0x85, 0xF3, 0x7A, 0x67, 0x45,
    0x28, 0xBB, 0x3B, 0x46, 0xF3, 0x33, 0x89, 0x75, 0x5C, 0x56, 0x4A, 0xF7, 0xC4, 0x8F, 0x88, 0xBE,
    0x28, 0x79, 0xC4, 0x5A, 0xA4, 0x52, 0x96, 0x12, 0x36, 0xAD, 0x93, 0x34, 0xC5, 0x66, 0x73, 0xA9,
    0x62, 0xDB, 0x74, 0xCC, 0xCD, 0x59, 0xF9, 0x7D, 0x3B, 0xD5, 0x77, 0x70, 0x56, 0xDD, 0x91, 0xCB,
    0x86, 0xCE, 0x82, 0xF1, 0x6F, 0x46, 0xBC, 0x98, 0xBB, 0xDC, 0xCE, 0x22, 0x19, 0x0F, 0x8B, 0x2A,
    0x85, 0x7D, 0x69, 0x5D, 0xCB, 0x56, 0x27, 0x8B, 0x46, 0x0F, 0xB3, 0xFD, 0xEE, 0x5B, 0x4A, 0x0A,
    0x92, 0x57, 0xE1, 0xE5, 0x61, 0x04, 0xC4, 0xB9, 0xAF, 0xFB, 0x7D, 0xF8, 0xF6, 0x5C, 0xF7, 0xF0,
    0x1B, 0x08, 0xE3, 0x9F, 0xF3, 0x10, 0x5B, 0xC8, 0x06, 0x6D, 0xC5, 0x46, 0x93, 0xF1, 0xFB, 0xA1,
    0xD4, 0x7D, 0xA9, 0xDF, 0x82, 0x75, 0xF6, 0x9C, 0x9C, 0x71, 0x66, 0x5D, 0x65, 0x35, 0xFE, 0x22,
    0xAC, 0xE4, 0xAA, 0x3A, 0x4F, 0x70, 0xDD, 0x5B, 0x02, 0x55, 0x77, 0xF2, 0x4D, 0x87, 0xEB, 0xB8,
    0xD4, 0xA8, 0xA1, 0x86, 0xDB, 0x7F, 0x99, 0x6A, 0x09, 0xA6, 0x52, 0xFA, 0x6C, 0x82, 0xEA, 0xE8,
    0xBE, 0x78, 0x86, 0xD7, 0xE7, 0x5E, 0xF4, 0x6D, 0xC2, 0x30, 0x8F, 0xAA, 0x24, 0x05, 0x63, 0x78,
    0x1B, 0x41, 0x92, 0x83, 0x73, 0x0B, 0xF7, 0x4A, 0x7F, 0x02, 0x08, 0x77, 0x16, 0x2B, 0x01, 0x6B,
    0xDB, 0x2E, 0x3F, 0x1E, 0xC1, 0xC3, 0xE9, 0x26, 0xCF, 0x67, 0xD6, 0x15, 0x21, 0x53, 0xAB, 0x08,
    0x30, 0xAE, 0x44, 0x7D, 0x53, 0x02, 0x56, 0x65, 0x85, 0xED, 0x52, 0x7B, 0x68, 0x19, 0x8C, 0xD3,
    0x8A, 0x6D, 0x9C, 0xB6, 0xE7, 0x85, 0x04, 0xAD, 0xB0, 0x60, 0x14, 0xDC, 0x4B, 0x59, 0x0B, 0x91,
    0x9B, 0x59, 0x7F, 0x1D, 0x81, 0x4A, 0xFF, 0xE3, 0xA3, 0xCF, 0xF6, 0xAE, 0x6C, 0x32, 0xD2, 0x48,
    0x54, 0x9E, 0x66, 0x48, 0x61, 0x8E, 0x8D, 0x2B, 0xED, 0x85, 0x11, 0xA6, 0xAB, 0x00, 0xCB, 0x3B,
    0xE5, 0xA8, 0x07, 0xCD, 0x3A, 0xEB, 0x61, 0x10, 0xBD, 0xB9, 0x29, 0x5F, 0x1D, 0xF1, 0xBF, 0x27,
    0x65, 0x7B, 0x35, 0xC4, 0xCC, 0xC7, 0x0F, 0x3D, 0x94, 0x1C, 0x47, 0x2E, 0x32, 0x2D, 0x95, 0x05,
    0xAF, 0xEE, 0xED, 0x71, 0x4E, 0xA5, 0x48, 0x18, 0x6F, 0x44, 0xA7, 0x89, 0xB3, 0xF6, 0x55, 0x71,
    0x61, 0xF8, 0x6D, 0x11, 0x09, 0xAA, 0x9D, 0xEF, 0x67, 0xE6, 0x29, 0xCC, 0x89, 0x90, 0x33, 0xD7,
    0x34, 0x6E, 0x39, 0x20, 0x85, 0x3A, 0xDF, 0x4F, 0xD4, 0xF6, 0xEF, 0x96, 0xDD, 0x80, 0x9E, 0xE4,
    0x22, 0x66, 0x11, 0x5C, 0x8B, 0xFB, 0x1F, 0x05, 0x50, 0xAB, 0x59, 0xC3, 0x18, 0x8B, 0x47, 0x86,
    0x63, 0x34, 0xF5, 0xC1, 0x25, 0xD2, 0xAE, 0x1E, 0xB3, 0x78, 0x08, 0x70, 0xE3, 0xB7, 0x21, 0xE8,
    0x6F, 0x6E, 0x27, 0x8D, 0x9B, 0xE3, 0x1E, 0xE6, 0x18, 0x13, 0xDD, 0xF9, 0x27, 0x47, 0x5A, 0x7A,
    0x02, 0xE8, 0x28, 0x3C, 0x77, 0x94, 0x3E, 0xEB, 0xD6, 0x71, 0xFA, 0xFD, 0x0D, 0xC2, 0x66, 0xE6,
    0x12, 0xB8, 0xB9, 0x8B, 0x81, 0x8A, 0x21, 0xFA, 0x87, 0xC8, 0xBF, 0x58, 0xFE, 0xEC, 0xF3, 0x1A,
    0xD9, 0x32, 0xDB, 0x79, 0xC3, 0xA9, 0x16, 0x1F, 0x03, 0x8A, 0xCE, 0x27, 0xA3, 0xC9, 0xF5, 0x44,
    0xD1, 0xEB, 0xCE, 0x40, 0x85, 0x17, 0xB0, 0xA9, 0x64, 0x6F, 0x07, 0xC7, 0xE5, 0xA1, 0x9B, 0xD0,
    0xB2, 0xB8, 0x15, 0x5F, 0x51, 0x39, 0xBF, 0x23, 0x03, 0x6B, 0x8B, 0xD4, 0xEC, 0xF6, 0x57, 0x6C,
];

/// Size of the packet header in bytes.
pub const HEADER_SIZE: usize = 12;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PacketHeader {
    pub size: u16,
    /// Cipher checksum (byte 2 of the packet).
    pub checksum: u8,
    /// Random key selector (byte 3 of the packet).
    pub key: u8,
    pub index: u16,
    pub code: u16,
    pub time: u32,
}

impl PacketHeader {
    pub fn parse(bytes: &[u8]) -> Option<Self> {
        if bytes.len() < HEADER_SIZE {
            return None;
        }
        Some(Self {
            size: u16::from_le_bytes([bytes[0], bytes[1]]),
            checksum: bytes[2],
            key: bytes[3],
            index: u16::from_le_bytes([bytes[4], bytes[5]]),
            code: u16::from_le_bytes([bytes[6], bytes[7]]),
            time: u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]),
        })
    }

    pub fn write(&self, bytes: &mut [u8]) {
        bytes[0..2].copy_from_slice(&self.size.to_le_bytes());
        bytes[2] = self.checksum;
        bytes[3] = self.key;
        bytes[4..6].copy_from_slice(&self.index.to_le_bytes());
        bytes[6..8].copy_from_slice(&self.code.to_le_bytes());
        bytes[8..12].copy_from_slice(&self.time.to_le_bytes());
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProtocolError {
    /// Packet shorter than the header or not a multiple of 4 bytes.
    TooShort(usize),
    /// The cipher checksum does not match the payload.
    ChecksumMismatch { stored: u8, computed: u8 },
}

impl std::fmt::Display for ProtocolError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ProtocolError::TooShort(len) => {
                write!(f, "packet too short for the cipher: {len} bytes")
            }
            ProtocolError::ChecksumMismatch { stored, computed } => {
                write!(
                    f,
                    "checksum mismatch: stored 0x{stored:02X}, computed 0x{computed:02X}"
                )
            }
        }
    }
}

impl std::error::Error for ProtocolError {}

/// Decrypt a packet in place, validating the checksum.
///
/// Mirrors `TEncDec.Decrypt`: the first 32-bit word is left untouched; every
/// following word is adjusted by a key derived from the table and the key
/// byte at offset 3.
pub fn decrypt(packet: &mut [u8]) -> Result<PacketHeader, ProtocolError> {
    let len = packet.len();
    if len < HEADER_SIZE || !len.is_multiple_of(4) {
        return Err(ProtocolError::TooShort(len));
    }
    let words = len / 4;
    let start_pos = ENCDEC_KEYS[((packet[3] as usize) << 1) & 0x1FF] as usize;
    let mut sum1: i64 = 0;
    let mut sum2: i64 = 0;
    for i in 1..words {
        let pos = start_pos + (i - 1);
        let offset = i * 4;
        let mut word = u32::from_le_bytes([
            packet[offset],
            packet[offset + 1],
            packet[offset + 2],
            packet[offset + 3],
        ]);
        let key = ENCDEC_KEYS[((pos & 0xFF) << 1) + 1] as u32;
        sum1 = sum1.wrapping_add(word as i64);
        word = match i & 3 {
            0 => word.wrapping_sub(key << 2),
            1 => word.wrapping_add(key >> 1),
            2 => word.wrapping_sub(key << 1),
            _ => word.wrapping_add(key >> 2),
        };
        sum2 = sum2.wrapping_add(word as i64);
        packet[offset..offset + 4].copy_from_slice(&word.to_le_bytes());
    }
    let stored = packet[2];
    let computed = ((sum1 - sum2) & 0xFF) as u8;
    if stored != computed {
        return Err(ProtocolError::ChecksumMismatch { stored, computed });
    }
    Ok(PacketHeader::parse(packet).expect("header fits by construction"))
}

/// Encrypt a packet in place. `key_seed` replaces the server's `Random(255)`
/// so the transform is deterministic and testable; `time` is the uptime stamp
/// written into the header.
pub fn encrypt(packet: &mut [u8], key_seed: u8, time: u32) -> Result<PacketHeader, ProtocolError> {
    let len = packet.len();
    if len < HEADER_SIZE || !len.is_multiple_of(4) {
        return Err(ProtocolError::TooShort(len));
    }
    let words = len / 4;
    packet[0..2].copy_from_slice(&(len as u16).to_le_bytes());
    packet[3] = key_seed;
    packet[8..12].copy_from_slice(&time.to_le_bytes());

    let start_pos = ENCDEC_KEYS[(key_seed as usize) << 1] as usize;
    let mut sum1: i64 = 0;
    let mut sum2: i64 = 0;
    for i in 1..words {
        let pos = start_pos + (i - 1);
        let offset = i * 4;
        let mut word = u32::from_le_bytes([
            packet[offset],
            packet[offset + 1],
            packet[offset + 2],
            packet[offset + 3],
        ]);
        let key = ENCDEC_KEYS[((pos & 0xFF) << 1) + 1] as u32;
        sum1 = sum1.wrapping_add(word as i64);
        word = match i & 3 {
            0 => word.wrapping_add(key << 2),
            1 => word.wrapping_sub(key >> 1),
            2 => word.wrapping_add(key << 1),
            _ => word.wrapping_sub(key >> 2),
        };
        sum2 = sum2.wrapping_add(word as i64);
        packet[offset..offset + 4].copy_from_slice(&word.to_le_bytes());
    }
    packet[2] = ((sum2 - sum1) & 0xFF) as u8;
    Ok(PacketHeader::parse(packet).expect("header fits by construction"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_packet() -> Vec<u8> {
        // 12-byte header + 8 payload bytes, index/code/time filled in.
        let mut packet = vec![0u8; 20];
        let header = PacketHeader {
            size: 20,
            checksum: 0,
            key: 0,
            index: 3,
            code: 0x1234,
            time: 424_242,
        };
        header.write(&mut packet);
        packet[12..20].copy_from_slice(&[0xDE, 0xAD, 0xBE, 0xEF, 0x01, 0x02, 0x03, 0x04]);
        packet
    }

    #[test]
    fn encrypt_decrypt_roundtrip() {
        let original = sample_packet();
        let mut packet = original.clone();
        let encrypted_header = encrypt(&mut packet, 42, 1000).unwrap();
        assert_eq!(encrypted_header.key, 42, "key byte stays plaintext");
        assert_ne!(packet, original, "payload must be transformed");
        assert_eq!(&packet[0..2], &original[0..2], "size stays plaintext");

        let decrypted_header = decrypt(&mut packet).unwrap();
        // The cipher stamps key/checksum/time into the header, so the payload
        // and the semantic header fields are what must survive the roundtrip.
        assert_eq!(&packet[12..], &original[12..], "payload restored");
        assert_eq!(decrypted_header.key, 42);
        assert_eq!(decrypted_header.index, 3);
        assert_eq!(decrypted_header.code, 0x1234);
        assert_eq!(
            decrypted_header.time, 1000,
            "time stamp is restored by decrypt"
        );
        assert_eq!(decrypted_header.code, 0x1234);
        assert_eq!(decrypted_header.index, 3);
        assert_eq!(
            decrypted_header.time, 1000,
            "time stamp is restored by decrypt"
        );
    }

    #[test]
    fn decrypt_detects_a_wrong_key_selection() {
        let mut packet = sample_packet();
        encrypt(&mut packet, 7, 1).unwrap();
        // A different key byte selects a different key stream: the checksum
        // (sum1 - sum2) no longer matches. Single-word corruption is NOT
        // detected by this checksum by design - it shifts both sums equally.
        packet[3] = 8;
        let err = decrypt(&mut packet).unwrap_err();
        assert!(matches!(err, ProtocolError::ChecksumMismatch { .. }));
    }

    #[test]
    fn rejects_short_packets() {
        let mut tiny = vec![0u8; 6];
        assert!(matches!(
            decrypt(&mut tiny),
            Err(ProtocolError::TooShort(6))
        ));
        let mut unaligned = vec![0u8; 15];
        assert!(matches!(
            decrypt(&mut unaligned),
            Err(ProtocolError::TooShort(15))
        ));
    }

    #[test]
    fn header_roundtrip() {
        let header = PacketHeader {
            size: 300,
            checksum: 0xAB,
            key: 0xCD,
            index: 7,
            code: 0x0BB8,
            time: 99,
        };
        let mut bytes = [0u8; HEADER_SIZE];
        header.write(&mut bytes);
        assert_eq!(PacketHeader::parse(&bytes), Some(header));
        assert_eq!(PacketHeader::parse(&bytes[..4]), None);
    }
}
