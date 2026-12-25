# PLUGIN.NDI operator manual

← [Manual and Artifacts](INDEX.md) · [Wiki home](../README.md) · [Repo README](../../README.md)

This manual is in ASD-STE100 Simplified Technical English.

## Purpose

This plugin finds NDI video sources and publishes them. Three command-line tools help you manage a fleet: access settings, discovery and path checks. The plugin never receives video.

## Before you start

- The broker must run on the node.
- The node must be on the network of the sources, or you must give a subnet to sweep.
- The node must have the `vendors` profile.

## Start the plugin

1. Open a terminal in the APK.audio monorepo.
2. Start the container:

```sh
COMPOSE_PROFILES=vendors docker compose -f 'PODS/POD.THICK/PLUGINS/PLUGIN.NDI/Docker/docker-compose.yml' up -d
```

3. Watch `APK.audio/System/Vendors/NDI/Source/#`.

## Screen description

The plugin has no panel. The picture shows the list of things that the tool `ndi-validate` does not determine, and the planning figures that it uses.

![Source listing of the limits of ndi-validate](../%F0%9F%93%B8Shots/validate-limits.png)

## Operate

### Find sources behind a router

1. Set `sweep` in `config.ini` to the subnet, for example `10.0.0.0/24`.
2. Restart the container.

CAUTION: A sweep connects to each address in the subnet. Use it only on your own network.

The plugin refuses a subnet wider than /22 unless you use `--force` with a tool.

### Check the Access Manager settings of a computer

1. Run `ndi-access show`.
2. Write a policy file.
3. Run `ndi-access diff --policy policy.json`. The exit code is 1 when the computer differs.
4. Run `ndi-access apply --policy policy.json --dry-run`, then run it again without `--dry-run`.

The tool changes only the keys that you give. It keeps every other key.

### Check a path

1. Run `ndi-validate --format 1920x1080p60 --class hb --target <host>`.
2. Read the verdict.
3. Read the list at the end. It names what the tool cannot determine.

## Troubleshooting

| Problem | Cause | Action |
|---|---|---|
| No source appears | mDNS does not cross a router | Set `servers` or `sweep` |
| The agent does not start and names a key | A key is missing from the config | Add the key |
| A source shows `host:port` as its name | Only a sweep found it | Wait for mDNS, or use a Discovery Server |
| A tool prints the usage line | An unknown argument | Correct the argument. There is no `--help` |
| `ndi-access` changes nothing | The config is in another place | Give `--config`, or set `NDI_CONFIG_FILE` |

## Limits

- NDI uses a closed stream protocol. The repository has no NDI SDK, so it never decodes a frame.
- The bandwidth figures are the planning figures of NDI, not measurements.
- One pass runs every 30 seconds.

*Part of APK.audio. MIT Licence.*
