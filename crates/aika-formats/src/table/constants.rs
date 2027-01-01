//! Constants for the static client tables.
//!
//! `SL.bin` server-list records carry a channel status, a nation id and a
//! channel type. These values are shared with the runtime and the game server
//! so the format contract is not written as magic numbers in each codebase.

/// Channel status/load: the static image has no data yet.
pub const SL_STATUS_NO_DATA: i32 = -1;
/// Channel status/load: minimum value the client treats as online/available.
pub const SL_STATUS_ONLINE: i32 = 0;

/// Nation id used when a record has no nation (PvE channels).
pub const SL_NATION_NONE: i32 = 0;
/// Nation id for Elsinore.
pub const SL_NATION_ELSINORE: i32 = 1;
/// Nation id for Ellora.
pub const SL_NATION_ELLORA: i32 = 2;
/// Nation id for Tibérica.
pub const SL_NATION_TIBERICA: i32 = 3;
/// Nation id for Odeon.
pub const SL_NATION_ODEON: i32 = 4;
/// Nation id for Basílica.
pub const SL_NATION_BASILICA: i32 = 5;
/// Highest valid nation id (`NATION_MAX_COUNT` on the server).
pub const SL_NATION_MAX: i32 = 5;

/// PvP / war channel.
pub const SL_CHANNEL_TYPE_PVP: i32 = 0;
/// PvE channel 1.
pub const SL_CHANNEL_TYPE_PVE_1: i32 = 1;
/// PvE channel 2.
pub const SL_CHANNEL_TYPE_PVE_2: i32 = 2;
