//! WSOCK32 ordinal mapping for the AIKA client.
//!
//! The client imports Winsock 1 by ordinal only. The mapping below is not a
//! guess: it was derived by scanning the executable for `call [IAT]` sites and
//! correlating them with the decompiled functions
//! (`C:\CBMgames\_decomp\out\AIKA_6c472127\AIKA.c`), cross-checked against
//! the classic `wsock32.def` ordinal ordering:
//!
//! - ordinal 16 is called from `FUN_00464bf0` (AIKA.c:81509 `recv(...)`),
//! - ordinal 10 (`inet_addr`) is called in `FUN_00697ac0` right before the
//!   `connect` to `127.0.0.1:8888` (AIKA.c:442165),
//! - ordinal 4 (`connect`) is called from the server-connection helpers
//!   (AIKA.c:81352, 81479),
//! - ordinal 9 (`htons`) precedes `inet_addr` in the same helpers,
//! - ordinal 3 (`closesocket`) appears in every socket teardown,
//! - ordinal 23 (`socket`) creates the sockets those helpers use.
//!
//! Modern `wsock32.dll` stubs are real functions (not `jmp` thunks), so the
//! mapping cannot be recovered by reading forwarders at runtime - the static
//! evidence above is the reliable source.

/// Ordinals imported by the AIKA client (from its PE import table).
pub const AIKA_WSOCK32_ORDINALS: [u16; 16] = [
    3, 23, 19, 116, 9, 13, 101, 2, 16, 21, 10, 57, 52, 4, 111, 115,
];

/// `closesocket` (teardown in every connection path).
pub const CLOSESOCKET: u16 = 3;
/// `connect` (server helpers and localhost channel).
pub const CONNECT: u16 = 4;
/// `htons`.
pub const HTONS: u16 = 9;
/// `inet_addr`.
pub const INET_ADDR: u16 = 10;
/// `listen`.
pub const LISTEN: u16 = 13;
/// `recv` (called by `FUN_00464bf0`).
pub const RECV: u16 = 16;
/// `send`.
pub const SEND: u16 = 19;
/// `setsockopt`.
pub const SETSOCKOPT: u16 = 21;
/// `socket`.
pub const SOCKET: u16 = 23;
/// `WSAGetLastError`.
pub const WSA_GET_LAST_ERROR: u16 = 111;
/// `WSAStartup`.
pub const WSA_STARTUP: u16 = 115;

/// Descriptor of one imported ordinal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OrdinalInfo {
    pub ordinal: u16,
    pub name: &'static str,
    /// `true` when the name is backed by call-site evidence in the client,
    /// `false` when it comes only from the classic wsock32.def ordering.
    pub confirmed: bool,
}

/// Known mapping for the imported ordinals.
pub fn known_mapping() -> Vec<OrdinalInfo> {
    let mut result = Vec::new();
    for ordinal in AIKA_WSOCK32_ORDINALS {
        let (name, confirmed) = match ordinal {
            CLOSESOCKET => ("closesocket", true),
            CONNECT => ("connect", true),
            HTONS => ("htons", true),
            INET_ADDR => ("inet_addr", true),
            LISTEN => ("listen", false),
            RECV => ("recv", true),
            SEND => ("send", false),
            SETSOCKOPT => ("setsockopt", false),
            SOCKET => ("socket", true),
            WSA_GET_LAST_ERROR => ("WSAGetLastError", false),
            WSA_STARTUP => ("WSAStartup", false),
            2 => ("bind", false),
            52 => ("gethostbyname", false),
            57 => ("gethostname", false),
            101 => ("WSAAsyncGetHostByName", false),
            116 => ("WSACleanup", false),
            _ => ("unknown", false),
        };
        result.push(OrdinalInfo {
            ordinal,
            name,
            confirmed,
        });
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn mapping_covers_every_imported_ordinal() {
        let mapping = known_mapping();
        assert_eq!(mapping.len(), AIKA_WSOCK32_ORDINALS.len());
        let unique: HashSet<u16> = mapping.iter().map(|m| m.ordinal).collect();
        assert_eq!(
            unique.len(),
            AIKA_WSOCK32_ORDINALS.len(),
            "no duplicate ordinals"
        );
    }

    #[test]
    fn evidence_backed_entries_are_marked_confirmed() {
        let mapping = known_mapping();
        for ordinal in [RECV, CONNECT, CLOSESOCKET, SOCKET, HTONS, INET_ADDR] {
            let entry = mapping
                .iter()
                .find(|m| m.ordinal == ordinal)
                .expect("imported");
            assert!(
                entry.confirmed,
                "ordinal {ordinal} should be evidence-backed"
            );
        }
    }
}
