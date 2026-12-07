#![forbid(unsafe_code)]
//! `menus-core` — Pure-Rust YAML chest menu parser, requirement evaluator, pagination resolver,
//! and click action engine for `beichen-menus`.

use std::collections::{BTreeMap, BTreeSet};
use serde::{Deserialize, Deserializer, Serialize};

/// Default `plugins/menus/config.yml`.
pub const DEFAULT_CONFIG: &str = r#"# beichen-menus configuration
gui_menus:
  main:
    file: main.yml
"#;

/// Default `plugins/menus/menus/main.yml`.
pub const DEFAULT_MAIN_MENU: &str = r#"menu_title: "<gold><bold>Server Menu</bold></gold> <gray>({page}/{pages})</gray>"
rows: 3
open_command:
  - servermenu
border_item:
  material: minecraft:gray_stained_glass_pane
  display_name: " "
items:
  info:
    material: minecraft:compass
    slot: 11
    display_name: "<aqua>Player Info</aqua>"
    lore:
      - "<gray>Player: <white>{player}</white>"
      - "<gray>World: <yellow>{world}</yellow>"
      - "<gray>Online: <green>{online}</green>"
    left_click_commands:
      - "[message] <gold>[Menus]</gold> <gray>Hello <white>{player}</white>!"
      - "[sound] minecraft:entity.experience_orb.pickup 1.0 1.2"
  close:
    material: minecraft:barrier
    slot: 15
    display_name: "<red>Close</red>"
    click_commands:
      - "[close]"
"#;

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct MenuFileRef {
    pub file: String,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct MenusConfig {
    pub gui_menus: BTreeMap<String, MenuFileRef>,
}

impl MenusConfig {
    pub fn from_yaml(raw: &str) -> Result<Self, serde_yaml::Error> {
        serde_yaml::from_str(raw)
    }

    pub fn builtin_default() -> Self {
        Self::from_yaml(DEFAULT_CONFIG).unwrap_or_default()
    }
}

/// Deserialize either a single string or a list of strings.
fn deserialize_string_or_vec<'de, D>(deserializer: D) -> Result<Vec<String>, D::Error>
where
    D: Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum OneOrMany {
        One(String),
        Many(Vec<String>),
    }
    match Option::<OneOrMany>::deserialize(deserializer)? {
        None => Ok(Vec::new()),
        Some(OneOrMany::One(s)) => Ok(vec![s]),
        Some(OneOrMany::Many(v)) => Ok(v),
    }
}

/// Deserialize slot list entries that may be YAML integers or strings (`"0-8"`, `"4"`).
fn deserialize_slot_specs<'de, D>(deserializer: D) -> Result<Vec<String>, D::Error>
where
    D: Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum SlotVal {
        Int(u8),
        Str(String),
    }
    let vals = Option::<Vec<SlotVal>>::deserialize(deserializer)?.unwrap_or_default();
    Ok(vals
        .into_iter()
        .map(|v| match v {
            SlotVal::Int(n) => n.to_string(),
            SlotVal::Str(s) => s,
        })
        .collect())
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Requirement {
    #[serde(rename = "type")]
    pub kind: String,
    pub permission: Option<String>,
    pub world: Option<String>,
    pub gamemode: Option<String>,
    pub value: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct RequirementSet {
    pub requirements: BTreeMap<String, Requirement>,
    pub deny_commands: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(default)]
pub struct MenuItemDef {
    pub material: String,
    pub skull_owner: Option<String>,
    pub amount: i32,
    pub slot: Option<u8>,
    #[serde(deserialize_with = "deserialize_slot_specs")]
    pub slots: Vec<String>,
    pub priority: i32,
    pub display_name: Option<String>,
    pub lore: Vec<String>,
    pub glow: bool,
    pub page: Option<usize>,
    pub view_requirement: Option<RequirementSet>,
    pub click_requirement: Option<RequirementSet>,
    pub left_click_requirement: Option<RequirementSet>,
    pub right_click_requirement: Option<RequirementSet>,
    pub click_commands: Vec<String>,
    pub left_click_commands: Vec<String>,
    pub right_click_commands: Vec<String>,
    pub shift_left_click_commands: Vec<String>,
    pub shift_right_click_commands: Vec<String>,
}

impl Default for MenuItemDef {
    fn default() -> Self {
        Self {
            material: "minecraft:stone".to_string(),
            skull_owner: None,
            amount: 1,
            slot: None,
            slots: Vec::new(),
            priority: 0,
            display_name: None,
            lore: Vec::new(),
            glow: false,
            page: None,
            view_requirement: None,
            click_requirement: None,
            left_click_requirement: None,
            right_click_requirement: None,
            click_commands: Vec::new(),
            left_click_commands: Vec::new(),
            right_click_commands: Vec::new(),
            shift_left_click_commands: Vec::new(),
            shift_right_click_commands: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct MenuDef {
    pub menu_title: String,
    pub size: Option<u8>,
    pub rows: Option<u8>,
    #[serde(deserialize_with = "deserialize_string_or_vec")]
    pub open_command: Vec<String>,
    pub open_requirement: Option<RequirementSet>,
    pub fill_item: Option<MenuItemDef>,
    pub border_item: Option<MenuItemDef>,
    pub items: BTreeMap<String, MenuItemDef>,
}

impl MenuDef {
    pub fn from_yaml(raw: &str) -> Result<Self, serde_yaml::Error> {
        serde_yaml::from_str(raw)
    }

    pub fn resolved_rows(&self) -> u8 {
        if let Some(r) = self.rows {
            return r.clamp(1, 6);
        }
        if let Some(sz) = self.size {
            return ((sz.max(9) + 8) / 9).clamp(1, 6);
        }
        3
    }

    pub fn total_pages(&self) -> usize {
        self.items
            .values()
            .filter_map(|i| i.page)
            .max()
            .unwrap_or(1)
            .max(1)
    }
}

/// Viewer context used for requirement checks and placeholder expansion.
#[derive(Debug, Clone, Default)]
pub struct ViewerContext {
    pub player: String,
    pub world: String,
    pub gamemode: String,
    pub online: usize,
    pub page: usize,
    pub pages: usize,
}

/// Normalize a material name (`DIAMOND_SWORD` -> `minecraft:diamond_sword`, `head-<name>` -> `minecraft:player_head`).
pub fn normalize_material(raw: &str, ctx: &ViewerContext) -> (String, Option<String>) {
    let trimmed = raw.trim();
    if let Some(owner) = trimmed
        .strip_prefix("head-")
        .or_else(|| trimmed.strip_prefix("HEAD-"))
    {
        return (
            "minecraft:player_head".to_string(),
            Some(expand_placeholders(owner, ctx)),
        );
    }
    let lower = trimmed.to_ascii_lowercase().replace(' ', "_");
    let mat = if lower.contains(':') {
        lower
    } else {
        format!("minecraft:{lower}")
    };
    (mat, None)
}

/// Expand `{player}`, `{world}`, `{online}`, `{page}`, `{pages}` (and `%...%` aliases).
pub fn expand_placeholders(input: &str, ctx: &ViewerContext) -> String {
    if !input.contains('{') && !input.contains('%') {
        return input.to_string();
    }
    let short_world = ctx.world.strip_prefix("minecraft:").unwrap_or(&ctx.world);
    input
        .replace("{player}", &ctx.player)
        .replace("%player%", &ctx.player)
        .replace("{world}", short_world)
        .replace("%world%", short_world)
        .replace("{online}", &ctx.online.to_string())
        .replace("%online%", &ctx.online.to_string())
        .replace("{page}", &ctx.page.to_string())
        .replace("{pages}", &ctx.pages.to_string())
}

/// Parse slot definitions (`slot` + `slots` with ranges `"0-8"` and comma lists `"0,8,18"`)
/// bounded by `slot_count`.
pub fn parse_slots(item: &MenuItemDef, slot_count: u8) -> Vec<u8> {
    let mut set = BTreeSet::new();
    if let Some(s) = item.slot {
        if s < slot_count {
            set.insert(s);
        }
    }
    for spec in &item.slots {
        for part in spec.split(',') {
            let p = part.trim();
            if let Some((a, b)) = p.split_once('-') {
                if let (Ok(start), Ok(end)) = (a.trim().parse::<u8>(), b.trim().parse::<u8>()) {
                    let (lo, hi) = if start <= end { (start, end) } else { (end, start) };
                    for idx in lo..=hi {
                        if idx < slot_count {
                            set.insert(idx);
                        }
                    }
                }
            } else if let Ok(idx) = p.parse::<u8>() {
                if idx < slot_count {
                    set.insert(idx);
                }
            }
        }
    }
    set.into_iter().collect()
}

/// Compute outer border slot indices for a chest grid of `rows` rows (`1..=6`).
pub fn border_slots(rows: u8) -> Vec<u8> {
    let rows = rows.clamp(1, 6);
    let mut out = Vec::new();
    for r in 0..rows {
        for c in 0..9u8 {
            if r == 0 || r + 1 == rows || c == 0 || c == 8 {
                out.push(r * 9 + c);
            }
        }
    }
    out
}

/// Evaluate a single requirement against `ctx` and `has_perm`.
pub fn eval_requirement<F>(req: &Requirement, ctx: &ViewerContext, has_perm: &F) -> bool
where
    F: Fn(&str) -> bool,
{
    let raw_kind = req.kind.trim().to_ascii_lowercase();
    let (inverted, kind) = if let Some(rest) = raw_kind.strip_prefix('!') {
        (true, rest.trim())
    } else if let Some(rest) = raw_kind.strip_prefix("not-") {
        (true, rest.trim())
    } else {
        (false, raw_kind.as_str())
    };

    let matched = match kind {
        "has permission" | "permission" | "perm" => {
            let node = req
                .permission
                .as_deref()
                .or(req.value.as_deref())
                .unwrap_or("");
            !node.is_empty() && has_perm(node)
        }
        "world" | "in world" => {
            let target = req.world.as_deref().or(req.value.as_deref()).unwrap_or("");
            let short = ctx.world.strip_prefix("minecraft:").unwrap_or(&ctx.world);
            target.eq_ignore_ascii_case(&ctx.world) || target.eq_ignore_ascii_case(short)
        }
        "gamemode" | "game_mode" => {
            let target = req
                .gamemode
                .as_deref()
                .or(req.value.as_deref())
                .unwrap_or("");
            target.eq_ignore_ascii_case(&ctx.gamemode)
        }
        _ => true,
    };

    if inverted { !matched } else { matched }
}

/// Evaluate a `RequirementSet` (`true` if all requirements pass).
pub fn eval_requirement_set<F>(set: &RequirementSet, ctx: &ViewerContext, has_perm: &F) -> bool
where
    F: Fn(&str) -> bool,
{
    set.requirements
        .values()
        .all(|r| eval_requirement(r, ctx, has_perm))
}

/// Click type simplified for menu action dispatch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuClickKind {
    Left,
    Right,
    ShiftLeft,
    ShiftRight,
    Other,
}

/// Parsed click action.
#[derive(Debug, Clone, PartialEq)]
pub enum ClickAction {
    PlayerCommand(String),
    ConsoleCommand(String),
    Message(String),
    OpenMenu { name: String, page: usize },
    Close,
    Sound { sound: String, volume: f32, pitch: f32 },
    Refresh,
    NextPage,
    PrevPage,
}

/// Parse one DeluxeMenus-style action string (e.g. `"[player] spawn"`, `"[sound] ... 1.0 1.0"`).
pub fn parse_action(raw: &str, ctx: &ViewerContext) -> Option<ClickAction> {
    let expanded = expand_placeholders(raw.trim(), ctx);
    let trimmed = expanded.trim();
    if trimmed.is_empty() {
        return None;
    }

    let lower = trimmed.to_ascii_lowercase();
    if lower == "[close]" {
        return Some(ClickAction::Close);
    }
    if lower == "[refresh]" {
        return Some(ClickAction::Refresh);
    }
    if lower == "[next_page]" || lower == "[nextpage]" {
        return Some(ClickAction::NextPage);
    }
    if lower == "[prev_page]" || lower == "[prevpage]" || lower == "[previous_page]" {
        return Some(ClickAction::PrevPage);
    }

    let (tag, rest) = trimmed.split_once(']')?;
    let tag_lower = tag.trim_start_matches('[').trim().to_ascii_lowercase();
    let payload = rest.trim();

    match tag_lower.as_str() {
        "player" => Some(ClickAction::PlayerCommand(
            payload.trim_start_matches('/').to_string(),
        )),
        "console" => Some(ClickAction::ConsoleCommand(
            payload.trim_start_matches('/').to_string(),
        )),
        "message" | "msg" => Some(ClickAction::Message(payload.to_string())),
        "open" | "openguimenu" => {
            let mut parts = payload.split_whitespace();
            let name = parts.next()?.to_string();
            let page = parts
                .next()
                .and_then(|p| p.parse::<usize>().ok())
                .unwrap_or(1)
                .max(1);
            Some(ClickAction::OpenMenu { name, page })
        }
        "sound" => {
            let mut parts = payload.split_whitespace();
            let sound = parts.next()?.to_string();
            let volume = parts
                .next()
                .and_then(|v| v.parse::<f32>().ok())
                .unwrap_or(1.0)
                .clamp(0.0, 2.0);
            let pitch = parts
                .next()
                .and_then(|v| v.parse::<f32>().ok())
                .unwrap_or(1.0)
                .clamp(0.5, 2.0);
            Some(ClickAction::Sound {
                sound,
                volume,
                pitch,
            })
        }
        _ => None,
    }
}

/// Resolved slot rendered for a specific viewer & page.
#[derive(Debug, Clone)]
pub struct ResolvedSlot {
    pub material: String,
    pub skull_owner: Option<String>,
    pub amount: i32,
    pub display_name: Option<String>,
    pub lore: Vec<String>,
    pub glow: bool,
    pub source_item: Option<MenuItemDef>,
}

impl ResolvedSlot {
    fn from_item(item: &MenuItemDef, ctx: &ViewerContext, keep_source: bool) -> Self {
        let (material, head_owner) = normalize_material(&item.material, ctx);
        let skull_owner = item
            .skull_owner
            .as_deref()
            .map(|s| expand_placeholders(s, ctx))
            .or(head_owner);
        let display_name = item
            .display_name
            .as_deref()
            .map(|s| expand_placeholders(s, ctx));
        let lore = item
            .lore
            .iter()
            .map(|l| expand_placeholders(l, ctx))
            .collect();
        Self {
            material,
            skull_owner,
            amount: item.amount.clamp(1, 64),
            display_name,
            lore,
            glow: item.glow,
            source_item: keep_source.then(|| item.clone()),
        }
    }

    /// Resolve click commands for `click` (checking click requirements and falling back to deny actions).
    pub fn actions_for_click<F>(
        &self,
        click: MenuClickKind,
        ctx: &ViewerContext,
        has_perm: &F,
    ) -> Vec<ClickAction>
    where
        F: Fn(&str) -> bool,
    {
        let Some(item) = &self.source_item else {
            return Vec::new();
        };

        let specific_req = match click {
            MenuClickKind::Left | MenuClickKind::ShiftLeft => item.left_click_requirement.as_ref(),
            MenuClickKind::Right | MenuClickKind::ShiftRight => {
                item.right_click_requirement.as_ref()
            }
            MenuClickKind::Other => None,
        };

        if let Some(req) = specific_req.or(item.click_requirement.as_ref()) {
            if !eval_requirement_set(req, ctx, has_perm) {
                return req
                    .deny_commands
                    .iter()
                    .filter_map(|c| parse_action(c, ctx))
                    .collect();
            }
        }

        let cmds: &[String] = match click {
            MenuClickKind::ShiftLeft if !item.shift_left_click_commands.is_empty() => {
                &item.shift_left_click_commands
            }
            MenuClickKind::ShiftRight if !item.shift_right_click_commands.is_empty() => {
                &item.shift_right_click_commands
            }
            MenuClickKind::Left | MenuClickKind::ShiftLeft
                if !item.left_click_commands.is_empty() =>
            {
                &item.left_click_commands
            }
            MenuClickKind::Right | MenuClickKind::ShiftRight
                if !item.right_click_commands.is_empty() =>
            {
                &item.right_click_commands
            }
            _ => &item.click_commands,
        };

        cmds.iter().filter_map(|c| parse_action(c, ctx)).collect()
    }
}

/// Fully resolved chest menu page ready to send via `gui::open`.
#[derive(Debug, Clone)]
pub struct ResolvedMenu {
    pub title: String,
    pub rows: u8,
    pub page: usize,
    pub pages: usize,
    pub slots: BTreeMap<u8, ResolvedSlot>,
}

/// Resolve a `MenuDef` for `viewer` at `requested_page`, honoring priority slots, view requirements,
/// border/fill items, and pagination.
pub fn resolve_menu_page<F>(
    menu: &MenuDef,
    viewer: &ViewerContext,
    requested_page: usize,
    has_perm: &F,
) -> ResolvedMenu
where
    F: Fn(&str) -> bool,
{
    let rows = menu.resolved_rows();
    let slot_count = rows * 9;
    let pages = menu.total_pages();
    let page = requested_page.clamp(1, pages);

    let mut ctx = viewer.clone();
    ctx.page = page;
    ctx.pages = pages;

    let mut slots: BTreeMap<u8, ResolvedSlot> = BTreeMap::new();

    if let Some(fill) = &menu.fill_item {
        let rendered = ResolvedSlot::from_item(fill, &ctx, false);
        for s in 0..slot_count {
            slots.insert(s, rendered.clone());
        }
    }

    if let Some(border) = &menu.border_item {
        let rendered = ResolvedSlot::from_item(border, &ctx, false);
        for s in border_slots(rows) {
            slots.insert(s, rendered.clone());
        }
    }

    // Sort items by ascending priority (lowest priority number wins first, DeluxeMenus convention),
    // then alphabetically by key for determinism.
    let mut ordered: Vec<(&String, &MenuItemDef)> = menu.items.iter().collect();
    ordered.sort_by(|a, b| a.1.priority.cmp(&b.1.priority).then_with(|| a.0.cmp(b.0)));

    let mut claimed: BTreeSet<u8> = BTreeSet::new();
    for (_key, item) in ordered {
        if let Some(item_page) = item.page {
            if item_page != page {
                continue;
            }
        }
        if let Some(req) = &item.view_requirement {
            if !eval_requirement_set(req, &ctx, has_perm) {
                continue;
            }
        }
        let item_slots = parse_slots(item, slot_count);
        if item_slots.is_empty() {
            continue;
        }
        let rendered = ResolvedSlot::from_item(item, &ctx, true);
        for s in item_slots {
            if claimed.insert(s) {
                slots.insert(s, rendered.clone());
            }
        }
    }

    ResolvedMenu {
        title: expand_placeholders(&menu.menu_title, &ctx),
        rows,
        page,
        pages,
        slots,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_and_main_menu_parse() {
        let cfg = MenusConfig::from_yaml(DEFAULT_CONFIG).expect("default config parses");
        assert_eq!(cfg.gui_menus["main"].file, "main.yml");

        let menu = MenuDef::from_yaml(DEFAULT_MAIN_MENU).expect("default main menu parses");
        assert_eq!(menu.resolved_rows(), 3);
        assert_eq!(menu.open_command, vec!["servermenu"]);
        assert!(menu.border_item.is_some());
        assert_eq!(menu.items.len(), 2);
    }

    #[test]
    fn slot_ranges_and_lists_parse_and_clamp() {
        let item = MenuItemDef {
            slot: Some(4),
            slots: vec!["0-2".into(), "7,8".into(), "99".into()],
            ..Default::default()
        };
        assert_eq!(parse_slots(&item, 27), vec![0, 1, 2, 4, 7, 8]);
    }

    #[test]
    fn priority_slots_and_view_requirements_work() {
        let yaml = r#"
menu_title: "Test"
rows: 1
items:
  vip_btn:
    material: diamond
    slot: 4
    priority: 1
    display_name: "VIP"
    view_requirement:
      requirements:
        is_vip:
          type: has permission
          permission: rank.vip
  fallback_btn:
    material: coal
    slot: 4
    priority: 2
    display_name: "Default"
"#;
        let menu = MenuDef::from_yaml(yaml).unwrap();
        let ctx = ViewerContext {
            player: "Alex".into(),
            world: "minecraft:overworld".into(),
            gamemode: "survival".into(),
            online: 5,
            page: 1,
            pages: 1,
        };

        let vip_view = resolve_menu_page(&menu, &ctx, 1, &|p| p == "rank.vip");
        assert_eq!(vip_view.slots[&4].material, "minecraft:diamond");

        let normal_view = resolve_menu_page(&menu, &ctx, 1, &|_| false);
        assert_eq!(normal_view.slots[&4].material, "minecraft:coal");
    }

    #[test]
    fn inverted_permission_world_and_gamemode_requirements() {
        let ctx = ViewerContext {
            player: "Steve".into(),
            world: "minecraft:the_nether".into(),
            gamemode: "creative".into(),
            online: 1,
            page: 1,
            pages: 1,
        };
        let inv_perm = Requirement {
            kind: "!has permission".into(),
            permission: Some("admin.only".into()),
            ..Default::default()
        };
        assert!(eval_requirement(&inv_perm, &ctx, &|_| false));
        assert!(!eval_requirement(&inv_perm, &ctx, &|p| p == "admin.only"));

        let world_req = Requirement {
            kind: "world".into(),
            world: Some("the_nether".into()),
            ..Default::default()
        };
        assert!(eval_requirement(&world_req, &ctx, &|_| false));

        let gm_req = Requirement {
            kind: "gamemode".into(),
            gamemode: Some("creative".into()),
            ..Default::default()
        };
        assert!(eval_requirement(&gm_req, &ctx, &|_| false));
    }

    #[test]
    fn pagination_filters_items_by_page_and_expands_page_placeholders() {
        let yaml = r#"
menu_title: "Shop ({page}/{pages})"
rows: 1
items:
  p1:
    material: apple
    slot: 0
    page: 1
  p2:
    material: golden_apple
    slot: 0
    page: 2
  next:
    material: arrow
    slot: 8
    click_commands:
      - "[next_page]"
"#;
        let menu = MenuDef::from_yaml(yaml).unwrap();
        assert_eq!(menu.total_pages(), 2);
        let ctx = ViewerContext::default();

        let page1 = resolve_menu_page(&menu, &ctx, 1, &|_| true);
        assert_eq!(page1.title, "Shop (1/2)");
        assert_eq!(page1.slots[&0].material, "minecraft:apple");
        assert_eq!(page1.slots[&8].material, "minecraft:arrow");

        let page2 = resolve_menu_page(&menu, &ctx, 2, &|_| true);
        assert_eq!(page2.title, "Shop (2/2)");
        assert_eq!(page2.slots[&0].material, "minecraft:golden_apple");
    }

    #[test]
    fn click_actions_and_deny_actions_resolve_correctly() {
        let ctx = ViewerContext {
            player: "Alex".into(),
            world: "minecraft:overworld".into(),
            gamemode: "survival".into(),
            online: 3,
            page: 1,
            pages: 2,
        };
        assert_eq!(
            parse_action("[player] /spawn", &ctx),
            Some(ClickAction::PlayerCommand("spawn".into()))
        );
        assert_eq!(
            parse_action("[console] give {player} diamond 1", &ctx),
            Some(ClickAction::ConsoleCommand("give Alex diamond 1".into()))
        );
        assert_eq!(
            parse_action("[open] kits 2", &ctx),
            Some(ClickAction::OpenMenu {
                name: "kits".into(),
                page: 2
            })
        );
        assert_eq!(
            parse_action("[sound] minecraft:ui.button.click 0.8 1.5", &ctx),
            Some(ClickAction::Sound {
                sound: "minecraft:ui.button.click".into(),
                volume: 0.8,
                pitch: 1.5,
            })
        );
        assert_eq!(parse_action("[close]", &ctx), Some(ClickAction::Close));
        assert_eq!(parse_action("[refresh]", &ctx), Some(ClickAction::Refresh));
        assert_eq!(parse_action("[next_page]", &ctx), Some(ClickAction::NextPage));
        assert_eq!(parse_action("[prev_page]", &ctx), Some(ClickAction::PrevPage));

        let item = MenuItemDef {
            material: "diamond".into(),
            click_requirement: Some(RequirementSet {
                requirements: BTreeMap::from([(
                    "perm".into(),
                    Requirement {
                        kind: "has permission".into(),
                        permission: Some("kits.vip".into()),
                        ..Default::default()
                    },
                )]),
                deny_commands: vec!["[message] Denied!".into()],
            }),
            left_click_commands: vec!["[close]".into()],
            ..Default::default()
        };
        let slot = ResolvedSlot::from_item(&item, &ctx, true);
        assert_eq!(
            slot.actions_for_click(MenuClickKind::Left, &ctx, &|_| false),
            vec![ClickAction::Message("Denied!".into())]
        );
        assert_eq!(
            slot.actions_for_click(MenuClickKind::Left, &ctx, &|p| p == "kits.vip"),
            vec![ClickAction::Close]
        );
    }

    #[test]
    fn head_material_syntax_extracts_skull_owner() {
        let ctx = ViewerContext {
            player: "Steve".into(),
            ..Default::default()
        };
        let (mat, owner) = normalize_material("head-{player}", &ctx);
        assert_eq!(mat, "minecraft:player_head");
        assert_eq!(owner.as_deref(), Some("Steve"));
    }
}
