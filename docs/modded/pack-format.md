# Mod pack export format (format 1)

A *pack export* is a folder describing the content of one modded 1.20.1 server.
The exporter mod (`modded/exporter`) writes it by running the real pack; the
client reads it with `--mod-pack <dir>`. Nothing in it is committed here: it
holds other people's assets.

```
pack.json          format, versions, mods, network channels
blocks.json        same schema as pomme-client/src/world/block/data/blocks-1.20.1.json
state.json         same schema as state-1.20.1.json
piston.json        same schema as piston-1.20.1.json
behavior.json      same schema as block_behavior.json
registries.json    registry key -> entry names, index == network id
resources/         a resource pack: pack.mcmeta and assets/<namespace>/...
```

Rules:

- **Names**: a `minecraft` entry is written without its namespace (`stone`), as
  in Pomme's own tables. Any other entry keeps it (`create:shaft`).
- **Block state ids** are the server's own `BLOCK_STATE_REGISTRY` ids, dense and
  in order, so `blocks.json` covers vanilla and modded blocks alike.
- `version` in `blocks.json` and `state.json` is `1.20.1`.
- **Property order** matches the id order: the last property varies fastest.
- `registries.json` is `{"registries": {"block": [..], "item": [..],
  "entity_type": [..], "block_entity_type": [..], "menu": [..], ...}}`. An unused
  id is `null`.
- A shape that can't be computed (a mod throws, or a coordinate isn't on the
  1/16 grid for a face mask) falls back to a full cube or empty mask and is
  listed in `warnings.txt`. The exporter never stops at one bad block.

`pack.json`:

```json
{
  "format": 1,
  "minecraft": "1.20.1",
  "protocol": 763,
  "loader": "forge",
  "loader_version": "47.x.y",
  "mods": [{"id": "examplemod", "version": "1.0.0"}]
}
```

Forge numbers content per world, so another server running the same pack uses
other ids. It sends them at login: when they differ the client saves them as
`server-ids.json` in the export, and asks for a restart, after which its tables
follow that server. A server with content the export lacks is refused.
