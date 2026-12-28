//! AIKA wire protocol codec.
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
//! every following 32-bit word using a user-supplied 512-byte key table
//! selected by the random key byte. `checksum = (sum2 - sum1) & 0xFF` where
//! `sum1` is the sum of the words before the transform and `sum2` after it.

/// Expected byte length of an external wire-protocol key table.
pub const KEY_TABLE_LEN: usize = 512;

/// Positional key table for the wire-protocol cipher (defaults to
/// [`super::key_table::DEFAULT_KEY_TABLE`], or loaded from disk).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyTable([u8; KEY_TABLE_LEN]);

impl Default for KeyTable {
    fn default() -> Self {
        Self(super::key_table::DEFAULT_KEY_TABLE)
    }
}

impl KeyTable {
    /// Construct a key table from an exact 512-byte array.
    pub const fn from_bytes(bytes: [u8; KEY_TABLE_LEN]) -> Self {
        Self(bytes)
    }

    /// Load a 512-byte key table from disk, rejecting any other file size.
    pub fn from_file(path: &std::path::Path) -> std::io::Result<Self> {
        let bytes = std::fs::read(path)?;
        if bytes.len() != KEY_TABLE_LEN {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!(
                    "expected {KEY_TABLE_LEN}-byte key table, got {} bytes",
                    bytes.len()
                ),
            ));
        }
        let mut arr = [0u8; KEY_TABLE_LEN];
        arr.copy_from_slice(&bytes);
        Ok(Self(arr))
    }

    pub fn as_bytes(&self) -> &[u8; KEY_TABLE_LEN] {
        &self.0
    }
}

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
/// The first 32-bit word is left untouched; every following word is adjusted by
/// a key derived from `keys` and the key byte at offset 3.
pub fn decrypt(packet: &mut [u8], keys: &KeyTable) -> Result<PacketHeader, ProtocolError> {
    let len = packet.len();
    if len < HEADER_SIZE || !len.is_multiple_of(4) {
        return Err(ProtocolError::TooShort(len));
    }
    let table = keys.as_bytes();
    let words = len / 4;
    let start_pos = table[((packet[3] as usize) << 1) & 0x1FF] as usize;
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
        let key = table[((pos & 0xFF) << 1) + 1] as u32;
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

/// Encrypt a packet in place using `keys` and `key_seed`. `time` is the
/// uptime stamp written into the header.
pub fn encrypt(
    packet: &mut [u8],
    key_seed: u8,
    time: u32,
    keys: &KeyTable,
) -> Result<PacketHeader, ProtocolError> {
    let len = packet.len();
    if len < HEADER_SIZE || !len.is_multiple_of(4) {
        return Err(ProtocolError::TooShort(len));
    }
    let table = keys.as_bytes();
    let words = len / 4;
    packet[0..2].copy_from_slice(&(len as u16).to_le_bytes());
    packet[3] = key_seed;
    packet[8..12].copy_from_slice(&time.to_le_bytes());

    let start_pos = table[(key_seed as usize) << 1] as usize;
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
        let key = table[((pos & 0xFF) << 1) + 1] as u32;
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

    fn synthetic_keys() -> KeyTable {
        KeyTable::from_bytes(std::array::from_fn(|i| {
            (i.wrapping_mul(37).wrapping_add(13)) as u8
        }))
    }

    #[test]
    fn encrypt_decrypt_roundtrip() {
        let keys = synthetic_keys();
        let original = sample_packet();
        let mut packet = original.clone();
        let encrypted_header = encrypt(&mut packet, 42, 1000, &keys).unwrap();
        assert_eq!(encrypted_header.key, 42, "key byte stays plaintext");
        assert_ne!(packet, original, "payload must be transformed");
        assert_eq!(&packet[0..2], &original[0..2], "size stays plaintext");

        let decrypted_header = decrypt(&mut packet, &keys).unwrap();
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
        let keys = synthetic_keys();
        let mut packet = sample_packet();
        encrypt(&mut packet, 7, 1, &keys).unwrap();
        // A different key byte selects a different key stream: the checksum
        // (sum1 - sum2) no longer matches. Single-word corruption is NOT
        // detected by this checksum by design - it shifts both sums equally.
        packet[3] = 8;
        let err = decrypt(&mut packet, &keys).unwrap_err();
        assert!(matches!(err, ProtocolError::ChecksumMismatch { .. }));
    }

    #[test]
    fn rejects_short_packets() {
        let keys = synthetic_keys();
        let mut tiny = vec![0u8; 6];
        assert!(matches!(
            decrypt(&mut tiny, &keys),
            Err(ProtocolError::TooShort(6))
        ));
        let mut unaligned = vec![0u8; 15];
        assert!(matches!(
            decrypt(&mut unaligned, &keys),
            Err(ProtocolError::TooShort(15))
        ));
    }

    #[test]
    fn key_table_from_file_validates_length() {
        let dir = std::env::temp_dir().join(format!("aika-keytable-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let valid_path = dir.join("valid.bin");
        let keys = synthetic_keys();
        std::fs::write(&valid_path, keys.as_bytes()).unwrap();
        assert_eq!(KeyTable::from_file(&valid_path).unwrap(), keys);

        let bad_path = dir.join("bad.bin");
        std::fs::write(&bad_path, [0u8; 128]).unwrap();
        assert!(KeyTable::from_file(&bad_path).is_err());
        let _ = std::fs::remove_dir_all(&dir);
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
