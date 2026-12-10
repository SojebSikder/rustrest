use crate::APP_NAME;
use crate::app::{Rustrest, WorkspaceContent};
use crate::http_client::HttpMethod;
use crate::message::{Message, MultilineFieldKind, ResizeKind};
use crate::ui::context_menu::{FieldTarget, with_context_menu};
use crate::ui::tokens::{
    RADIUS_MD, SPACE_SM, SPACE_XL, TEXT_BASE, TEXT_TITLE, primary_button, secondary_button,
    semibold, success_button,
};
use crate::ui::undo;
use crate::ui::unsaved::{tab_is_unsaved, unsaved_dot};
use iced::widget::{
    Id, Space, button, column, container, mouse_area, row, scrollable, text, text_input,
};
use iced::{Alignment, Element, Length};

/// id of the horizontally-scrolling tab strip, used to snap it to the newest tab whenever one is added
pub fn tab_bar_scroll_id() -> Id {
    Id::new("tab-bar-scroll")
}

/// the getting-started content, shown when no tabs are open and in the
/// Help > Show Welcome tab.
fn render_welcome<'a>() -> Element<'a, Message> {
    column![
        iced::widget::text(format!("Welcome to {}", APP_NAME))
            .size(TEXT_TITLE)
            .font(semibold()),
        iced::widget::text("Create a new request or collection to get started.")
            .size(TEXT_BASE)
            .color(crate::theme::colors().text_muted),
        row![
            button(text("New Request").size(TEXT_BASE))
                .on_press(Message::ShowNewTabMenu)
                .style(success_button)
                .padding([8, 16]),
            button(text("New Collection").size(TEXT_BASE))
                .on_press(Message::CreateNewCollectionPressed)
                .style(primary_button)
                .padding([8, 16]),
            button(text("New Terminal").size(TEXT_BASE))
                .on_press(Message::NewTerminalTabPressed)
                .style(secondary_button)
                .padding([8, 16]),
        ]
        .spacing(SPACE_SM),
    ]
    .spacing(SPACE_SM)
    .align_x(Alignment::Center)
    .into()
}

pub fn render_workbench(app: &Rustrest) -> Element<'_, Message> {
    let env_selector = super::sidebar::render_env_selector(app);

    if app.tabs.is_empty() {
        let empty_state = render_welcome();

        return column![
            row![Space::new().width(Length::Fill), env_selector].align_y(Alignment::Center),
            container(empty_state)
                .width(Length::Fill)
                .height(Length::Fill)
                .padding(SPACE_XL)
                .align_x(Alignment::Center)
                .align_y(Alignment::Center),
        ]
        .spacing(SPACE_SM)
        .height(Length::Fill)
        .into();
    }

    let mut tab_bar = row![].spacing(SPACE_SM).align_y(Alignment::Center);

    for (idx, tab_state) in app.tabs.iter().enumerate() {
        let is_active = idx == app.active_tab_index;
        let tab = &tab_state.tab;

        let prefix_badge: Element<'_, Message> = match &tab_state.content {
            WorkspaceContent::HttpRequest => {
                let method_str = match &tab.method {
                    HttpMethod::Custom(c) if c.trim().is_empty() => "CUSTOM".to_string(),
                    HttpMethod::Custom(c) => c.to_uppercase(),
                    other => format!("{}", other),
                };
                crate::ui::badge::method_badge(&method_str, None)
            }
            WorkspaceContent::CollectionRoot { .. } => text("").size(11).into(),
            WorkspaceContent::Terminal { .. } => text(">_").size(11).into(),
            WorkspaceContent::RemoteFile { .. } => text("REMOTE").size(10).into(),
            WorkspaceContent::Plugin { .. } => text("EXT").size(10).into(),
            WorkspaceContent::PluginManager => text("PLUGINS").size(10).into(),
            WorkspaceContent::ReleaseNotes(_) => text("DOCS").size(10).into(),
            WorkspaceContent::Welcome => text("").size(11).into(),
            WorkspaceContent::Folder(_) => text("DIR").size(10).into(),
            WorkspaceContent::WebSocket(_) => text("WS").size(11).into(),
            WorkspaceContent::GraphQl(_) => text("GQL").size(11).into(),
            WorkspaceContent::Grpc(_) => text("gRPC").size(11).into(),
        };

        let tab_content: Element<Message> = if tab_state.is_editing_name {
            mouse_area(with_context_menu(
                undo::input(
                    text_input("", &tab.name)
                        .on_input(move |txt| Message::TabNameChanged(idx, txt))
                        .on_submit(Message::TabNameSave(idx))
                        .size(TEXT_BASE)
                        .style(crate::ui::tokens::input_style)
                        .width(Length::Fixed(100.0)),
                    &tab.name,
                ),
                Message::ShowTextFieldContextMenu(FieldTarget::TabName(idx), tab.name.clone()),
            ))
            .on_enter(Message::TabRenameInputHover(true))
            .on_exit(Message::TabRenameInputHover(false))
            .into()
        } else {
            let name = text(&tab.name).size(TEXT_BASE);
            mouse_area(name)
                .on_press(Message::TabNameDoubleClick(idx))
                .interaction(iced::mouse::Interaction::Pointer)
                .into()
        };

        let mut tab_row = row![prefix_badge, tab_content]
            .spacing(6)
            .align_y(Alignment::Center);

        if tab_is_unsaved(app, tab_state) {
            tab_row = tab_row.push(unsaved_dot());
        }

        tab_row = tab_row.push(
            button("×")
                .on_press(Message::CloseTabPressed(idx))
                .padding(2)
                .style(button::text),
        );

        // a plain container so the outer mouse_area's on_press
        // still sees the mouse-down and can arm a drag - buttons only report
        // clicks on release, which is too late to catch the drag motion
        let tab_surface = container(tab_row)
            .padding([6, 12])
            .style(move |theme: &iced::Theme| {
                let colors = crate::theme::colors();
                match (is_active, colors.tab_active_background) {
                    // themes: the active tab takes the editor's surface with an accent outline, instead of a fill
                    (true, Some(active_bg)) => container::Style {
                        background: Some(active_bg.into()),
                        text_color: Some(colors.text),
                        border: iced::Border {
                            color: colors.text_accent,
                            width: 1.0,
                            radius: RADIUS_MD.into(),
                        },
                        ..Default::default()
                    },
                    (true, None) => container::Style {
                        background: Some(theme.palette().primary.into()),
                        text_color: Some(theme.palette().background),
                        border: iced::Border {
                            radius: RADIUS_MD.into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    },
                    (false, _) => container::Style {
                        background: Some(colors.tab_inactive_background.into()),
                        border: iced::Border {
                            radius: RADIUS_MD.into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    },
                }
            });

        let tab_element = mouse_area(tab_surface)
            .on_press(Message::TabDragStarted(idx))
            .on_enter(Message::TabDragEntered(idx))
            .interaction(iced::mouse::Interaction::Pointer);

        tab_bar = tab_bar.push(tab_element);
    }

    let add_tab_btn = button(text("+").size(14))
        .on_press(Message::ShowNewTabMenu)
        .padding([4, 10])
        .style(secondary_button);

    tab_bar = tab_bar.push(add_tab_btn);

    // tabs scroll horizontally within their own lane so a growing tab count
    // never squeezes or overlaps the fixed-width env selector on the right
    let tabs_scroll = scrollable(tab_bar)
        .direction(scrollable::Direction::Horizontal(
            scrollable::Scrollbar::new().width(4).scroller_width(4),
        ))
        .width(Length::Fill)
        .id(tab_bar_scroll_id());

    let tab_bar_row = row![tabs_scroll, env_selector]
        .spacing(10)
        .align_y(Alignment::Center);

    let active_tab_state = &app.tabs[app.active_tab_index];

    // the variables the active tab's fields complete and resolve on hover
    let collection_vars = active_tab_state
        .tab
        .collection_id
        .and_then(|c_id| app.collections.iter().find(|c| c.id == c_id))
        .map(|c| c.get_native_variables())
        .unwrap_or_default();
    let env_vars = app
        .env
        .active_env_index
        .and_then(|i| app.env.environments.get(i))
        .map_or(&[][..], |e| e.variables.as_slice());

    crate::ui::var_assist::publish_scope(&app.env.globals, &collection_vars, env_vars);

    // collection root UI, routed into the active workspace window
    let tab_view: Element<Message> = match &active_tab_state.content {
        WorkspaceContent::HttpRequest => active_tab_state.tab.view(
            Message::ActiveTabMessage,
            Message::SendPressed,
            app.layout.request_pane_height,
            Message::ResizeDragStarted(ResizeKind::RequestPane),
            move |kind: MultilineFieldKind| app.layout.multiline_height(kind),
            move |kind: MultilineFieldKind| {
                Message::ResizeDragStarted(ResizeKind::MultilineField(kind))
            },
            app.spinner_tick,
            &app.theme.active.iced,
            app.settings.show_form_data_content_type,
        ),

        WorkspaceContent::CollectionRoot {
            collection_id,
            collection_name,
            active_sub_tab,
            docs,
            settings,
        } => super::collection_viewer::render_collection_root(
            active_tab_state.tab.id,
            *collection_id,
            collection_name,
            active_sub_tab,
            docs.as_deref(),
            settings.as_deref(),
            app,
        ),

        WorkspaceContent::Folder(state) => {
            super::collection_viewer::render_folder_root(&active_tab_state.tab.name, state, app)
        }

        WorkspaceContent::Terminal {
            terminal_id,
            widget_id,
        } => match app.terminal.terminal_manager.get(*terminal_id) {
            Some(session) => {
                super::terminal_view::TerminalView::show(session, *terminal_id, widget_id.clone())
            }
            None => container(text("Terminal session closed"))
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(Alignment::Center)
                .align_y(Alignment::Center)
                .into(),
        },

        WorkspaceContent::RemoteFile {
            path,
            contents,
            dirty,
            ..
        } => {
            let tab_id = active_tab_state.tab.id;
            let header = row![
                text(path.clone()).size(TEXT_BASE).width(Length::Fill),
                button(text(if *dirty { "Save*" } else { "Save" }).size(TEXT_BASE))
                    .on_press(Message::RemoteFileSavePressed(tab_id))
                    .padding([6, 14])
                    .style(primary_button),
            ]
            .spacing(SPACE_SM)
            .align_y(Alignment::Center);

            let editor = iced::widget::text_editor(contents)
                .placeholder("(empty file)")
                .padding(8)
                .height(Length::Fill)
                .on_action(move |action| Message::RemoteFileContentChanged(tab_id, action));
            let editor = undo::editor(editor, contents);

            column![header, editor]
                .spacing(8)
                .height(Length::Fill)
                .into()
        }

        WorkspaceContent::Plugin {
            plugin_id,
            panel_id,
        } => {
            let tree = app
                .plugins
                .plugin_panel_state
                .get(&(plugin_id.clone(), panel_id.clone()));
            super::plugin_panel::render_plugin_panel(
                plugin_id,
                panel_id,
                tree,
                super::plugin_panel::RenderEnv::new(
                    &app.plugins.markdown_cache,
                    &app.theme.active.iced,
                ),
            )
        }

        WorkspaceContent::PluginManager => super::plugin_manager::render_plugin_manager_tab(app),
        WorkspaceContent::ReleaseNotes(state) => super::release_notes::render_release_notes_tab(
            state,
            &app.theme.active.iced,
            app.spinner_tick,
        ),
        WorkspaceContent::Welcome => container(render_welcome())
            .width(Length::Fill)
            .height(Length::Fill)
            .padding(SPACE_XL)
            .align_x(Alignment::Center)
            .align_y(Alignment::Center)
            .into(),

        WorkspaceContent::WebSocket(state) => super::tab::ws::view(
            state,
            active_tab_state.tab.id,
            Message::ActiveWsMessage,
            app.layout.request_pane_height,
            Message::ResizeDragStarted(ResizeKind::RequestPane),
        ),
        WorkspaceContent::GraphQl(state) => super::tab::graphql::view(
            state,
            active_tab_state.tab.id,
            Message::ActiveGraphQlMessage,
            app.layout.request_pane_height,
            Message::ResizeDragStarted(ResizeKind::RequestPane),
            move |kind: MultilineFieldKind| app.layout.multiline_height(kind),
            move |kind: MultilineFieldKind| {
                Message::ResizeDragStarted(ResizeKind::MultilineField(kind))
            },
        ),
        WorkspaceContent::Grpc(state) => super::tab::grpc::view(
            state,
            active_tab_state.tab.id,
            Message::ActiveGrpcMessage,
            app.layout.request_pane_height,
            Message::ResizeDragStarted(ResizeKind::RequestPane),
            move |kind: MultilineFieldKind| app.layout.multiline_height(kind),
            move |kind: MultilineFieldKind| {
                Message::ResizeDragStarted(ResizeKind::MultilineField(kind))
            },
        ),
    };

    column![tab_bar_row, tab_view].spacing(SPACE_XL).into()
}
