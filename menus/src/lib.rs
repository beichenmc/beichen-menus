#![forbid(unsafe_code)]
//! `menus` — Independent Rust/WASM YAML chest GUI menu plugin for BeichenMC.
//!
//! Uses `beichenmc:gui-context@0.1.0` for collision-free overlapping GUI identity and dynamically
//! mutes `GuiClick` / `MenuClose` listeners when 0 menus are open.

use std::collections::{BTreeMap, HashMap};
use std::sync::LazyLock;

use beichen_plugin_bindings::Guest;
use beichen_plugin_bindings::bindings;
use beichen_plugin_bindings::bindings::beichenmc::plugin::commands::{CommandSender, SenderKind};
use beichen_plugin_bindings::bindings::beichenmc::plugin::events::{
    self, Event, EventKind, GuiClickResult, GuiKind,
};
use beichen_plugin_bindings::bindings::beichenmc::plugin::types::{ChatTarget, GuiItem, Priority};
use beichen_plugin_bindings::bindings::beichenmc::plugin::{
    gui, inventory, log, player, server, storage,
};
use beichen_plugin_bindings::bindings::gui_context;
use menus_core::{
    ClickAction, DEFAULT_CONFIG, DEFAULT_MAIN_MENU, MenuClickKind, MenuDef, MenusConfig,
    ResolvedMenu, ViewerContext, eval_requirement_set, parse_action, resolve_menu_page,
};
use parking_lot::Mutex;

const CONFIG_FILE: &str = "config.yml";
const MAIN_MENU_FILE: &str = "menus/main.yml";
const PREFIX: &str = "<gold>[Menus]</gold> <gray>";

struct OpenSession {
    player_uuid: String,
    menu_name: String,
    resolved: ResolvedMenu,
}

struct Runtime {
    menus: BTreeMap<String, MenuDef>,
    open_commands: HashMap<String, String>,
    /// Keyed by opaque `gui_context` instance ID so overlapping GUIs never collide.
    sessions: HashMap<u64, OpenSession>,
}

impl Runtime {
    fn new() -> Self {
        Self {
            menus: BTreeMap::new(),
            open_commands: HashMap::new(),
            sessions: HashMap::new(),
        }
    }

    fn sync_listener_gates(&self) {
        let any_open = !self.sessions.is_empty();
        events::set_listening(EventKind::GuiClick, any_open);
        events::set_listening(EventKind::MenuClose, any_open);
        events::set_listening(
            EventKind::PlayerCommandPreprocess,
            !self.open_commands.is_empty(),
        );
    }

    fn load_all(&mut self) {
        self.menus.clear();
        self.open_commands.clear();

        let cfg = match storage::read_config(CONFIG_FILE) {
            Some(raw) => match MenusConfig::from_yaml(&raw) {
                Ok(c) => c,
                Err(err) => {
                    log::log(
                        log::Level::Warn,
                        &format!("failed to parse {CONFIG_FILE}: {err}; using defaults"),
                    );
                    MenusConfig::builtin_default()
                }
            },
            None => {
                let _ = storage::write_file(CONFIG_FILE, DEFAULT_CONFIG.as_bytes());
                let _ = storage::write_file(MAIN_MENU_FILE, DEFAULT_MAIN_MENU.as_bytes());
                MenusConfig::builtin_default()
            }
        };

        // Load configured menu files first
        for (name, file_ref) in &cfg.gui_menus {
            let path = if file_ref.file.contains('/') {
                file_ref.file.clone()
            } else {
                format!("menus/{}", file_ref.file)
            };
            if let Some(raw) = storage::read_config(&path) {
                match MenuDef::from_yaml(&raw) {
                    Ok(def) => {
                        self.register_menu(name.to_ascii_lowercase(), def);
                    }
                    Err(err) => {
                        log::log(
                            log::Level::Warn,
                            &format!("failed to parse menu '{name}' ({path}): {err}"),
                        );
                    }
                }
            }
        }

        // Also auto-discover any extra `menus/*.yml` files not explicitly listed in config.yml
        for file_name in storage::list_files("menus") {
            let Some(stem) = file_name
                .strip_suffix(".yml")
                .or_else(|| file_name.strip_suffix(".yaml"))
            else {
                continue;
            };
            let key = stem.to_ascii_lowercase();
            if self.menus.contains_key(&key) {
                continue;
            }
            let path = format!("menus/{file_name}");
            if let Some(raw) = storage::read_config(&path) {
                if let Ok(def) = MenuDef::from_yaml(&raw) {
                    self.register_menu(key, def);
                }
            }
        }

        // Ensure at least the built-in example menu exists if disk had nothing
        if self.menus.is_empty() {
            if let Ok(def) = MenuDef::from_yaml(DEFAULT_MAIN_MENU) {
                self.register_menu("main".to_string(), def);
            }
        }

        self.sync_listener_gates();
    }

    fn register_menu(&mut self, name: String, def: MenuDef) {
        for cmd in &def.open_command {
            let clean = cmd.trim().trim_start_matches('/').to_ascii_lowercase();
            if !clean.is_empty() {
                self.open_commands.insert(clean, name.clone());
            }
        }
        self.menus.insert(name, def);
    }
}

static STATE: LazyLock<Mutex<Runtime>> = LazyLock::new(|| Mutex::new(Runtime::new()));

fn format_text(input: &str) -> String {
    if input.contains('<') && input.contains('>') {
        beichen_plugin_fmt::minimessage_to_json(input)
    } else if input.contains('&') || input.contains('§') {
        beichen_plugin_fmt::legacy_to_json(input)
    } else {
        beichen_plugin_fmt::minimessage_to_json(input)
    }
}

fn send_mm(target: &ChatTarget, mm: &str) {
    server::send_chat(target, &format_text(mm));
}

fn sender_target(sender: &CommandSender) -> ChatTarget {
    match sender.kind {
        SenderKind::Console => ChatTarget::Console,
        SenderKind::Player => sender
            .player
            .clone()
            .map(ChatTarget::Player)
            .unwrap_or(ChatTarget::Console),
    }
}

fn sender_has_perm(sender: &CommandSender, node: &str) -> bool {
    match sender.kind {
        SenderKind::Console => true,
        SenderKind::Player => sender
            .player
            .as_deref()
            .is_some_and(|uid| player::has_permission(uid, node)),
    }
}

fn build_viewer_context(player_uuid: &str) -> Option<ViewerContext> {
    let info = server::get_player_info(player_uuid)?;
    let online = server::online_players().len();
    Some(ViewerContext {
        player: info.name,
        world: info.world,
        gamemode: info.game_mode,
        online,
        page: 1,
        pages: 1,
    })
}

fn build_gui_items(resolved: &ResolvedMenu) -> Vec<GuiItem> {
    let mut items = Vec::with_capacity(resolved.slots.len());
    for (&slot, spec) in &resolved.slots {
        let Some(mut stack) = inventory::make_item(&spec.material, spec.amount) else {
            continue;
        };
        if let Some(name) = &spec.display_name {
            stack = inventory::set_item_name(&stack, &format_text(name));
        }
        if !spec.lore.is_empty() {
            let lore_json: Vec<String> = spec.lore.iter().map(|l| format_text(l)).collect();
            stack = inventory::set_item_lore(&stack, &lore_json);
        }
        if let Some(owner) = &spec.skull_owner {
            stack = inventory::set_item_skull_owner(&stack, owner);
        }
        if spec.glow {
            stack = inventory::set_item_pdc(&stack, "beichen_menus:glow", "true");
        }
        items.push(GuiItem {
            slot: i32::from(slot),
            stack,
        });
    }
    items
}

fn open_menu_for(player_uuid: &str, menu_name: &str, page: usize, check_open_req: bool) -> bool {
    let key = menu_name.to_ascii_lowercase();
    let menu_def = {
        let rt = STATE.lock();
        rt.menus.get(&key).cloned()
    };
    let Some(def) = menu_def else {
        return false;
    };
    let Some(ctx) = build_viewer_context(player_uuid) else {
        return false;
    };

    if check_open_req {
        if let Some(req) = &def.open_requirement {
            if !eval_requirement_set(req, &ctx, &|p| player::has_permission(player_uuid, p)) {
                let deny_actions: Vec<ClickAction> = req
                    .deny_commands
                    .iter()
                    .filter_map(|c| parse_action(c, &ctx))
                    .collect();
                execute_actions(player_uuid, &key, 1, 1, deny_actions);
                return true;
            }
        }
    }

    let resolved = resolve_menu_page(&def, &ctx, page, &|p| player::has_permission(player_uuid, p));
    let items = build_gui_items(&resolved);
    let title_json = format_text(&resolved.title);
    gui::open(player_uuid, &title_json, i32::from(resolved.rows), &items);

    if let Some(inst) = gui_context::current_instance(player_uuid) {
        let mut rt = STATE.lock();
        // Remove any prior session owned by this player before inserting the new instance.
        rt.sessions.retain(|_, s| s.player_uuid != player_uuid);
        rt.sessions.insert(
            inst,
            OpenSession {
                player_uuid: player_uuid.to_string(),
                menu_name: key,
                resolved,
            },
        );
        rt.sync_listener_gates();
    }
    true
}

fn execute_actions(
    player_uuid: &str,
    menu_name: &str,
    current_page: usize,
    total_pages: usize,
    actions: Vec<ClickAction>,
) {
    for action in actions {
        match action {
            ClickAction::PlayerCommand(cmd) => {
                let _ = player::perform_command(player_uuid, &cmd);
            }
            ClickAction::ConsoleCommand(cmd) => {
                server::run_command_as_console(&cmd);
            }
            ClickAction::Message(msg) => {
                send_mm(&ChatTarget::Player(player_uuid.to_string()), &msg);
            }
            ClickAction::OpenMenu { name, page } => {
                let _ = open_menu_for(player_uuid, &name, page, true);
            }
            ClickAction::Close => {
                gui::close(player_uuid);
            }
            ClickAction::Sound {
                sound,
                volume,
                pitch,
            } => {
                server::play_sound(
                    &ChatTarget::Player(player_uuid.to_string()),
                    &sound,
                    volume,
                    pitch,
                );
            }
            ClickAction::Refresh => {
                let _ = open_menu_for(player_uuid, menu_name, current_page, false);
            }
            ClickAction::NextPage => {
                let next = (current_page + 1).min(total_pages.max(1));
                let _ = open_menu_for(player_uuid, menu_name, next, false);
            }
            ClickAction::PrevPage => {
                let prev = current_page.saturating_sub(1).max(1);
                let _ = open_menu_for(player_uuid, menu_name, prev, false);
            }
        }
    }
}

/// Map Minecraft container click `input` (0=PICKUP, 1=QUICK_MOVE/shift) and `button` (0=left, 1=right).
fn classify_click(button: i32, input: i32) -> MenuClickKind {
    let shift = input == 1;
    match (button, shift) {
        (0, true) => MenuClickKind::ShiftLeft,
        (1, true) => MenuClickKind::ShiftRight,
        (0, false) => MenuClickKind::Left,
        (1, false) => MenuClickKind::Right,
        _ => MenuClickKind::Other,
    }
}

struct MenusPlugin;

impl Guest for MenusPlugin {
    fn on_enable() {
        events::register(EventKind::GuiClick, Priority::Normal, false);
        events::register(EventKind::MenuClose, Priority::Monitor, false);
        events::register(EventKind::PlayerQuit, Priority::Monitor, false);
        events::register(EventKind::PlayerCommandPreprocess, Priority::High, true);

        let mut rt = STATE.lock();
        rt.load_all();
        log::log(
            log::Level::Info,
            &format!("beichen-menus enabled ({} menu(s) loaded)", rt.menus.len()),
        );
    }

    fn on_disable() {
        let players: Vec<String> = {
            let mut rt = STATE.lock();
            let list = rt
                .sessions
                .drain()
                .map(|(_, s)| s.player_uuid)
                .collect();
            rt.sync_listener_gates();
            list
        };
        for uid in players {
            gui::close(&uid);
        }
    }

    fn on_event(_handler_id: u32, mut event: Event) -> Event {
        match &mut event {
            Event::GuiClick(ev) => {
                if ev.kind != GuiKind::Simple {
                    return event;
                }
                let Some(inst) = gui_context::event_instance() else {
                    return event;
                };
                let click_plan = {
                    let rt = STATE.lock();
                    rt.sessions.get(&inst).and_then(|sess| {
                        let slot_idx = u8::try_from(ev.slot).ok()?;
                        let resolved_slot = sess.resolved.slots.get(&slot_idx)?.clone();
                        Some((
                            sess.player_uuid.clone(),
                            sess.menu_name.clone(),
                            sess.resolved.page,
                            sess.resolved.pages,
                            resolved_slot,
                        ))
                    })
                };
                let Some((uid, menu_name, page, pages, resolved_slot)) = click_plan else {
                    return event;
                };
                ev.result = GuiClickResult::Cancel;

                if let Some(mut ctx) = build_viewer_context(&uid) {
                    ctx.page = page;
                    ctx.pages = pages;
                    let click_kind = classify_click(ev.button, ev.input);
                    let actions = resolved_slot.actions_for_click(click_kind, &ctx, &|p| {
                        player::has_permission(&uid, p)
                    });
                    execute_actions(&uid, &menu_name, page, pages, actions);
                }
            }
            Event::MenuClose(ev) => {
                let mut rt = STATE.lock();
                if let Some(inst) = gui_context::event_instance() {
                    rt.sessions.remove(&inst);
                } else {
                    rt.sessions.retain(|_, s| s.player_uuid != ev.player);
                }
                rt.sync_listener_gates();
            }
            Event::PlayerQuit(ev) => {
                let mut rt = STATE.lock();
                rt.sessions.retain(|_, s| s.player_uuid != ev.player);
                rt.sync_listener_gates();
            }
            Event::PlayerCommandPreprocess(ev) => {
                if ev.cancelled {
                    return event;
                }
                let cmd = ev.name.trim_start_matches('/').to_ascii_lowercase();
                let menu_name = {
                    let rt = STATE.lock();
                    rt.open_commands.get(&cmd).cloned()
                };
                if let (Some(uid), Some(name)) = (ev.player.as_deref(), menu_name) {
                    ev.cancelled = true;
                    let _ = open_menu_for(uid, &name, 1, true);
                }
            }
            _ => {}
        }
        event
    }

    fn on_command(sender: CommandSender, label: String, args: Vec<String>) -> bool {
        let cmd = label.to_ascii_lowercase();
        let target = sender_target(&sender);

        if matches!(cmd.as_str(), "gui" | "menu") {
            let menu_name = match args.first() {
                Some(name) => name.as_str(),
                None => {
                    let has_main = STATE.lock().menus.contains_key("main");
                    if has_main && sender.kind == SenderKind::Player {
                        "main"
                    } else {
                        send_mm(
                            &target,
                            &format!("{PREFIX}Usage: <white>/{cmd} <name> [player]</white>"),
                        );
                        return true;
                    }
                }
            };
            return handle_open_command(&sender, menu_name, args.get(1).map(String::as_str));
        }

        if !matches!(cmd.as_str(), "menus" | "dm" | "deluxemenus") {
            return false;
        }

        let sub = args
            .first()
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();
        match sub.as_str() {
            "open" => {
                let Some(menu_name) = args.get(1) else {
                    send_mm(
                        &target,
                        &format!("{PREFIX}Usage: <white>/{cmd} open <menu> [player]</white>"),
                    );
                    return true;
                };
                handle_open_command(&sender, menu_name, args.get(2).map(String::as_str))
            }
            "list" => {
                if !sender_has_perm(&sender, "menus.list") && !sender_has_perm(&sender, "menus.admin")
                {
                    send_mm(&target, &format!("{PREFIX}<red>No permission.</red>"));
                    return true;
                }
                let rt = STATE.lock();
                let names: Vec<&str> = rt.menus.keys().map(String::as_str).collect();
                send_mm(
                    &target,
                    &format!(
                        "{PREFIX}Loaded menus (<white>{}</white>): <yellow>{}</yellow>",
                        names.len(),
                        names.join(", ")
                    ),
                );
                true
            }
            "reload" => {
                if !sender_has_perm(&sender, "menus.reload")
                    && !sender_has_perm(&sender, "menus.admin")
                {
                    send_mm(&target, &format!("{PREFIX}<red>No permission.</red>"));
                    return true;
                }
                let mut rt = STATE.lock();
                rt.load_all();
                send_mm(
                    &target,
                    &format!(
                        "{PREFIX}<green>Reloaded {} menu(s).</green>",
                        rt.menus.len()
                    ),
                );
                true
            }
            _ => {
                send_mm(
                    &target,
                    &format!("{PREFIX}Usage: <white>/{cmd} <open|list|reload></white>"),
                );
                true
            }
        }
    }

    fn on_tab_complete(_sender: CommandSender, label: String, args: Vec<String>) -> Vec<String> {
        let pfx = args
            .last()
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();
        let cmd = label.to_ascii_lowercase();
        let rt = STATE.lock();

        if matches!(cmd.as_str(), "gui" | "menu") {
            if args.len() <= 1 {
                return rt
                    .menus
                    .keys()
                    .filter(|m| m.starts_with(&pfx))
                    .cloned()
                    .collect();
            } else if args.len() == 2 {
                return server::online_players()
                    .into_iter()
                    .map(|p| p.name)
                    .filter(|n| n.to_ascii_lowercase().starts_with(&pfx))
                    .collect();
            }
            return Vec::new();
        }

        if matches!(cmd.as_str(), "menus" | "dm" | "deluxemenus") {
            if args.len() <= 1 {
                return ["open", "list", "reload"]
                    .into_iter()
                    .filter(|s| s.starts_with(&pfx))
                    .map(str::to_string)
                    .collect();
            }
            if args[0].eq_ignore_ascii_case("open") {
                if args.len() == 2 {
                    return rt
                        .menus
                        .keys()
                        .filter(|m| m.starts_with(&pfx))
                        .cloned()
                        .collect();
                } else if args.len() == 3 {
                    return server::online_players()
                        .into_iter()
                        .map(|p| p.name)
                        .filter(|n| n.to_ascii_lowercase().starts_with(&pfx))
                        .collect();
                }
            }
        }
        Vec::new()
    }

    fn on_task(_task_id: u32) {}
}

fn handle_open_command(
    sender: &CommandSender,
    menu_name: &str,
    target_player: Option<&str>,
) -> bool {
    let reply = sender_target(sender);
    let (target_uuid, check_open_requirements) = if let Some(other) = target_player {
        let Some(info) = server::get_player_info(other) else {
            send_mm(&reply, &format!("{PREFIX}<red>Player not found: {other}</red>"));
            return true;
        };
        let is_self = sender.player.as_deref() == Some(info.uuid.as_str());
        if is_self {
            if !sender_has_perm(sender, "menus.open") {
                send_mm(&reply, &format!("{PREFIX}<red>No permission.</red>"));
                return true;
            }
        } else if !sender_has_perm(sender, "menus.open.others")
            && !sender_has_perm(sender, "menus.admin")
        {
            send_mm(&reply, &format!("{PREFIX}<red>No permission to open menus for others.</red>"));
            return true;
        }
        (info.uuid, is_self)
    } else {
        if !sender_has_perm(sender, "menus.open") {
            send_mm(&reply, &format!("{PREFIX}<red>No permission.</red>"));
            return true;
        }
        let Some(uid) = sender.player.clone() else {
            send_mm(&reply, &format!("{PREFIX}<red>Specify a target player from console.</red>"));
            return true;
        };
        (uid, true)
    };

    if !open_menu_for(&target_uuid, menu_name, 1, check_open_requirements) {
        send_mm(
            &reply,
            &format!("{PREFIX}<red>Unknown menu:</red> <white>{menu_name}</white>"),
        );
    }
    true
}

bindings::export!(MenusPlugin with_types_in bindings);
