# beichen-menus

Independent Rust/WASM YAML chest GUI menu plugin for BeichenMC with DeluxeMenus-compatible YAML schemas, multi-page pagination, view/click requirements, and click actions.

Target runtime: **BeichenMC `v0.3.0-mc26.4`** (`beichenmc:plugin@0.14.0` + `beichenmc:gui-context@0.1.0` / `wasm32-wasip2`).

## Features

- **Multi-Menu YAML Config**: `plugins/menus/config.yml` plus `plugins/menus/menus/*.yml` (with auto-discovery), configurable rows (`1..=6` or `size: 9..=54`), MiniMessage / legacy `&` titles with `{player}`, `{world}`, `{online}`, `{page}`, `{pages}`, dynamic `open_command` aliases, and optional `fill_item` / `border_item`.
- **Rich Item Layout**: multi-slot specs (`slot: 4`, `slots: ["0-8", "18,26"]`), custom display names, lore, player heads (`head-{player}` or `skull_owner`), item counts, priority slot resolution, and multi-page pagination (`page: N`, `[next_page]`, `[prev_page]`).
- **Requirements & Deny Actions**: `open_requirement`, `view_requirement`, `click_requirement`, `left_click_requirement`, `right_click_requirement` supporting `has permission` / `!has permission`, `world` / `!world`, and `gamemode` / `!gamemode`.
- **Click Actions**: `[player] <cmd>`, `[console] <cmd>`, `[message] <text>`, `[open] <menu> [page]`, `[close]`, `[sound] <sound> [vol] [pitch]`, `[refresh]`, `[next_page]`, `[prev_page]`.
- **Collision-Free & Idle-Muted**: tracks active menus by `beichenmc:gui-context@0.1.0` opaque instance IDs and dynamically mutes `GuiClick` / `MenuClose` listeners when 0 menus are open.

## Commands & Permissions

| Command | Permission | Description |
|---|---|---|
| `/gui <name> [player]` | `menus.open` / `menus.open.others` | Open a configured menu (defaults to `main` when omitted) |
| `/dm open <menu> [player]` / `/menus open <menu> [player]` | `menus.open` / `menus.open.others` | Open a menu (alias) |
| `/dm list` / `/menus list` | `menus.list` | List loaded menus |
| `/dm reload` / `/menus reload` | `menus.reload` | Reload menu YAML definitions |

*(Tip: to bind `/menu` directly to a YAML menu when `beichen-customcmd` is not installed, add `menu` to a menu's `open_command` list.)*

## Build & Test

```bash
rustup target add wasm32-wasip2
cargo build --release -p menus --target wasm32-wasip2
```

Output component: `target/wasm32-wasip2/release/menus.wasm` (deploy alongside `menus/plugin.toml` as `menus.toml`).

### Host unit tests (`menus-core`)

```bash
cargo test --target x86_64-pc-windows-gnu -p menus-core
```

## Interoperability Notice

This is an independent Rust implementation built for BeichenMC. No upstream source code is copied or bundled. Not affiliated with or endorsed by DeluxeMenus or its authors.

## License

MIT License (see `LICENSE`).
