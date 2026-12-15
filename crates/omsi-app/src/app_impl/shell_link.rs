//! The game's side of the screens drawn with the launcher's toolkit (`shell`): what the
//! pause menu shows of the game, and what its clicks do.

use super::*;
use crate::game_lists::ListKind;
use crate::shell::Action;

fn pause_kind(
    kind: Option<&ListKind>,
    original: crate::ui::MenuKind,
    remote_admin: bool,
) -> crate::ui::MenuKind {
    match kind {
        kind if crate::game_lists::bus_preview::is_vehicle_list(kind) => {
            crate::ui::MenuKind::Vehicles
        }
        Some(ListKind::AdminClassic) => crate::ui::MenuKind::Sections,
        Some(ListKind::Admin) if !remote_admin => crate::ui::MenuKind::Sections,
        _ => original,
    }
}

fn pause_ui_kind(kind: ui::MenuKind) -> omsi_pause_ui::MenuKind {
    match kind {
        ui::MenuKind::Game => omsi_pause_ui::MenuKind::Game,
        ui::MenuKind::Options => omsi_pause_ui::MenuKind::Options,
        ui::MenuKind::Sections => omsi_pause_ui::MenuKind::Sections,
        ui::MenuKind::Lines => omsi_pause_ui::MenuKind::Lines,
        ui::MenuKind::Tours => omsi_pause_ui::MenuKind::Tours,
        ui::MenuKind::Vehicles => omsi_pause_ui::MenuKind::Vehicles,
        ui::MenuKind::List => omsi_pause_ui::MenuKind::List,
    }
}

fn pause_ui_category(
    category: crate::shell::pause::navigation::Category,
) -> omsi_pause_ui::pause::navigation::Category {
    use crate::shell::pause::navigation::Category as AppCategory;
    use omsi_pause_ui::pause::navigation::Category as UiCategory;
    match category {
        AppCategory::Home => UiCategory::Home,
        AppCategory::Driving => UiCategory::Driving,
        AppCategory::World => UiCategory::World,
        AppCategory::Saves => UiCategory::Saves,
        AppCategory::Capture => UiCategory::Capture,
        AppCategory::Settings => UiCategory::Settings,
        AppCategory::Online => UiCategory::Online,
        AppCategory::Plugins => UiCategory::Plugins,
    }
}

fn app_pause_category(
    category: omsi_pause_ui::pause::navigation::Category,
) -> crate::shell::pause::navigation::Category {
    use crate::shell::pause::navigation::Category as AppCategory;
    use omsi_pause_ui::pause::navigation::Category as UiCategory;
    match category {
        UiCategory::Home => AppCategory::Home,
        UiCategory::Driving => AppCategory::Driving,
        UiCategory::World => AppCategory::World,
        UiCategory::Saves => AppCategory::Saves,
        UiCategory::Capture => AppCategory::Capture,
        UiCategory::Settings => AppCategory::Settings,
        UiCategory::Online => AppCategory::Online,
        UiCategory::Plugins => AppCategory::Plugins,
    }
}

fn pause_action(action: omsi_pause_ui::Action) -> crate::shell::Action {
    use crate::shell::Action as AppAction;
    use omsi_pause_ui::Action as UiAction;
    match action {
        UiAction::Choose(i) => AppAction::Choose(i),
        UiAction::BusSelect(i) => AppAction::BusSelect(i),
        UiAction::PauseCategory(category) => AppAction::PauseCategory(app_pause_category(category)),
        UiAction::QuickActions(edit) => AppAction::QuickActions(match edit {
            omsi_pause_ui::pause::quick_actions::Edit::Toggle(id) => {
                crate::shell::pause::quick_actions::Edit::Toggle(id)
            }
            omsi_pause_ui::pause::quick_actions::Edit::Move(id, down) => {
                crate::shell::pause::quick_actions::Edit::Move(id, down)
            }
            omsi_pause_ui::pause::quick_actions::Edit::Reset => {
                crate::shell::pause::quick_actions::Edit::Reset
            }
        }),
        UiAction::OnlineAction(tab, action) => AppAction::OnlineAction(tab, action),
        UiAction::Rail(i) => AppAction::Rail(i),
        UiAction::Control(i, value) => AppAction::Control(i, value),
        UiAction::Date(date) => AppAction::Date(date),
        UiAction::Side(i) => AppAction::Side(i),
        UiAction::Pane(i) => AppAction::Pane(i),
        UiAction::Dropdown(i) => AppAction::Dropdown(i),
        UiAction::CloseDropdown => AppAction::CloseDropdown,
        UiAction::GraphicsPopup(choice) => AppAction::GraphicsPopup(choice),
    }
}

fn pause_ui_preview_view(
    view: crate::launcher::showroom::PreviewView,
) -> omsi_pause_ui::PreviewView {
    match view {
        crate::launcher::showroom::PreviewView::Outside => omsi_pause_ui::PreviewView::Outside,
        crate::launcher::showroom::PreviewView::Passenger => omsi_pause_ui::PreviewView::Passenger,
        crate::launcher::showroom::PreviewView::Driver => omsi_pause_ui::PreviewView::Driver,
    }
}

fn app_preview_view(view: omsi_pause_ui::PreviewView) -> crate::launcher::showroom::PreviewView {
    match view {
        omsi_pause_ui::PreviewView::Outside => crate::launcher::showroom::PreviewView::Outside,
        omsi_pause_ui::PreviewView::Passenger => crate::launcher::showroom::PreviewView::Passenger,
        omsi_pause_ui::PreviewView::Driver => crate::launcher::showroom::PreviewView::Driver,
    }
}

impl App {
    /// The screens of the launcher's toolkit take the mouse: the pause menu is open (not in
    /// a headset, whose menu is a card in the scene), or the photo mode is on.
    pub(crate) fn shell_takes_mouse(&self) -> bool {
        self.has_process_permission_prompt()
            || (!self.vr_active() && self.menus.game_menu.is_some())
            || self.photo.is_some()
    }

    /// The pause menu drawn with the launcher's toolkit, over the picture (nothing when it is
    /// closed or a headset shows its own).
    pub(crate) fn frame_shell(&mut self, dt: f32) {
        if self.frame_process_permission(dt) {
            return;
        }
        if self.shell.pause_category == crate::shell::pause::navigation::Category::Online {
            if matches!(
                self.menus.list_kind,
                Some(ListKind::PlayerList | ListKind::BanList)
            ) {
                if matches!(self.menus.list_kind, Some(ListKind::BanList)) {
                    self.shell.pause_online.tab = 2;
                }
                self.close_list();
            }
        }
        let Some(s) = self.gfx.surface.as_ref() else {
            self.shell.clear();
            return;
        };
        // (the photo mode draws its own panel, `photo::panel`)
        if self.photo.is_some() {
            return;
        }
        // the developer tools, while the pause menu is closed
        if self.devtools.is_some() && self.menus.game_menu.is_none() {
            self.frame_devtools(dt);
            return;
        }
        if !self.shell_takes_mouse() {
            if self.shell.showing() {
                self.shell.clear();
            }
            return;
        }
        let (w, h) = (s.config.width as f32, s.config.height as f32);
        let dpi = self
            .window
            .as_ref()
            .map(|w| w.scale_factor() as f32)
            .unwrap_or(1.0);
        let scale = dpi
            * ui::size_factor(
                h,
                dpi,
                self.settings.ui_scale,
                self.settings.ui_scale_window,
            );
        self.fix_pause_focus();
        if self.menus.chooser.is_some()
            && crate::game_lists::bus_preview::is_vehicle_list(self.menus.list_kind.as_ref())
            && self
                .renderer
                .as_ref()
                .is_some_and(|r| r.device.adapter_info().backend != wgpu::Backend::Gl)
        {
            let kind = self.menus.list_kind.as_ref().unwrap();
            let index = self.menus.chooser.unwrap();
            let row = self
                .menus
                .admin_list
                .as_ref()
                .and_then(|rows| rows.get(index));
            if self.shell.bus_preview.selection_changed(kind, index, row) {
                let (look, title, meta) = crate::game_lists::bus_preview::selection(self);
                self.shell.bus_preview.select(look, title, meta);
            }
            self.shell.bus_preview.update(
                crate::launcher::showroom_options(&self.settings),
                self.renderer.as_ref().and_then(|r| r.adapter()),
            );
            if let Some(renderer) = self.renderer.as_ref() {
                self.shell.upload_bus_preview(renderer);
            }
        } else if self.shell.bus_preview.active {
            self.shell.clear_bus_preview();
        }
        let rail = self.game_menu_items();
        let tabs = match self.menus.list_kind.as_ref() {
            Some(k) if self.menus.chooser.is_some() => {
                crate::game_lists::page_titles(self, k).map(|(titles, selected)| {
                    (
                        titles
                            .into_iter()
                            .map(|title| omsi_ui::tr(&title).into_owned())
                            .collect(),
                        selected,
                    )
                })
            }
            _ => None,
        };
        let chooser_list = self
            .menus
            .admin_list
            .as_ref()
            .unwrap_or(&self.menus.vehicle_list);
        let (kind, head, preview) = crate::game_lists::menu_extras(
            self.menus.list_kind.as_ref(),
            self.menus.admin_list.as_deref(),
            self.menus.chooser,
            crate::duty_book::timetable(self),
            self.clock.time,
        );
        let remote_admin = crate::admin_panel::remote(self);
        let kind = pause_kind(self.menus.list_kind.as_ref(), kind, remote_admin);
        let badge = match self.menus.list_kind.as_ref() {
            Some(ListKind::PlayerList) => Some(crate::player_list::count(self)),
            Some(ListKind::AdminPlayers) if remote_admin => Some(self.net.admin_panel.total),
            _ => None,
        };
        let preview = preview.map(|p| omsi_pause_ui::Preview {
            title: p.title,
            meta: p.meta,
            rows: p.rows,
            chosen: p.chosen,
            button: p.button,
            time: p.time,
        });
        let list = self.menus.chooser.map(|sel| omsi_pause_ui::ListView {
            kind: pause_ui_kind(kind),
            head,
            badge,
            tabs: tabs.clone(),
            items: chooser_list
                .iter()
                .map(|(name, action)| (action.as_str(), name.as_str()))
                .collect(),
            sel,
            preview: preview.as_ref(),
            pane_first: self
                .menus
                .pane_scroll
                .filter(|p| Some(p.0) == self.menus.chooser)
                .map(|p| p.1),
            dropdown: self
                .menus
                .dropdown
                .as_ref()
                .map(|d| omsi_pause_ui::DropdownView {
                    row: d.row,
                    items: d.items.iter().map(|x| x.0.as_str()).collect(),
                    sel: d.sel,
                    top: d.top,
                    current: d.current,
                }),
            key: format!("{:?}", self.menus.list_kind)
                .chars()
                .filter(|c| c.is_alphanumeric())
                .collect(),
        });
        let selectable: Vec<_> = list
            .as_ref()
            .into_iter()
            .flat_map(|list| list.items.iter().map(|row| row.0))
            .filter(|id| crate::game_lists::bus_preview::selectable(id))
            .collect();
        let disabled = self.menu_disabled_ids();
        let view = omsi_pause_ui::PauseView {
            paused: self.paused,
            quick_actions: &self.settings.pause_quick_actions,
            rail: &rail,
            rail_sel: self.menus.game_menu,
            disabled: &disabled,
            list,
            kbd: self.menus.menu_kbd,
            keys: !crate::platform::touch_controls(),
            summary: {
                let summary = self.pause_summary();
                omsi_pause_ui::Summary {
                    bus: summary.bus,
                    driver: summary.driver,
                }
            },
            online: crate::shell::pause::online_ui::from_app(self),
            graphics_popup: self.menus.graphics_popup,
            version: env!("CARGO_PKG_VERSION"),
            catalog: &crate::app_impl::GAME_MENU,
            selectable: &selectable,
            graphics_popup: self.menus.graphics_popup,
        };
        crate::themes::sync(&self.settings.ui_theme_pack, self.settings.is_light_theme());
        self.shell.begin(w, h, scale, dt);
        let search_focused = crate::shell::pause::search::focused(&self.shell);
        let mut pause_state = omsi_pause_ui::State {
            pause_category: pause_ui_category(self.shell.pause_category),
            settings_search: std::mem::take(&mut self.shell.settings_search),
            settings_sections: std::mem::take(&mut self.shell.settings_sections),
            pause_online: std::mem::take(&mut self.shell.pause_online),
            quick_edit: self.shell.quick_edit,
            pause_hidden: self.shell.pause_hidden,
            quick_focus: self.shell.quick_focus,
            last_sel: self.shell.last_sel,
            dd_anchor: self.shell.dd_anchor,
        };
        let mut bus_preview = omsi_pause_ui::BusPreview {
            busy: self.shell.bus_preview.busy,
            error: self.shell.bus_preview.error.clone(),
            title: self.shell.bus_preview.title.clone(),
            meta: self.shell.bus_preview.meta.clone(),
            views: self.shell.bus_preview.views.clone(),
            view: pause_ui_preview_view(self.shell.bus_preview.view),
            texture: self.shell.bus_preview.texture,
            ready: self.shell.bus_preview.ready,
            drag: self.shell.bus_preview.drag,
            orbit: self.shell.bus_preview.orbit,
            zoom: self.shell.bus_preview.zoom,
        };
        let mut context = omsi_pause_ui::Context::new(
            &mut self.shell.ui,
            &mut pause_state,
            &mut bus_preview,
            self.shell.logo_tex,
            self.shell.logo_title.clone(),
            self.shell.logo_wide,
        );
        let (left, _, right, _) = crate::platform::safe_insets();
        let scale = scale.max(0.25);
        context.safe_insets = (left / scale, right / scale);
        omsi_pause_ui::pause::draw(&mut context, &view);
        let actions = std::mem::take(&mut context.actions);
        self.shell
            .actions
            .extend(actions.into_iter().map(pause_action));
        drop(context);
        self.shell.settings_search = pause_state.settings_search;
        self.shell.settings_sections = pause_state.settings_sections;
        self.shell.pause_online = pause_state.pause_online;
        self.shell.pause_category = app_pause_category(pause_state.pause_category);
        self.shell.quick_edit = pause_state.quick_edit;
        self.shell.pause_hidden = pause_state.pause_hidden;
        self.shell.quick_focus = pause_state.quick_focus;
        self.shell.last_sel = pause_state.last_sel;
        self.shell.dd_anchor = pause_state.dd_anchor;
        self.shell.bus_preview.view = app_preview_view(bus_preview.view);
        self.shell.bus_preview.drag = bus_preview.drag;
        self.shell.bus_preview.orbit = bus_preview.orbit;
        self.shell.bus_preview.zoom = bus_preview.zoom;
        self.shell.finish();
        let focused_now = crate::shell::pause::search::focused(&self.shell);
        if search_focused != focused_now {
            crate::platform::phone_keyboard(self.window.as_deref(), focused_now);
        }
    }

    fn apply_online_action(&mut self, tab: u8, action: &str) {
        if self.menus.game_menu.is_none()
            || self.net.lan.is_none()
            || self.shell.pause_category != crate::shell::pause::navigation::Category::Online
        {
            return;
        }
        if tab == 0 {
            if let Some((target, stage)) = self.shell.pause_online.management.clone() {
                if action == format!("pick {}", target.tag()) && stage.is_none() {
                    if crate::player_list::items(self, &ListKind::PlayerList)
                        .iter()
                        .any(|row| row.1 == action)
                    {
                        crate::player_list::run(self, &ListKind::PlayerList, action);
                    }
                    return;
                }
                let kind = stage.clone().map_or(ListKind::PlayerPage(target), |verb| {
                    ListKind::PlayerDo(verb, target)
                });
                if !crate::player_list::items(self, &kind)
                    .iter()
                    .any(|row| row.1 == action && row.1 != "noop")
                {
                    return;
                }
                let next = crate::player_list::run(self, &kind, action);
                if matches!(next, Some(ListKind::PlayerList)) && stage.is_some() {
                    self.shell.pause_online.management = None;
                }
                if crate::admin_panel::remote(self) {
                    self.net.admin_panel.soon();
                }
                return;
            }
        }
        if tab == 1 {
            let allowed = if crate::admin_panel::remote(self) {
                self.net
                    .admin_panel
                    .main_lines(std::time::Instant::now(), &|text| text.to_string())
                    .iter()
                    .any(|row| row.1.strip_prefix("send ") == Some(action))
            } else {
                crate::admin::items(self).iter().any(|row| row.1 == action)
            };
            if crate::player_list::rights(self) == Some(omsi_admin::Role::Admin) && allowed {
                crate::admin::run(self, action);
                if crate::admin_panel::remote(self) {
                    self.net.admin_panel.soon();
                }
            }
        } else if tab == 0 || tab == 2 {
            let kind = if tab == 2 {
                ListKind::BanList
            } else {
                ListKind::PlayerList
            };
            if !crate::player_list::items(self, &kind)
                .iter()
                .any(|row| row.1 == action && row.1 != "noop")
            {
                return;
            }
            if let Some(next) = crate::player_list::run(self, &kind, action) {
                if !matches!(next, ListKind::PlayerList | ListKind::BanList) {
                    self.open_list(next);
                }
            }
        }
    }

    /// What the pause menu's sidebar shows of the session: the bus and the driver.
    fn pause_summary(&self) -> crate::shell::pause::Summary {
        let bus = self
            .player
            .as_ref()
            .map(|p| {
                format!(
                    "{} {}",
                    p.vehicle.ty.def.manufacturer.trim(),
                    p.vehicle.ty.def.type_name.trim()
                )
                .trim()
                .to_string()
            })
            .unwrap_or_default();
        crate::shell::pause::Summary {
            bus,
            driver: self.args.lan_name.trim().to_string(),
        }
    }

    /// What the clicks on the screens asked for, done (at the start of a frame, with the
    /// event loop at hand).
    pub(crate) fn apply_shell_actions(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(file) = self.menus.load_request.take() {
            if self.load_situation_file(&file) {
                self.finish_session();
                crate::platform::exit(event_loop);
                return;
            }
        }
        let actions = std::mem::take(&mut self.shell.actions);
        for a in actions {
            log::info!("screens: {a:?}");
            // (the mouse has taken over from the keyboard)
            self.menus.menu_kbd = false;
            match a {
                Action::ProcessPermission(id, decision) => {
                    self.answer_process_permission(id, decision);
                }
                Action::BusSelect(k) => {
                    if self.menus.game_menu.is_some()
                        && self.menus.chooser.is_some()
                        && crate::game_lists::bus_preview::is_vehicle_list(
                            self.menus.list_kind.as_ref(),
                        )
                        && self
                            .menus
                            .admin_list
                            .as_ref()
                            .and_then(|rows| rows.get(k))
                            .is_some_and(|row| crate::game_lists::bus_preview::selectable(&row.1))
                    {
                        self.menus.chooser = Some(k);
                    }
                }
                Action::Choose(k) => {
                    if self.menus.game_menu.is_none() {
                        continue;
                    }
                    if self.menus.chooser.is_some() {
                        self.menus.chooser = Some(k);
                        // (a click on a tour shows its stops: the trip starts with the button)
                        if matches!(self.menus.list_kind, Some(ListKind::Tours(..)))
                            && crate::game_lists::tour_at(self, k).is_some()
                        {
                            if let Some(ListKind::Tours(line, _)) = self.menus.list_kind.clone() {
                                self.menus.list_kind = Some(ListKind::Tours(line, None));
                            }
                            continue;
                        }
                    } else {
                        self.menus.game_menu = Some(k);
                    }
                    self.menu_choose(event_loop, k);
                }
                Action::PauseCategory(category) => {
                    if self.menus.game_menu.is_some() {
                        if category == self.shell.pause_category
                            && !self.shell.pause_hidden
                            && self.menus.list_kind.is_none()
                        {
                            self.shell.pause_hidden = true;
                            self.shell.quick_edit = false;
                        } else {
                            self.switch_pause_category(category);
                        }
                    }
                }
                Action::Rail(k) => {
                    // Resume over pending edits asks in the popup; closing the list would discard them first.
                    let resume_pending = k != usize::MAX
                        && self.menus.graphics_before.is_some()
                        && self
                            .game_menu_items()
                            .get(k)
                            .is_some_and(|line| line.0 == "resume");
                    if resume_pending {
                        self.menus.game_menu = Some(k);
                        crate::game_lists::open_graphics_popup(self);
                        continue;
                    }
                    self.close_list();
                    if k != usize::MAX && self.menus.game_menu.is_some() {
                        self.menus.game_menu = Some(k);
                        self.menu_choose(event_loop, k);
                    }
                }
                Action::GraphicsPopup(choice) => match choice {
                    Some(apply) => crate::game_lists::graphics_popup_choice(self, apply),
                    None => crate::game_lists::dismiss_graphics_popup(self),
                },
                Action::QuickActions(edit) => self.edit_quick_actions(edit),
                Action::OnlineAction(tab, action) => {
                    self.apply_online_action(tab, &action);
                }
                Action::Control(k, fx) => {
                    if self.menus.chooser.is_some() {
                        self.menus.chooser = Some(k);
                        self.list_click(k, fx);
                    }
                }
                Action::Date(date) => self.choose_calendar_date(&date),
                Action::Side(i) => self.settings_side_click(i),
                Action::Pane(i) => self.tour_pane_click(i),
                Action::Dropdown(i) => self.dropdown_pick(i),
                Action::CloseDropdown => self.menus.dropdown = None,
                Action::Photo(r) => self.photo_request(r),
            }
        }
    }
}

#[cfg(test)]
mod pause_navigation_tests {
    use super::*;

    #[test]
    fn local_admin_pages_use_sections_without_changing_remote_admin_pages() {
        use crate::ui::MenuKind;
        assert_eq!(
            pause_kind(Some(&ListKind::Admin), MenuKind::List, false),
            MenuKind::Sections
        );
        assert_eq!(
            pause_kind(Some(&ListKind::Admin), MenuKind::List, true),
            MenuKind::List
        );
        assert_eq!(
            pause_kind(Some(&ListKind::AdminClassic), MenuKind::List, true),
            MenuKind::Sections
        );
    }
    #[test]
    fn in_game_bus_preview_uses_a_dedicated_vehicle_page() {
        use super::{ListKind, pause_kind};
        for kind in [
            ListKind::Liveries,
            ListKind::PlaceMaker,
            ListKind::PlaceType("maker".into()),
            ListKind::PlaceLivery("bus".into()),
            ListKind::PlaceHof("bus".into(), "paint".into()),
        ] {
            assert_ne!(
                pause_kind(Some(&kind), crate::ui::MenuKind::List, false),
                crate::ui::MenuKind::List
            );
        }
        assert_eq!(
            pause_kind(Some(&ListKind::Hofs), crate::ui::MenuKind::List, false),
            crate::ui::MenuKind::List
        );
    }

    #[test]
    fn in_game_bus_preview_is_released_when_closing_the_menu_or_list() {
        use clap::Parser;
        let mut app =
            crate::assemble_app(crate::Args::parse_from(["openomsi"]), Default::default());
        app.shell.bus_preview.active = true;
        app.close_list();
        assert!(!app.shell.bus_preview.active);
        app.shell.bus_preview.active = true;
        app.close_game_menu();
        assert!(!app.shell.bus_preview.active);
    }
}

#[cfg(test)]
mod online_action_tests {
    #[test]
    fn online_room_switch_opens_the_existing_form_without_leaving_the_session() {
        use clap::Parser;
        let mut app =
            crate::assemble_app(crate::Args::parse_from(["openomsi"]), Default::default());
        app.net.lan =
            Some(omsi_net::LanSession::host(0, "host", Default::default(), false).unwrap());
        app.menus.game_menu = Some(0);
        app.shell.pause_category = crate::shell::pause::navigation::Category::Online;
        assert!(app.game_menu_action("multiplayer"));
        assert!(app.menus.game_panels.multiplayer.is_some());
        assert!(app.menus.game_menu.is_none());
        assert!(app.net.lan.is_some());
    }

    #[test]
    fn online_world_action_changes_the_session_without_opening_a_list() {
        use clap::Parser;
        let mut app =
            crate::assemble_app(crate::Args::parse_from(["openomsi"]), Default::default());
        app.net.lan =
            Some(omsi_net::LanSession::host(0, "host", Default::default(), false).unwrap());
        app.menus.game_menu = Some(0);
        app.shell.pause_category = crate::shell::pause::navigation::Category::Online;
        app.apply_online_action(1, "speed 4");
        assert_eq!(app.net.lan.as_ref().unwrap().clock_speed, 4.0);
        assert!(app.menus.list_kind.is_none() && app.menus.chooser.is_none());
        app.apply_online_action(1, "speed 999");
        assert_eq!(app.net.lan.as_ref().unwrap().clock_speed, 4.0);
        app.menus.game_menu = None;
        app.apply_online_action(1, "speed 8");
        assert_eq!(app.net.lan.as_ref().unwrap().clock_speed, 4.0);
    }

    #[test]
    fn online_quick_player_list_uses_the_shared_page() {
        use clap::Parser;
        let mut app =
            crate::assemble_app(crate::Args::parse_from(["openomsi"]), Default::default());
        app.net.lan =
            Some(omsi_net::LanSession::host(0, "host", Default::default(), false).unwrap());
        app.menus.game_menu = Some(0);
        app.shell.pause_category = crate::shell::pause::navigation::Category::Home;
        app.shell.pause_hidden = false;
        assert!(app.game_menu_action("players"));
        assert_eq!(
            app.shell.pause_category,
            crate::shell::pause::navigation::Category::Online
        );
        assert_eq!(app.shell.pause_online.tab, 0);
        assert!(!app.shell.pause_hidden);
        assert!(app.menus.list_kind.is_none() && app.menus.chooser.is_none());
        assert_eq!(
            crate::shell::pause::online_ui::from_app(&app).players.len(),
            1
        );
    }

    #[test]
    fn online_player_modal_rejects_stale_targets_and_unlisted_actions() {
        use clap::Parser;
        let mut app =
            crate::assemble_app(crate::Args::parse_from(["openomsi"]), Default::default());
        app.net.lan =
            Some(omsi_net::LanSession::host(0, "host", Default::default(), false).unwrap());
        app.menus.game_menu = Some(0);
        app.shell.pause_category = crate::shell::pause::navigation::Category::Online;
        app.shell.pause_online.management = Some((omsi_admin::Target { id: 2, conn: 999 }, None));
        let before = app.settings.voice_all_off;
        app.apply_online_action(0, "vall");
        assert_eq!(app.settings.voice_all_off, before);
        app.apply_online_action(0, "run speed 8");
        assert_eq!(app.net.lan.as_ref().unwrap().clock_speed, 1.0);
        assert!(
            crate::shell::pause::online_ui::from_app(&app)
                .management
                .is_none()
        );
        assert!(app.menus.list_kind.is_none());
    }

    #[test]
    fn online_quick_multiplayer_opens_the_online_page_and_keeps_the_session() {
        use clap::Parser;
        let mut app =
            crate::assemble_app(crate::Args::parse_from(["openomsi"]), Default::default());
        app.net.lan =
            Some(omsi_net::LanSession::host(0, "host", Default::default(), false).unwrap());
        app.menus.game_menu = Some(0);
        app.shell.pause_category = crate::shell::pause::navigation::Category::Home;
        app.shell.pause_hidden = false;
        app.shell.pause_online.tab = 2;
        assert!(app.game_menu_action("multiplayer"));
        assert_eq!(
            app.shell.pause_category,
            crate::shell::pause::navigation::Category::Online
        );
        assert_eq!(app.shell.pause_online.tab, 0);
        assert!(!app.shell.pause_hidden);
        assert!(app.menus.game_panels.multiplayer.is_none());
        assert!(app.menus.game_menu.is_some());
        assert!(app.net.lan.is_some());
        assert!(app.menus.list_kind.is_none());
    }

    #[test]
    fn online_multiplayer_without_a_session_still_opens_the_connection_form() {
        use clap::Parser;
        let mut app =
            crate::assemble_app(crate::Args::parse_from(["openomsi"]), Default::default());
        app.menus.game_menu = Some(0);
        assert!(app.game_menu_action("multiplayer"));
        assert!(app.menus.game_panels.multiplayer.is_some());
        assert!(app.net.lan.is_none());
    }
}
