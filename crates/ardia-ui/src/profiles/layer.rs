use std::sync::Arc;

use ardia_state::{Action, ProfileId, ProfilePatch, WindowId};
use ardia_theme::ProfileColor;
use ardia_theme::tokens::{radius, space};
use gpui::{
    AnyElement, Context, Entity, FontWeight, IntoElement, MouseButton, ParentElement, Render,
    SharedString, Styled, Subscription, Window, deferred, div, prelude::*,
};

use crate::host::UiHost;
use crate::icon_picker::{
    Anchor, IconPickerEvent, IconPickerView, PickerAction, PickerSetup, Room, near_anchor,
    tokens as picker,
};
use crate::look::{Look, Palette};
use crate::primitives::controls::{ButtonKind, PushButton, Toggle};
use crate::primitives::icons::{Icon, icon};
use crate::primitives::text_input::{InputEvent, TextInput, focus_input};
use crate::profiles::create::{
    self, CreateForm, SHEET_WIDTH, SUBTITLE, SWATCH_GAP, TITLE, chosen_name, selected_group,
    share_description, share_title,
};
use crate::profiles::{PROFILE_SYMBOLS, tokens, unused_profile_color};
use crate::scale::px;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProfilePlace {
    Sidebar,
    Settings,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PeopleMsg {
    CreateProfile,
    CreateProfileMovingTabs(Vec<ardia_state::TabId>),
    Rename(ProfileId),
    ConfigurePasscode(ProfileId),
    OpenIconPicker {
        profile: ProfileId,
        place: ProfilePlace,
    },
    AnchorAt(Option<Anchor>),
    RenameLiveFolder(String),
    OpenLiveIconPicker(String),
}

struct CreateSheet {
    input: Entity<TextInput>,
    form: CreateForm,
    moving: Vec<ardia_state::TabId>,
    _input: Subscription,
}

struct RenameSheet {
    profile: ProfileId,
    live_folder: Option<String>,
    input: Entity<TextInput>,
    _input: Subscription,
}

struct UnlockSheet {
    profile: ProfileId,
    input: Entity<TextInput>,
    switch_after_unlock: bool,
    busy: bool,
    error: Option<String>,
    _input: Subscription,
}

struct PasscodeSheet {
    profile: ProfileId,
    current: Option<Entity<TextInput>>,
    new: Entity<TextInput>,
    confirmation: Entity<TextInput>,
    busy: bool,
    error: Option<String>,
    _inputs: Vec<Subscription>,
}

struct Picker {
    profile: ProfileId,
    live_folder: Option<String>,
    view: Entity<IconPickerView>,
    _events: Subscription,
}

pub struct PeopleLayer {
    host: Arc<dyn UiHost>,
    window_id: WindowId,
    anchor: Option<Anchor>,
    create: Option<CreateSheet>,
    rename: Option<RenameSheet>,
    unlock: Option<UnlockSheet>,
    passcode: Option<PasscodeSheet>,
    picker: Option<Picker>,
    opener: Option<gpui::FocusHandle>,
}

pub fn picker_actions(place: ProfilePlace, current: Option<&str>) -> Vec<PickerAction> {
    vec![PickerAction {
        title: SharedString::new_static("No Icon"),
        icon: Some(match place {
            ProfilePlace::Sidebar => "circle.fill",
            ProfilePlace::Settings => "textformat",
        }),
        primary: current.is_none(),
        choice: None,
    }]
}

impl PeopleLayer {
    pub fn new(host: Arc<dyn UiHost>, window_id: WindowId) -> Self {
        PeopleLayer {
            host,
            window_id,
            anchor: None,
            create: None,
            rename: None,
            unlock: None,
            passcode: None,
            picker: None,
            opener: None,
        }
    }

    fn remember_opener(&mut self, window: &Window, cx: &gpui::App) {
        if self.opener.is_none() {
            self.opener = window
                .focused(cx)
                .filter(|focused| focused.is_rendered(window));
        }
    }

    pub fn is_open(&self) -> bool {
        self.create.is_some()
            || self.rename.is_some()
            || self.unlock.is_some()
            || self.passcode.is_some()
            || self.picker.is_some()
    }

    pub fn creating(&self) -> bool {
        self.create.is_some()
    }

    pub fn renaming(&self) -> Option<&ProfileId> {
        self.rename.as_ref().map(|r| &r.profile)
    }

    #[cfg(test)]
    pub(crate) fn active_input(&self) -> Option<&Entity<TextInput>> {
        self.create
            .as_ref()
            .map(|sheet| &sheet.input)
            .or_else(|| self.rename.as_ref().map(|sheet| &sheet.input))
    }

    pub fn picking_for(&self) -> Option<&ProfileId> {
        self.picker.as_ref().map(|p| &p.profile)
    }

    pub fn picker_view(&self) -> Option<&Entity<IconPickerView>> {
        self.picker.as_ref().map(|p| &p.view)
    }

    fn look(&self, window: &Window) -> Look {
        let state = self.host.store().snapshot();
        Look::new(&state, self.window_id.as_str(), window.appearance())
    }

    pub fn handle(&mut self, msg: PeopleMsg, window: &mut Window, cx: &mut Context<Self>) {
        match msg {
            PeopleMsg::CreateProfile => self.open_create(Vec::new(), window, cx),
            PeopleMsg::CreateProfileMovingTabs(tabs) => self.open_create(tabs, window, cx),
            PeopleMsg::Rename(profile) => self.open_rename(profile, window, cx),
            PeopleMsg::ConfigurePasscode(profile) => self.open_passcode(profile, window, cx),
            PeopleMsg::OpenIconPicker { profile, place } => {
                self.open_picker(profile, place, window, cx)
            }
            PeopleMsg::AnchorAt(anchor) => self.anchor = anchor,
            PeopleMsg::RenameLiveFolder(folder) => self.open_live_rename(folder, window, cx),
            PeopleMsg::OpenLiveIconPicker(folder) => self.open_live_picker(folder, window, cx),
        }
        cx.notify();
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        if self.passcode.as_ref().is_some_and(|sheet| sheet.busy)
            || self
                .unlock
                .as_ref()
                .is_some_and(|sheet| sheet.switch_after_unlock && sheet.busy)
        {
            return;
        }
        self.create = None;
        self.rename = None;
        if self
            .unlock
            .as_ref()
            .is_some_and(|sheet| sheet.switch_after_unlock)
        {
            self.unlock = None;
        }
        self.passcode = None;
        self.picker = None;
        cx.notify();
    }

    pub fn require_unlock(
        &mut self,
        profile: ProfileId,
        switch_after_unlock: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(sheet) = self
            .unlock
            .as_mut()
            .filter(|sheet| sheet.profile == profile)
        {
            sheet.switch_after_unlock |= switch_after_unlock;
            return;
        }
        let p = self.look(window).p;
        let input = secure_input("Passcode", &p, cx);
        let subscription =
            cx.subscribe_in(&input, window, |layer, _, event, window, cx| match event {
                InputEvent::Submit(_) => layer.submit_unlock(window, cx),
                InputEvent::Cancel => layer.cancel_unlock(cx),
                _ => {}
            });
        self.create = None;
        self.rename = None;
        self.passcode = None;
        self.picker = None;
        self.remember_opener(window, cx);
        focus_input(&input, window, cx);
        self.unlock = Some(UnlockSheet {
            profile,
            input,
            switch_after_unlock,
            busy: false,
            error: None,
            _input: subscription,
        });
        cx.notify();
    }

    fn cancel_unlock(&mut self, cx: &mut Context<Self>) {
        if self
            .unlock
            .as_ref()
            .is_some_and(|sheet| sheet.switch_after_unlock && !sheet.busy)
        {
            self.unlock = None;
            cx.notify();
        }
    }

    fn open_passcode(&mut self, profile: ProfileId, window: &mut Window, cx: &mut Context<Self>) {
        let state = self.host.store().snapshot();
        let Some(found) = state.profile(profile.as_str()) else {
            return;
        };
        let p = self.look(window).p;
        let current = found
            .passcode_enabled
            .then(|| secure_input("Current passcode", &p, cx));
        let new = secure_input("New passcode", &p, cx);
        let confirmation = secure_input("Confirm new passcode", &p, cx);
        let mut inputs = Vec::new();
        for input in current.iter().chain([&new, &confirmation]) {
            inputs.push(cx.subscribe_in(
                input,
                window,
                |layer, _, event, window, cx| match event {
                    InputEvent::Submit(_) => layer.submit_passcode(false, window, cx),
                    InputEvent::Cancel => layer.close(cx),
                    _ => {}
                },
            ));
        }
        self.remember_opener(window, cx);
        focus_input(current.as_ref().unwrap_or(&new), window, cx);
        self.create = None;
        self.rename = None;
        self.unlock = None;
        self.picker = None;
        self.passcode = Some(PasscodeSheet {
            profile,
            current,
            new,
            confirmation,
            busy: false,
            error: None,
            _inputs: inputs,
        });
        cx.notify();
    }

    fn submit_unlock(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(sheet) = self.unlock.as_mut() else {
            return;
        };
        if sheet.busy {
            return;
        }
        let profile = sheet.profile.clone();
        let window_id = self.window_id.clone();
        let passcode = sheet.input.read(cx).text().to_owned();
        sheet.busy = true;
        sheet.error = None;
        cx.notify();
        self.run_host_task(
            window,
            cx,
            move |host| host.verify_profile_passcode_and_unlock(window_id, &profile, &passcode),
            |layer, result, cx| match result {
                Ok(true) => {
                    let switch = layer
                        .unlock
                        .as_ref()
                        .and_then(|sheet| sheet.switch_after_unlock.then(|| sheet.profile.clone()));
                    layer.unlock = None;
                    if let Some(profile) = switch {
                        layer.host.dispatch(Action::SwitchProfile {
                            window: layer.window_id.clone(),
                            profile,
                        });
                    }
                }
                Ok(false) => {
                    if let Some(sheet) = layer.unlock.as_mut() {
                        sheet.busy = false;
                        sheet.error = Some("The passcode is incorrect.".to_owned());
                        sheet
                            .input
                            .update(cx, |input, cx| input.set_text(String::new(), true, cx));
                    }
                }
                Err(problem) => {
                    if let Some(sheet) = layer.unlock.as_mut() {
                        sheet.busy = false;
                        sheet.error = Some(problem);
                    }
                }
            },
        );
    }

    fn run_host_task<T: Send + 'static>(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
        work: impl FnOnce(Arc<dyn UiHost>) -> T + Send + 'static,
        finish: impl FnOnce(&mut Self, T, &mut Context<Self>) + 'static,
    ) {
        let host = Arc::clone(&self.host);
        let weak = cx.entity().downgrade();
        cx.spawn_in(window, async move |_, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { work(host) })
                .await;
            let _ = weak.update_in(cx, |layer, _, cx| {
                finish(layer, result, cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn submit_passcode(&mut self, remove: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(sheet) = self.passcode.as_mut() else {
            return;
        };
        if sheet.busy {
            return;
        }
        let current = sheet
            .current
            .as_ref()
            .map(|input| input.read(cx).text().to_owned());
        let new = if remove {
            None
        } else {
            let passcode = sheet.new.read(cx).text().to_owned();
            if passcode != sheet.confirmation.read(cx).text() {
                sheet.error = Some("The passcodes don't match.".to_owned());
                cx.notify();
                return;
            }
            Some(passcode)
        };
        let profile = sheet.profile.clone();
        let window_id = self.window_id.clone();
        sheet.busy = true;
        sheet.error = None;
        cx.notify();
        self.run_host_task(
            window,
            cx,
            move |host| {
                host.configure_profile_passcode(
                    &window_id,
                    &profile,
                    current.as_deref(),
                    new.as_deref(),
                )
            },
            |layer, result, _| match result {
                Ok(()) => layer.passcode = None,
                Err(problem) => {
                    if let Some(sheet) = layer.passcode.as_mut() {
                        sheet.busy = false;
                        sheet.error = Some(problem);
                    }
                }
            },
        );
    }

    fn open_create(
        &mut self,
        moving: Vec<ardia_state::TabId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let state = self.host.store().snapshot();
        let p = self.look(window).p;
        let input = cx.new(|cx| TextInput::new("Profile name", cx));
        input.update(cx, |input, cx| input.set_style(field_style(&p), cx));
        let subscription =
            cx.subscribe_in(&input, window, |layer, _, event, window, cx| match event {
                InputEvent::Submit(_) => layer.submit_create(window, cx),
                InputEvent::Cancel => layer.close(cx),
                _ => {}
            });
        self.remember_opener(window, cx);
        focus_input(&input, window, cx);
        let current = state
            .window(self.window_id.as_str())
            .map(|w| w.profile_id.clone())
            .or_else(|| Some(ProfileId::from(state.settings.default_profile_id.clone())));
        self.create = Some(CreateSheet {
            input,
            form: CreateForm {
                color: unused_profile_color(&state),
                share: false,
                share_with: current,
            },
            moving,
            _input: subscription,
        });
    }

    pub fn set_share(&mut self, on: bool, cx: &mut Context<Self>) {
        if let Some(sheet) = self.create.as_mut() {
            sheet.form.share = on;
            cx.notify();
        }
    }

    pub fn submit_create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(sheet) = self.create.take() else {
            return;
        };
        let typed = sheet.input.read(cx).text().to_owned();
        let state = self.host.store().snapshot();
        let name = chosen_name(&typed, state.profile_order.len());
        self.host.dispatch(Action::CreateProfile {
            name,
            color: Some(sheet.form.color),
            icon: None,
        });
        let after = self.host.store().snapshot();
        if let Some(created) = after
            .profile_order
            .iter()
            .find(|id| !state.profile_order.contains(id))
            .cloned()
        {
            if sheet.form.share {
                let groups = create::groups(&state);
                if let Some(with) = selected_group(&groups, sheet.form.share_with.as_ref())
                    .and_then(|g| g.profile_ids.first().cloned())
                {
                    self.host.dispatch(Action::ShareProfileData {
                        profile: created.clone(),
                        with,
                    });
                }
            }
            if !sheet.moving.is_empty() {
                self.host.dispatch(Action::MoveTabsToProfile {
                    tabs: sheet.moving,
                    profile: created,
                    before: None,
                    background: false,
                });
            } else if after.window(self.window_id.as_str()).is_some() {
                self.host.dispatch(Action::SwitchProfile {
                    window: self.window_id.clone(),
                    profile: created,
                });
            }
        }
        let _ = window;
        cx.notify();
    }

    fn open_rename(&mut self, profile: ProfileId, window: &mut Window, cx: &mut Context<Self>) {
        let state = self.host.store().snapshot();
        let Some(found) = state.profile(profile.as_str()) else {
            return;
        };
        let p = self.look(window).p;
        let name = found.name.clone();
        let input = cx.new(|cx| TextInput::new("Profile name", cx));
        input.update(cx, |input, cx| {
            input.set_style(field_style(&p), cx);
            input.set_text(name, true, cx);
        });
        let subscription = cx.subscribe_in(&input, window, |layer, _, event, _, cx| match event {
            InputEvent::Submit(_) => layer.submit_rename(cx),
            InputEvent::Cancel => layer.close(cx),
            _ => {}
        });
        self.remember_opener(window, cx);
        focus_input(&input, window, cx);
        self.rename = Some(RenameSheet {
            profile,
            live_folder: None,
            input,
            _input: subscription,
        });
    }

    pub fn submit_rename(&mut self, cx: &mut Context<Self>) {
        let Some(sheet) = self.rename.take() else {
            return;
        };
        let name = sheet.input.read(cx).text().trim().to_owned();
        if let Some(folder) = sheet.live_folder {
            if !name.is_empty() {
                self.host
                    .live_command(ardia_state::live::LiveCommand::Rename { folder, name });
            }
            cx.notify();
            return;
        }
        let state = self.host.store().snapshot();
        let changed = state
            .profile(sheet.profile.as_str())
            .is_some_and(|p| !name.is_empty() && p.name != name);
        if changed {
            self.host.dispatch(Action::UpdateProfile {
                profile: sheet.profile,
                patch: ProfilePatch {
                    name: Some(name),
                    ..ProfilePatch::default()
                },
            });
        }
        cx.notify();
    }

    fn open_picker(
        &mut self,
        profile: ProfileId,
        place: ProfilePlace,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let state = self.host.store().snapshot();
        let Some(found) = state.profile(profile.as_str()) else {
            return;
        };
        let current = found.icon.clone();
        let p = self.look(window).p;
        let viewport = window.viewport_size();
        let room = Room {
            width: crate::scale::points(viewport.width),
            height: crate::scale::points(viewport.height),
        };
        let height = picker::height(true);
        let place_at = near_anchor(self.anchor.take(), height, room);
        let actions = picker_actions(place, current.as_deref());
        let host = Arc::clone(&self.host);
        let view = cx.new(|cx| {
            IconPickerView::new(
                host,
                PickerSetup {
                    current,
                    symbols: PROFILE_SYMBOLS,
                    actions,
                    place: place_at,
                    p,
                },
                window,
                cx,
            )
        });
        let chosen_for = profile.clone();
        let events = cx.subscribe(&view, move |layer, _, event, cx| match event {
            IconPickerEvent::Choose(icon) => layer.choose_icon(&chosen_for, icon.clone(), cx),
            IconPickerEvent::Close => {
                layer.picker = None;
                cx.notify();
            }
        });
        self.picker = Some(Picker {
            profile,
            live_folder: None,
            view,
            _events: events,
        });
    }

    fn open_live_rename(&mut self, folder: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(name) = self
            .host
            .live()
            .and_then(|l| l.folders.get(&folder).map(|f| f.name.clone()))
        else {
            return;
        };
        let p = self.look(window).p;
        let input = cx.new(|cx| TextInput::new("Live folder name", cx));
        input.update(cx, |input, cx| {
            input.set_style(field_style(&p), cx);
            input.set_text(name, true, cx);
        });
        let subscription = cx.subscribe_in(&input, window, |layer, _, event, _, cx| match event {
            InputEvent::Submit(_) => layer.submit_rename(cx),
            InputEvent::Cancel => layer.close(cx),
            _ => {}
        });
        self.remember_opener(window, cx);
        focus_input(&input, window, cx);
        self.rename = Some(RenameSheet {
            profile: ProfileId::default_profile(),
            live_folder: Some(folder),
            input,
            _input: subscription,
        });
    }

    fn open_live_picker(&mut self, folder: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(current) = self
            .host
            .live()
            .and_then(|l| l.folders.get(&folder).map(|f| f.icon.clone()))
        else {
            return;
        };
        let p = self.look(window).p;
        let viewport = window.viewport_size();
        let room = Room {
            width: crate::scale::points(viewport.width),
            height: crate::scale::points(viewport.height),
        };
        let actions = crate::sidebar::icon_picker::actions(false, current.as_deref());
        let place_at = near_anchor(
            self.anchor.take(),
            picker::height(!actions.is_empty()),
            room,
        );
        let host = Arc::clone(&self.host);
        let view = cx.new(|cx| {
            IconPickerView::new(
                host,
                PickerSetup {
                    current,
                    symbols: crate::sidebar::icon_picker::SIDEBAR_SYMBOLS,
                    actions,
                    place: place_at,
                    p,
                },
                window,
                cx,
            )
        });
        let target = folder.clone();
        let events = cx.subscribe(&view, move |layer, _, event, cx| match event {
            IconPickerEvent::Choose(icon) => {
                layer
                    .host
                    .live_command(ardia_state::live::LiveCommand::SetIcon {
                        folder: target.clone(),
                        icon: icon.clone(),
                    });
                layer.picker = None;
                cx.notify();
            }
            IconPickerEvent::Close => {
                layer.picker = None;
                cx.notify();
            }
        });
        self.picker = Some(Picker {
            profile: ProfileId::default_profile(),
            live_folder: Some(folder),
            view,
            _events: events,
        });
    }

    pub fn choose_icon(
        &mut self,
        profile: &ProfileId,
        icon: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.host.dispatch(Action::UpdateProfile {
            profile: profile.clone(),
            patch: ProfilePatch {
                icon: Some(icon),
                ..ProfilePatch::default()
            },
        });
        self.picker = None;
        cx.notify();
    }

    fn render_create(
        &self,
        sheet: &CreateSheet,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let state = self.host.store().snapshot();
        let groups = create::groups(&state);
        let single = groups.len() == 1;
        let form = sheet.form.clone();
        let selected = selected_group(&groups, form.share_with.as_ref()).map(|g| g.data_id.clone());
        let swatches = div().flex().flex_wrap().gap(px(SWATCH_GAP)).children(
            ProfileColor::ALL.into_iter().map(|color| {
                create::swatch(color, form.color == color)
                    .id(SharedString::from(format!("create-color:{}", color.key())))
                    .debug_selector(move || format!("create-color:{}", color.key()))
                    .on_click(cx.listener(move |layer, _, _, cx| {
                        if let Some(sheet) = layer.create.as_mut() {
                            sheet.form.color = color;
                            cx.notify();
                        }
                    }))
            }),
        );
        let toggle = Toggle::new("create-share", form.share, p).on_toggle({
            let weak = cx.entity().downgrade();
            move |on, _, cx| {
                let _ = weak.update(cx, |layer, cx| {
                    if let Some(sheet) = layer.create.as_mut() {
                        sheet.form.share = on;
                        cx.notify();
                    }
                });
            }
        });
        let share_row = div()
            .min_h(px(40.))
            .px(px(space::L))
            .py(px(space::M))
            .flex()
            .items_center()
            .gap(px(space::L))
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_size(px(crate::primitives::tokens::type_size::body()))
                            .text_color(p.text)
                            .child(share_title(single)),
                    )
                    .when(form.share, |this| {
                        this.child(
                            div()
                                .mt(px(space::XXS))
                                .text_size(px(crate::primitives::tokens::type_size::caption()))
                                .line_height(px(crate::primitives::tokens::line_height::caption()))
                                .text_color(p.text_secondary)
                                .child(share_description(single)),
                        )
                    }),
            )
            .child(toggle);
        let group_list = (form.share && !single).then(|| {
            div().p(px(space::L)).child(
                div()
                    .rounded(px(radius::tile()))
                    .bg(p.field)
                    .border(px(1.))
                    .border_color(p.field_border)
                    .overflow_hidden()
                    .children(groups.iter().enumerate().map(|(i, group)| {
                        let first = group.profile_ids.first().cloned();
                        let on = selected.as_deref() == Some(group.data_id.as_str());
                        div()
                            .id(SharedString::from(format!(
                                "create-share:{}",
                                group.data_id
                            )))
                            .when(i > 0, |this| this.border_t(px(1.)).border_color(p.divider))
                            .h(px(tokens::SHARE_ROW_HEIGHT))
                            .px(px(space::ML))
                            .flex()
                            .items_center()
                            .gap(px(space::ML))
                            .on_click(cx.listener(move |layer, _, _, cx| {
                                if let Some(sheet) = layer.create.as_mut() {
                                    sheet.form.share_with = first.clone();
                                    cx.notify();
                                }
                            }))
                            .child(create::radio(on, p))
                            .child(create::color_stack(
                                &create::group_swatches(&state, group),
                                p.dark,
                            ))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(crate::primitives::tokens::type_size::body()))
                                    .text_color(p.text)
                                    .child(create::group_label(&state, group)),
                            )
                    })),
            )
        });
        let group = div()
            .rounded(px(radius::panel()))
            .bg(p.group_box)
            .border(px(1.))
            .border_color(p.group_stroke)
            .overflow_hidden()
            .child(share_row)
            .children(group_list);
        sheet_frame(
            "create-profile",
            p,
            cx,
            vec![
                div()
                    .flex()
                    .flex_col()
                    .gap(px(space::XL))
                    .child(create::title_block(TITLE, Some(SUBTITLE), p))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(space::L))
                            .child(create::field(&sheet.input, p))
                            .child(swatches),
                    )
                    .child(group)
                    .into_any_element(),
                actions(
                    p,
                    ("create-cancel", "Cancel"),
                    ("create-confirm", "Create Profile"),
                    cx.listener(|layer, _, _, cx| layer.close(cx)),
                    cx.listener(|layer, _, window, cx| layer.submit_create(window, cx)),
                ),
            ],
        )
    }

    fn render_rename(
        &self,
        sheet: &RenameSheet,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        sheet_frame(
            "rename-profile",
            p,
            cx,
            vec![
                div()
                    .flex()
                    .flex_col()
                    .gap(px(space::L))
                    .child(create::title_block(
                        if sheet.live_folder.is_some() {
                            "Rename Live Folder"
                        } else {
                            "Rename Profile"
                        },
                        None,
                        p,
                    ))
                    .child(create::field(&sheet.input, p))
                    .into_any_element(),
                actions(
                    p,
                    ("rename-cancel", "Cancel"),
                    ("rename-confirm", "Rename"),
                    cx.listener(|layer, _, _, cx| layer.close(cx)),
                    cx.listener(|layer, _, _, cx| layer.submit_rename(cx)),
                ),
            ],
        )
    }

    fn render_unlock(
        &self,
        sheet: &UnlockSheet,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        sheet_frame(
            "unlock-profile",
            p,
            cx,
            vec![
                div()
                    .flex()
                    .flex_col()
                    .gap(px(space::L))
                    .child(profile_heading(
                        self.host.as_ref(),
                        &sheet.profile,
                        "Unlock Profile",
                        p,
                    ))
                    .child(passcode_notice(
                        "Enter this profile's passcode to continue.",
                        p,
                    ))
                    .child(create::field(&sheet.input, p))
                    .children(passcode_error(sheet.error.as_deref(), p))
                    .into_any_element(),
                div()
                    .mt(px(space::XL))
                    .flex()
                    .items_center()
                    .gap(px(space::M))
                    .when(sheet.switch_after_unlock, |this| {
                        this.child(
                            div()
                                .debug_selector(|| "cancel-profile-unlock".into())
                                .child(
                                    PushButton::new("cancel-profile-unlock", "Cancel", p)
                                        .disabled(sheet.busy)
                                        .on_click(
                                            cx.listener(|layer, _, _, cx| layer.cancel_unlock(cx)),
                                        ),
                                ),
                        )
                    })
                    .child(div().flex_1())
                    .justify_end()
                    .child(
                        PushButton::new("unlock-profile", "Unlock", p)
                            .kind(ButtonKind::Primary)
                            .disabled(sheet.busy)
                            .on_click(
                                cx.listener(|layer, _, window, cx| layer.submit_unlock(window, cx)),
                            ),
                    )
                    .into_any_element(),
            ],
        )
    }

    fn render_passcode(
        &self,
        sheet: &PasscodeSheet,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let enabled = sheet.current.is_some();
        let actions =
            div()
                .mt(px(space::XL))
                .flex()
                .items_center()
                .gap(px(space::M))
                .child(div().flex_1())
                .when(enabled, |this| {
                    this.child(
                        PushButton::new("remove-profile-passcode", "Remove Passcode", p)
                            .kind(ButtonKind::Destructive)
                            .disabled(sheet.busy)
                            .on_click(cx.listener(|layer, _, window, cx| {
                                layer.submit_passcode(true, window, cx)
                            })),
                    )
                })
                .child(
                    PushButton::new("profile-passcode-cancel", "Cancel", p)
                        .disabled(sheet.busy)
                        .on_click(cx.listener(|layer, _, _, cx| layer.close(cx))),
                )
                .child(
                    PushButton::new("save-profile-passcode", "Save Passcode", p)
                        .kind(ButtonKind::Primary)
                        .disabled(sheet.busy)
                        .on_click(cx.listener(|layer, _, window, cx| {
                            layer.submit_passcode(false, window, cx)
                        })),
                );
        sheet_frame(
            "profile-passcode",
            p,
            cx,
            vec![
                div()
                    .flex()
                    .flex_col()
                    .gap(px(space::L))
                    .child(profile_heading(
                        self.host.as_ref(),
                        &sheet.profile,
                        if enabled {
                            "Change Profile Passcode"
                        } else {
                            "Lock Profile with Passcode"
                        },
                        p,
                    ))
                    .child(passcode_notice(
                        "Use 4-128 characters. The passcode is stored on this device and isn't synced.",
                        p,
                    ))
                    .when_some(sheet.current.as_ref(), |this, input| {
                        this.child(create::field(input, p))
                    })
                    .child(create::field(&sheet.new, p))
                    .child(create::field(&sheet.confirmation, p))
                    .children(passcode_error(sheet.error.as_deref(), p))
                    .into_any_element(),
                actions.into_any_element(),
            ],
        )
    }
}

fn field_style(p: &Palette) -> crate::primitives::text_input::InputStyle {
    crate::primitives::text_input::InputStyle {
        text: p.text,
        placeholder: p.placeholder,
        caret: p.caret,
        selection: p.selection,
        font_size: crate::primitives::tokens::type_size::body(),
        weight: FontWeight::NORMAL,
    }
}

fn secure_input(
    placeholder: &str,
    p: &Palette,
    cx: &mut Context<PeopleLayer>,
) -> Entity<TextInput> {
    let input = cx.new(|cx| TextInput::new(placeholder, cx));
    input.update(cx, |input, cx| {
        input.set_style(field_style(p), cx);
        input.set_secure(true, cx);
    });
    input
}

fn profile_heading(
    host: &dyn UiHost,
    profile_id: &ProfileId,
    title: &'static str,
    p: &Palette,
) -> AnyElement {
    let profile = host
        .store()
        .snapshot()
        .profile(profile_id.as_str())
        .cloned();
    let subtitle = profile
        .as_ref()
        .map(|profile| SharedString::from(profile.name.clone()));
    let leading = profile
        .as_ref()
        .map(|profile| crate::profiles::profile_badge(host, profile, 40.));
    crate::primitives::sheets::dialog_title(title, subtitle, leading, p).into_any_element()
}

fn passcode_notice(text: &'static str, p: &Palette) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap(px(space::M))
        .p(px(space::M))
        .rounded(px(radius::control()))
        .bg(p.control)
        .border(px(1.))
        .border_color(p.field_border)
        .child(icon(Icon::Lock, 14., p.form_accent))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(crate::primitives::tokens::type_size::caption()))
                .text_color(p.text_secondary)
                .child(text),
        )
        .into_any_element()
}

fn passcode_error(error: Option<&str>, p: &Palette) -> Option<AnyElement> {
    error.map(|error| {
        div()
            .flex()
            .items_center()
            .gap(px(space::S))
            .text_size(px(crate::primitives::tokens::type_size::caption()))
            .text_color(p.destructive)
            .child(icon(Icon::Warning, 13., p.destructive))
            .child(error.to_owned())
            .into_any_element()
    })
}

type ClickHandler = Box<dyn Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static>;

fn actions(
    p: &Palette,
    cancel: (&'static str, &'static str),
    confirm: (&'static str, &'static str),
    on_cancel: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
    on_confirm: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> AnyElement {
    let on_cancel: ClickHandler = Box::new(on_cancel);
    let on_confirm: ClickHandler = Box::new(on_confirm);
    div()
        .mt(px(space::XL))
        .flex()
        .items_center()
        .gap(px(space::M))
        .child(div().flex_1())
        .child(PushButton::new(cancel.0, cancel.1, p).on_click(on_cancel))
        .child(
            PushButton::new(confirm.0, confirm.1, p)
                .kind(ButtonKind::Primary)
                .on_click(on_confirm),
        )
        .into_any_element()
}

fn sheet_frame(
    id: &'static str,
    p: &Palette,
    cx: &mut Context<PeopleLayer>,
    body: Vec<AnyElement>,
) -> AnyElement {
    div()
        .id(SharedString::new_static(id))
        .absolute()
        .inset_0()
        .bg(p.scrim)
        .flex()
        .items_center()
        .justify_center()
        .occlude()
        .child(crate::content::web_slot::page_cover())
        .on_click(cx.listener(|layer, _, _, cx| layer.close(cx)))
        .child(
            crate::primitives::sheets::SheetFocus::new(
                SharedString::from(format!("{id}-sheet")),
                crate::primitives::sheets::panel_surface(
                    p,
                    radius::sheet(),
                    crate::primitives::tokens::shadow::DIALOG,
                )
                .id(SharedString::from(format!("{id}-sheet")))
                .debug_selector(move || id.into())
                .w(px(SHEET_WIDTH))
                .max_h(gpui::relative(0.9))
                .p(px(space::XXL))
                .on_click(|_, _, cx| cx.stop_propagation())
                .children(body),
            )
            .on_dismiss({
                let layer = cx.entity().downgrade();
                move |_, cx| {
                    let _ = layer.update(cx, |layer, cx| layer.close(cx));
                }
            }),
        )
        .into_any_element()
}

impl Render for PeopleLayer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.is_open() {
            if let Some(opener) = self.opener.take() {
                window.defer(cx, move |window, cx| {
                    let lost = window
                        .focused(cx)
                        .is_none_or(|focused| !focused.is_rendered(window));
                    if lost && opener.is_rendered(window) {
                        window.focus(&opener, cx);
                    }
                });
            }
            return div().into_any_element();
        }
        let state = self.host.store().snapshot();
        if let Some(picker) = &self.picker
            && picker.live_folder.is_none()
            && state.profile(picker.profile.as_str()).is_none()
        {
            self.picker = None;
        }
        if let Some(rename) = &self.rename
            && rename.live_folder.is_none()
            && state.profile(rename.profile.as_str()).is_none()
        {
            self.rename = None;
        }
        let p = self.look(window).p;
        if let Some(sheet) = &self.create {
            sheet
                .input
                .update(cx, |input, cx| input.set_style(field_style(&p), cx));
        }
        if let Some(sheet) = &self.rename {
            sheet
                .input
                .update(cx, |input, cx| input.set_style(field_style(&p), cx));
        }
        if let Some(sheet) = &self.unlock {
            sheet
                .input
                .update(cx, |input, cx| input.set_style(field_style(&p), cx));
        }
        if let Some(sheet) = &self.passcode {
            sheet
                .new
                .update(cx, |input, cx| input.set_style(field_style(&p), cx));
            sheet
                .confirmation
                .update(cx, |input, cx| input.set_style(field_style(&p), cx));
            if let Some(current) = &sheet.current {
                current.update(cx, |input, cx| input.set_style(field_style(&p), cx));
            }
        }
        if let Some(picker) = &self.picker {
            picker.view.update(cx, |view, cx| view.set_palette(p, cx));
        }
        let create = self
            .create
            .as_ref()
            .map(|sheet| self.render_create(sheet, &p, cx));
        let rename = self
            .rename
            .as_ref()
            .map(|sheet| self.render_rename(sheet, &p, cx));
        let unlock = self
            .unlock
            .as_ref()
            .map(|sheet| self.render_unlock(sheet, &p, cx));
        let passcode = self
            .passcode
            .as_ref()
            .map(|sheet| self.render_passcode(sheet, &p, cx));
        let picker = self.picker.as_ref().map(|picker| {
            div()
                .id("icon-picker-layer")
                .absolute()
                .inset_0()
                .occlude()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|layer, _, _, cx| {
                        layer.picker = None;
                        cx.notify();
                    }),
                )
                .child(picker.view.clone())
        });
        deferred(
            div()
                .id("people-layer")
                .absolute()
                .inset_0()
                .children(create)
                .children(rename)
                .children(unlock)
                .children(passcode)
                .children(picker),
        )
        .with_priority(3)
        .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_icon_action_matches_place() {
        let sidebar = picker_actions(ProfilePlace::Sidebar, None);
        assert_eq!(sidebar[0].icon, Some("circle.fill"));
        assert!(sidebar[0].primary);
        let settings = picker_actions(ProfilePlace::Settings, Some("🏠"));
        assert_eq!(settings[0].icon, Some("textformat"));
        assert!(!settings[0].primary);
        assert_eq!(settings[0].choice, None);
    }
}
