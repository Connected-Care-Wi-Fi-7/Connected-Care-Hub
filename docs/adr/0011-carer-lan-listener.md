# ADR 0011: Carer phone alerts over one LAN listener

## Status

Proposed (draft for #122 and #124, not yet reviewed by the team)

## Date

2027-01-02

## Context

Carers should get every configured alert on their iPhone while the phone is on the hub's Wi-Fi: possible falls as time-sensitive notifications, everything else as regular notifications (#122). Several carers can be paired to one hub, and a phone follows one hub. The iOS app lives in Connected-Care-iOS (issues 1 to 10 there).

Today the hub cannot reach a phone:

- Every listener must bind to `127.0.0.1` (`CONTRIBUTING.md:110`, `AGENTS.md:81`, `docs/ARCHITECTURE.md:112`). `scripts/check-localhost-bind` enforces this in the required `localhost-bind` CI job (`.github/workflows/ci.yml:55-60`, `CONTRIBUTING.md:16`). It bans wildcard addresses everywhere and any IPv4 literal other than `127.0.0.1` in a bind call or `bind`/`listen` setting.
- `deny.toml` bans TLS libraries (`rustls` at `deny.toml:74`, `native-tls`, `openssl`), WebSocket crates, `hyper`, `h2`, `quinn` and all HTTP clients.
- FR-05 requires all processing on the on-premise gateway "without transmitting raw RF or sensor data off-site" (`SPECIFICATION.md:92`). The integration note for FR-04 says alerts go to the local log and the app's alert panel for now, and later sinks stay "on the local network" (`SPECIFICATION.md:139`). FR-08 says the dashboard is hosted no further than localhost (`SPECIFICATION.md:95`).

What the hub already has:

- `Alert` carries `id`, a session-relative `timestamp`, `kind` (`PossibleFall` or `ZoneEntry`), `track_id` and `zone_id` (`crates/cc-core/src/lib.rs:239-259`).
- `AlertSink::publish` is the seam for new destinations (`crates/cc-core/src/alert_sink.rs`). `cc-alerts` wraps a sink with `RetryingSink` and an `UndeliveredLog` (`crates/cc-alerts/src/retry.rs:36`, `:91`).
- The pipeline runs stages on threads joined by channels (`docs/ARCHITECTURE.md:25`). No async runtime is a workspace dependency (`Cargo.toml`).

Schedule: M2 is due 2027-01-29 and M3 on 2027-02-26 (GitHub milestones). #122, #124, #125, #126 and #127 are all in M2. The Local Push Connectivity entitlement request (Connected-Care-iOS#2) has not been submitted yet, and #122 and iOS#2 report a lead time of a month or more.

## Decision

### 1. Delivery path

We will build one hub protocol that works for both iOS delivery modes, and choose the iOS mode by date:

- **M2 (2027-01-29): app open or briefly in the background (option b).** The app keeps a connection to the hub and posts local notifications when an alert arrives. iOS suspends a backgrounded app after a short time, so alerts are missed while the app is suspended or closed. The viewer on the hub stays the primary alert surface, and docs and the demo say so.
- **M3 (2027-02-26): Local Push Connectivity (option a), if Apple approves the entitlement in time.** An `NEAppPushProvider` extension, limited to the hub's Wi-Fi SSID, holds the same connection and posts the notifications, including when the app is closed. If approval has not arrived by 2027-02-12, we stay on option b for M3 and record the limitation in the FR-07 evaluation report.
- **APNs (option c) is rejected.** Every alert would go through Apple's servers, which is a cloud dependency (FR-05 title, `SPECIFICATION.md:92`) and outbound network code (`CONTRIBUTING.md:109`).

The entitlement request (iOS#2) should be sent now. Sending it does not commit us to option a.

### 2. One LAN listener

We will allow exactly one LAN-facing listener, in a new crate `cc-notify` (#125):

- **Off by default.** It starts only when the local, git-ignored pipeline config has `enabled = true` in its carer-devices table. With no table, or `enabled = false`, no socket is opened.
- **One TCP port** for pairing and alerts. No UDP, no multicast, no mDNS, no second port.
- **One configured address.** It binds to the single private IPv4 address set in config (for example the hub's Wi-Fi interface address). Wildcard addresses stay banned. At startup `cc-notify` refuses wildcard and public addresses; it accepts only `10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16` and `169.254.0.0/16`, plus `127.0.0.1` for tests. IPv6 is out of scope for now.
- **Accept only.** The hub never opens a connection. Phones connect to the hub.
- **Hard allowlist.** The paired-device registry (#126) is the only way in. A connection that does not present a valid, unrevoked device credential in its first message is closed, and nothing is sent to it. A new device can be added only while pairing is open on the hub (section 4). With no pairing started on the hub, no new device can join, however many phones try.
- **Limits:** at most 8 paired devices (configurable). When the registry is full, pairing cannot be started until a device is revoked. One connection per device, a 4 KiB maximum frame, and a 60 s idle timeout with client pings.

### 3. Transport and device authentication

- **TLS 1.3 over TCP**, with length-prefixed JSON frames: a 4-byte big-endian length, then UTF-8 JSON with a `"v": 1` protocol version. No HTTP and no WebSocket: they add banned crates (`hyper`, `tungstenite`) and nothing we need. The messages are documented in `docs/MOBILE_PROTOCOL.md` (#125). The phone sends only `pair`, `hello` and `ping`; `ack` is added later if #123 agrees.
- **Blocking I/O on threads**, one per connection, bounded by the device limit. This matches the pipeline and needs no async runtime.
- **Device credential:** pairing issues a random 256-bit credential. The phone sends it in `hello` over the pinned TLS connection. The hub stores only its SHA-256 hash, with the device name, paired time and last seen (#126). Revoking a device deletes its row and closes its connection.

### 4. Pairing and hub identity pinning

- The first time the listener is enabled, the hub makes an ECDSA P-256 key and a self-signed certificate in its local data folder, which is git-ignored and never committed.
- The phone pins the SHA-256 fingerprint of the hub's public key (SPKI), so re-issuing the certificate with the same key does not break pairing.
- **Pairing window.** Pairing is open only while the viewer shows the QR code (#127). It closes as soon as one device has paired, when the code expires, when the administrator closes the panel, or after repeated wrong codes. While it is closed, the hub rejects every `pair` message.
- **Rotating QR.** Each pairing attempt makes a new QR code with a new one-time secret. The secret expires within minutes, works once, and is useless after the window closes. Starting another attempt invalidates the previous code.
- **The QR never holds the long-term credential.** The QR payload (#126) holds only the hub address, port, one-time pairing secret and hub key fingerprint. The long-term device credential is created by the hub after a successful `pair`, sent once over the pinned TLS connection, and stored on the phone (the iOS keychain). A photo of an old QR code is therefore worth nothing.
- The typed-code path cannot carry the fingerprint, so the phone shows a short form of it and the carer checks it matches the viewer before confirming.
- Exact code length, expiry and attempt limit are set in #126, within the rules above.

### 5. Privacy: what may leave the hub

An alert message may carry only:

| Field | Source |
| --- | --- |
| `v` | protocol version |
| `alert_id` | `Alert::id` |
| `kind` | `possible_fall` or `zone_entry` from `Alert::kind` |
| `priority` | `time_sensitive` for falls, `normal` otherwise |
| `time` | wall-clock UTC, added by the sink (#125) |
| `zone` | zone name from the room config, only when `Alert::zone_id` is set |

It never carries track IDs, positions, heights, confidence, CSI or other sensor data, or any name of a person. Zone names are labels chosen by the administrator. The setup docs tell administrators to use place names (such as "Bed" or "Bathroom"), never a resident's name or room number.

Lock screen: the notification title is the alert type ("Possible fall" or "Someone entered a zone") and the body is generic ("Open Connected Care for details"). The zone name appears only inside the unlocked app.

### 6. Dependencies

- **Unban `rustls` for `cc-notify` only**, using a `wrappers = ["cc-notify"]` entry so no other crate can depend on it. Use `default-features = false` with the `ring` provider and `std`, TLS 1.3 only. The `aws-lc-rs` provider is avoided: it needs a C toolchain, and its licence may fall outside the allow list.
- **Add `rcgen`** (with `ring`) to make the self-signed certificate.
- **Stay banned:** `hyper`, `h2`, `quinn`, all WebSocket crates, `native-tls`, `openssl`, all HTTP clients and telemetry.
- No async runtime and no mDNS crate.
- A throwaway workspace test (not committed) ran `cargo deny --all-features check` (cargo-deny 0.22.2) with this `deny.toml` on 2027-01-02:
  - `cc-notify` with `rustls 0.23` (`ring`, `std`) and `rcgen 0.14` (`ring`, `pem`) passes bans, licences, advisories and sources. No `aws-lc-rs` is pulled in. The licences found include `ring` (Apache-2.0 AND ISC), `rustls-webpki` (ISC) and `subtle` (BSD-3-Clause), all in the allow list.
  - A second crate that depends on `rustls` fails with `banned`, so the `wrappers` entry does what we want.
  - On this repository, where `cc-notify` does not exist yet, the check passes with one `unused-wrapper` warning. The warning goes away when #125 adds the crate.

### 7. Still no outbound or cloud code

We will enforce this in four layers:

1. `deny.toml` keeps every HTTP client, transport stack and telemetry crate banned, and lets only `cc-notify` use `rustls`.
2. `scripts/check-localhost-bind` keeps its wildcard ban with no new exceptions. It allows a non-loopback `TcpListener::bind` only in `crates/cc-notify/src/listener.rs`. A new rule fails on `TcpStream::connect`, `UdpSocket::connect`, `.send_to(` and `rustls::ClientConnection` outside `tests/` folders. `scripts/test-check-localhost-bind` gets a case for each rule.
3. `cc-notify` only accepts connections and validates the bind address at startup (section 2).
4. The PR template checklist and review still apply. The checks read text only, so an address built at runtime is not seen.

## Consequences

- The hub protocol, pairing and the `cc-notify` sink (#125, #126, #127) can start now and do not depend on Apple. Only the iOS extension (iOS#6) waits for the entitlement.
- Until option a ships, carers miss alerts when the app is suspended or closed. This is acceptable for a simulator-driven demonstrator but not for real care use, and the docs must say so.
- The zero-cloud rule becomes "no outbound code, one agreed LAN listener". Docs, the spec, the bind check and `deny.toml` change to match in the same pull request.
- The hub now holds a private key and device credential hashes. Both live in the local data folder, are git-ignored, and are not personal data. Revoking a device or deleting the folder is how a hub is reset.
- A DHCP change to the hub's address breaks pairing until the carer scans a new QR. The setup docs recommend a DHCP reservation for the hub.
- `rustls` and `rcgen` add a few transitive crates, all limited to `cc-notify` and checked by `cargo deny`.
- No `cc-core` contract changes. `cc-notify` implements the existing `AlertSink` and is wrapped in the existing `RetryingSink`, so a disconnected phone never blocks the pipeline.
- The sink is wired in `cc-pipeline` after #142 merges, since #142 rewires that runner (`crates/cc-pipeline/src/localisation.rs` on its branch). It therefore receives only zone entries from measured tracks, not predicted ones.

## Alternatives considered

- **APNs:** rejected, see section 1.
- **Local Push Connectivity only:** rejected as the only path, because approval may not arrive before M2 or M3.
- **WebSocket or HTTPS:** needs banned crates (`tungstenite`, `hyper`) for no benefit on a private two-party link.
- **Noise protocol (`snow`) instead of TLS:** avoids unbanning `rustls`, but iOS has no built-in Noise support, so the iOS team would implement or vendor it. TLS with pinning is built into Apple's Network framework.
- **Mutual TLS with client certificates:** stronger device identity, but client identities on iOS add keychain and provisioning work. A bearer credential over pinned TLS is enough for one hub on a home or care-home network.
- **Plain TCP with no encryption:** rejected. Alerts and credentials would be readable by anyone on the Wi-Fi.
- **Binding to `0.0.0.0`:** would survive address changes, but exposes the port on every interface, including any wired or VPN interface. The wildcard ban stays.
- **mDNS/Bonjour discovery:** opens a second, multicast socket. The QR code already carries the address.
