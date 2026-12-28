# AIKA Runtime - Event System

> **Experimental (Windows 32-bit only):** The `aika-runtime*` crates (`publish = false`) are experimental in-process tooling and are not part of the stable asset-conversion releases.

Implemented in `crates/aika-runtime/src/event/` and `src/observer/`.

## Model

- `EventId` - interned event name (`Arc<str>`), hashable and ordered.
- `Event` - `{ id, version, seq, source, timestamp_ms, payload }`, fully owned.
- `EventPayload` - `Empty`, `Tick`, `Net { direction, opcode, data: Arc<[u8]> }`,
  `Window`, `Text`, `Custom(Arc<dyn Any + Send + Sync>)`. No variant borrows a
  buffer: producers copy network bytes before enqueueing.
- `EventMeta` / `EventCatalog` - static description per event (version,
  stability, class, coalescing, schema, description). Duplicate ids with
  conflicting versions are rejected.

## Bus

`EventBus` (`event::bus`) combines the catalog, two bounded queues (one per
class) and the observer registry.

- `publish(event)` - callable from any thread, never blocks. Unregistered
  events are dropped.
- `pump_main(budget)` - main-thread drain with a wall-clock budget and a
  per-pump event cap; the only place subscribers run.
- Backpressure - `Reliable` queues drop the newest event on overflow and
  count it; `Lossy` queues drop the oldest and coalesce consecutive events
  with the same id when the metadata enables it (ticks keep the newest).
- Metrics - published/dispatched/callbacks/errors/panics/denied/backpressure
  plus per-queue `{ queued, dropped, coalesced }`.

## Observers

`ObserverRegistry` (`observer`) stores subscriptions in generation-tagged
slots (`SubscriptionHandle { slot, generation }`), so stale handles can never
reach a recycled callback (ABA safe).

- Ordering: priority descending, then registration order.
- Filters: `All`, `Opcode(u16)`, `Predicate(fn)`.
- `CallbackKind::Rust(fn)` runs in-process; `CallbackKind::External { token }`
  is resolved by an `ExternalDispatcher` (the Lua host) so this crate stays
  scripting-agnostic.
- Failure isolation: panics are caught per callback and recorded; the chain
  continues with the next subscriber.
- Ownership: each subscription may be owned by a module; `revoke_owner`
  removes all of a module's subscriptions at unload, and `once`
  subscriptions unsubscribe themselves after firing.

## Tests

`cargo test -p aika-runtime` covers priority ordering, filters, once,
stop/deny, stale handles, owner revocation, panic isolation, concurrent
publishers (`delivered + dropped == published`), lossy coalescing and the
external dispatcher path.
