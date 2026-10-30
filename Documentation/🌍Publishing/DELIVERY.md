# PLUGIN.NDI delivery

← [Publishing](INDEX.md) · [Repo README](../../README.md)

## Built and tested

By hand only: `cd SRC && cargo test && cargo build --bins`. The crate is its own Cargo workspace,
**not** a member of `DISCOVERY.Engine/SRC`, so the shared `apk-plugins:local` image does not compile
it. (PLAN-3405.01, in flight elsewhere, changes that.)

## Shipped

Nowhere yet: there is no `Docker/`, no image and no compose service. The binaries run where they are
built. There is no live URL. The repository
(https://github.com/LikeDotAudio/APK.plugin.vendors.NDI.git) is pushed with every other submodule by
`.apk.scripts/deploy_all.py`.

## Not automated

* No CI builds or tests it.
* Nothing installs the tools on a node; nothing schedules `ndi-discovery --publish`.
