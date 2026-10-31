# 🛣 Improvements — PLUGIN.NDI (from the 2026-10-30 architecture audit)

What this repo should change to meet the standard, most valuable first. Source: [🔍Audits/ARCHITECTURE-AUDIT.md](../%F0%9F%94%8DAudits/ARCHITECTURE-AUDIT.md).
← [Roadmap](INDEX.md)

| # | Improvement | Category | Effort (S/M/L) | Evidence |
|---|---|---|---|---|
| 1 | A versioned JSON schema in the SDK/contracts for `Vendors/NDI/Source/*`, `DiscoveryServer/*` and `incoming/api`, checked by a contract test. This repo's side (tests on the published key sets) is delivered; **waiting on contracts/ (handoff filed)**. | Testing & Contracts | M | `SRC/src/mqtt.rs` `SOURCE_KEYS`, `SERVER_KEYS` |

Everything else is delivered — see [🌍Publishing/DELIVERY.md](../%F0%9F%8C%8DPublishing/DELIVERY.md).
