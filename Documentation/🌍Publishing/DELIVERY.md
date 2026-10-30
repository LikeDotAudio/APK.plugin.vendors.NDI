# PLUGIN.NDI delivery

← [Publishing](INDEX.md) · [Repo README](../../README.md)

## Built and tested

As a member of the plugin workspace `DISCOVERY.Engine/SRC`: `cargo test -p apkaudio-ndi` there, and
the shared `apk-plugins:local` image (`DISCOVERY.Engine/Docker/Dockerfile`) compiles all four binaries
with every other plugin.

## Shipped

As `Plugin-NDI` from `Docker/docker-compose.yml` (profile `vendors`, host network), running `apk-ndi`
from `apk-plugins:local`. It starts with the other plugins once `DISCOVERY.Engine/Docker/docker-compose.yml`
`include:`s that file. There is no live URL. The repository
(https://github.com/LikeDotAudio/APK.plugin.vendors.NDI.git) is pushed with every other submodule by
`.apk.scripts/deploy_all.py`.

## Not automated

* No CI builds or tests it.
* The tools run inside `Plugin-NDI` by `docker exec`; nothing installs them on a node outside it.
