# APK:plugin:NDI

NDI — Access Manager configuration, Discovery Server management and SDK-free stream validation.

| | |
|---|---|
| **Recipe** | none yet — no `Docker/`. The crate has three binaries and nothing builds them into an image or runs them |
| **Source** | `SRC/` (this repository — https://github.com/LikeDotAudio/APK.plugin.vendors.NDI.git) — `apkaudio-ndi`, bins `ndi-access`, `ndi-discovery`, `ndi-validate` |
| **Workspace** | its own (`SRC/Cargo.toml` carries `[workspace]` and `SRC/Cargo.lock`) — NOT a member of the plugin workspace, so the shared plugin image does not compile it |
| **Talks to** | NDI's own config files and Discovery Server; not the bus |

Was `Vendors/NDI/` in the retired VENDORS repository. It is filed as a plugin because it is one-per-vendor like the other `APK:plugin:*` stacks; it becomes a container when one of its binaries has a headless role and a line in `APK:plugins:Build`.

---

*© 2026 — Written & Maintained by Anthony P. Kuzub. MIT Licence.*
