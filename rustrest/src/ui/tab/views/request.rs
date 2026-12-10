use super::super::Tab;
use super::super::components::{kv_editor_pane, kv_rows, kv_rows_scrollable, path_variables_pane};
use super::super::messages::{TabMessage, ValueField};
use super::super::types::{BodyType, RawType, RequestSubTab, ScriptTab};
use crate::http_client::HttpMethod;
use crate::message::{KvValueField, MultilineFieldKind};
use crate::ui::context_menu::{TabFieldTarget, with_context_menu};
use crate::ui::multiline_input::{highlighted_multiline_input, multiline_input};
use crate::ui::script_editor::script_editor;
use crate::ui::tokens::{
    SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XL, TEXT_BASE, TEXT_BODY, danger_button, editor_surface,
    primary_button, secondary_button, semibold, subtab_style,
};
use crate::ui::undo;
use crate::ui::var_assist::var_input;
use iced::widget::{Space, button, column, container, pick_list, radio, row, text, text_input};
use iced::{Alignment, Element, Font, Length};

pub fn render_request_bar<'a, Message>(
    tab: &'a Tab,
    wrap_msg: impl Fn(TabMessage) -> Message + Copy + 'static,
    on_send: Message,
) -> Element<'a, Message>
where
    Message: Clone + 'static,
{
    #[derive(Debug, Clone, PartialEq, Eq)]
    enum MethodChoice {
        Standard(HttpMethod),
        CustomOption,
    }

    impl std::fmt::Display for MethodChoice {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            match self {
                MethodChoice::Standard(m) => write!(f, "{}", m),
                MethodChoice::CustomOption => write!(f, "CUSTOM"),
            }
        }
    }

    let current_choice = match &tab.method {
        HttpMethod::Custom(_) => MethodChoice::CustomOption,
        other => MethodChoice::Standard(other.clone()),
    };

    let method_picker = pick_list(
        vec![
            MethodChoice::Standard(HttpMethod::GET),
            MethodChoice::Standard(HttpMethod::POST),
            MethodChoice::Standard(HttpMethod::PUT),
            MethodChoice::Standard(HttpMethod::DELETE),
            MethodChoice::Standard(HttpMethod::PATCH),
            MethodChoice::Standard(HttpMethod::HEAD),
            MethodChoice::Standard(HttpMethod::OPTIONS),
            MethodChoice::CustomOption,
        ],
        Some(current_choice),
        move |choice| match choice {
            MethodChoice::Standard(m) => wrap_msg(TabMessage::MethodChanged(m)),
            MethodChoice::CustomOption => wrap_msg(TabMessage::MethodChanged(HttpMethod::Custom(
                "".to_string(),
            ))),
        },
    )
    .padding([8, 12]);

    let mut request_row = row![method_picker].spacing(8).align_y(Alignment::Center);

    if let HttpMethod::Custom(custom_val) = &tab.method {
        let custom_method_input = with_context_menu(
            undo::input(
                text_input("PURGE", custom_val)
                    .on_input(move |text| {
                        wrap_msg(TabMessage::MethodChanged(HttpMethod::Custom(text)))
                    })
                    .width(Length::Fixed(100.0))
                    .padding([8, 12]),
                custom_val,
            ),
            wrap_msg(TabMessage::ShowFieldContextMenu(
                TabFieldTarget::CustomMethod,
                custom_val.clone(),
            )),
        );

        request_row = request_row.push(custom_method_input);
    }

    let mut url_field = var_input("https://api.example.com/v1/resource", &tab.url)
        .on_input(move |u| wrap_msg(TabMessage::UrlChanged(u)))
        .path_variables(&tab.path_variables)
        .padding([8, 12])
        .width(Length::Fill);
    // Enter in the URL bar sends, like clicking Send
    if !tab.is_loading {
        url_field = url_field.on_submit(on_send.clone());
    }
    let url_input = with_context_menu(
        url_field,
        wrap_msg(TabMessage::ShowFieldContextMenu(
            TabFieldTarget::Url,
            tab.url.clone(),
        )),
    );

    let send_btn = if tab.is_loading {
        button(text("Cancel").size(TEXT_BASE).font(semibold()))
            .on_press(wrap_msg(TabMessage::CancelRequest))
            .style(danger_button)
            .padding([8, 18])
    } else {
        button(text("Send").size(TEXT_BASE).font(semibold()))
            .on_press(on_send)
            .style(primary_button)
            .padding([8, 20])
    };

    let code_btn = crate::ui::tooltip::with_tooltip(
        button(text("</>").size(TEXT_BASE).font(Font::MONOSPACE))
            .on_press(wrap_msg(TabMessage::GenerateCode))
            .style(secondary_button)
            .padding([8, 12]),
        "Generate code (cURL, ...)",
        iced::widget::tooltip::Position::Bottom,
    );

    request_row
        .push(url_input)
        .push(code_btn)
        .push(send_btn)
        .into()
}

#[allow(clippy::too_many_arguments)]
pub fn render_configuration_pane<'a, Message>(
    tab: &'a Tab,
    wrap_msg: impl Fn(TabMessage) -> Message + Copy + 'static,
    multiline_height: impl Fn(MultilineFieldKind) -> f32 + Copy + 'a,
    on_multiline_resize_start: impl Fn(MultilineFieldKind) -> Message + Copy + 'a,
    spinner_tick: u64,
    theme: &iced::Theme,
    show_form_data_content_type: bool,
) -> Element<'a, Message>
where
    Message: Clone + 'static,
{
    let tab_id = tab.id;
    let mut sub_tab_bar = row![].spacing(SPACE_SM).align_y(Alignment::Center);
    for variant in RequestSubTab::ALL.iter() {
        let is_sub_active = tab.active_sub_tab == *variant;
        let variant_clone = *variant;
        let sub_btn = button(text(variant.name()).size(TEXT_BODY))
            .padding([5, 12])
            .style(subtab_style(is_sub_active));

        let sub_btn = if is_sub_active {
            sub_btn
        } else {
            sub_btn.on_press(wrap_msg(TabMessage::SubTabSelected(variant_clone)))
        };
        sub_tab_bar = sub_tab_bar.push(sub_btn);
    }

    let inner_input_field: Element<Message> = match tab.active_sub_tab {
        RequestSubTab::Params => {
            let query_params = kv_rows(
                &tab.request_params,
                &tab.request_params_values,
                "Add Param",
                move |i, kv| wrap_msg(TabMessage::ParamRowChanged(i, kv)),
                move |i, action| {
                    wrap_msg(TabMessage::ValueEditorAction(ValueField::Param, i, action))
                },
                wrap_msg(TabMessage::AddParamRow),
                move |i| wrap_msg(TabMessage::RemoveParamRow(i)),
                move |i, v| {
                    wrap_msg(TabMessage::ShowFieldContextMenu(
                        TabFieldTarget::ParamKey(i),
                        v,
                    ))
                },
                move |i, v| {
                    wrap_msg(TabMessage::ShowFieldContextMenu(
                        TabFieldTarget::ParamValue(i),
                        v,
                    ))
                },
                tab_id,
                KvValueField::Param,
                multiline_height,
                on_multiline_resize_start,
            );

            let content: Element<Message> = if tab.path_variables.is_empty() {
                query_params
            } else {
                column![
                    text("Query Params").size(TEXT_BODY).font(semibold()),
                    query_params,
                    text("Path Variables").size(TEXT_BODY).font(semibold()),
                    path_variables_pane(
                        &tab.path_variables,
                        &tab.path_variables_values,
                        move |i, action| wrap_msg(TabMessage::ValueEditorAction(
                            ValueField::PathVariable,
                            i,
                            action
                        )),
                        move |i, v| wrap_msg(TabMessage::ShowFieldContextMenu(
                            TabFieldTarget::PathVariableValue(i),
                            v,
                        )),
                        tab_id,
                        multiline_height,
                        on_multiline_resize_start,
                    ),
                ]
                .spacing(SPACE_SM)
                .into()
            };
            kv_rows_scrollable(content, tab_id)
        }
        RequestSubTab::Headers => kv_editor_pane(
            &tab.request_headers,
            &tab.request_headers_values,
            "Add Header",
            move |i, kv| wrap_msg(TabMessage::HeaderRowChanged(i, kv)),
            move |i, action| wrap_msg(TabMessage::ValueEditorAction(ValueField::Header, i, action)),
            wrap_msg(TabMessage::AddHeaderRow),
            move |i| wrap_msg(TabMessage::RemoveHeaderRow(i)),
            move |i, v| {
                wrap_msg(TabMessage::ShowFieldContextMenu(
                    TabFieldTarget::HeaderKey(i),
                    v,
                ))
            },
            move |i, v| {
                wrap_msg(TabMessage::ShowFieldContextMenu(
                    TabFieldTarget::HeaderValue(i),
                    v,
                ))
            },
            tab_id,
            KvValueField::Header,
            multiline_height,
            on_multiline_resize_start,
        ),
        RequestSubTab::Cookies => kv_editor_pane(
            &tab.request_cookies,
            &tab.request_cookies_values,
            "Add Cookie",
            move |i, kv| wrap_msg(TabMessage::CookieRowChanged(i, kv)),
            move |i, action| wrap_msg(TabMessage::ValueEditorAction(ValueField::Cookie, i, action)),
            wrap_msg(TabMessage::AddCookieRow),
            move |i| wrap_msg(TabMessage::RemoveCookieRow(i)),
            move |i, v| {
                wrap_msg(TabMessage::ShowFieldContextMenu(
                    TabFieldTarget::CookieKey(i),
                    v,
                ))
            },
            move |i, v| {
                wrap_msg(TabMessage::ShowFieldContextMenu(
                    TabFieldTarget::CookieValue(i),
                    v,
                ))
            },
            tab_id,
            KvValueField::Cookie,
            multiline_height,
            on_multiline_resize_start,
        ),
        RequestSubTab::Auth => super::auth::render_auth_pane(
            tab,
            wrap_msg,
            multiline_height,
            on_multiline_resize_start,
            spinner_tick,
        ),

        RequestSubTab::Body => {
            let mut radio_bar = row![].spacing(SPACE_LG).align_y(Alignment::Center);
            for variant in BodyType::ALL.iter() {
                let radio_btn = radio(variant.label(), *variant, Some(tab.body_type), move |b| {
                    wrap_msg(TabMessage::BodyTypeChanged(b))
                });
                radio_bar = radio_bar.push(radio_btn);
            }

            let body_input: Element<Message> = match tab.body_type {
                BodyType::None => text("This request does not have a body payload.")
                    .color(crate::theme::colors().text_muted)
                    .into(),

                BodyType::FormData => super::super::components::form_data_editor_pane(
                    &tab.body_form_data,
                    &tab.body_form_data_values,
                    move |i, row| wrap_msg(TabMessage::FormDataRowChanged(i, row)),
                    move |i, action| {
                        wrap_msg(TabMessage::ValueEditorAction(
                            ValueField::FormData,
                            i,
                            action,
                        ))
                    },
                    move |i, t| wrap_msg(TabMessage::FormDataRowTypeChanged(i, t)),
                    move |i| wrap_msg(TabMessage::SelectFormDataFile(i)),
                    wrap_msg(TabMessage::AddFormDataRow),
                    move |i| wrap_msg(TabMessage::RemoveFormDataRow(i)),
                    move |i, v| {
                        wrap_msg(TabMessage::ShowFieldContextMenu(
                            TabFieldTarget::FormDataKey(i),
                            v,
                        ))
                    },
                    move |i, v| {
                        wrap_msg(TabMessage::ShowFieldContextMenu(
                            TabFieldTarget::FormDataValue(i),
                            v,
                        ))
                    },
                    tab_id,
                    multiline_height,
                    on_multiline_resize_start,
                    show_form_data_content_type,
                    wrap_msg(TabMessage::ToggleFormDataContentType),
                ),

                BodyType::XWwwFormUrlencoded => kv_editor_pane(
                    &tab.body_urlencoded,
                    &tab.body_urlencoded_values,
                    "Add URL Encoded Pair",
                    move |i, kv| wrap_msg(TabMessage::UrlencodedRowChanged(i, kv)),
                    move |i, action| {
                        wrap_msg(TabMessage::ValueEditorAction(
                            ValueField::Urlencoded,
                            i,
                            action,
                        ))
                    },
                    wrap_msg(TabMessage::AddUrlencodedRow),
                    move |i| wrap_msg(TabMessage::RemoveUrlencodedRow(i)),
                    move |i, v| {
                        wrap_msg(TabMessage::ShowFieldContextMenu(
                            TabFieldTarget::UrlencodedKey(i),
                            v,
                        ))
                    },
                    move |i, v| {
                        wrap_msg(TabMessage::ShowFieldContextMenu(
                            TabFieldTarget::UrlencodedValue(i),
                            v,
                        ))
                    },
                    tab_id,
                    KvValueField::Urlencoded,
                    multiline_height,
                    on_multiline_resize_start,
                ),

                BodyType::Raw => {
                    let raw_dropdown = pick_list(&RawType::ALL[..], Some(tab.raw_type), move |t| {
                        wrap_msg(TabMessage::RawTypeChanged(t))
                    })
                    .padding([4, 10]);

                    let mut raw_toolbar = row![raw_dropdown]
                        .spacing(SPACE_MD)
                        .align_y(Alignment::Center);
                    if tab.raw_type == RawType::Json {
                        raw_toolbar = raw_toolbar.push(Space::new().width(Length::Fill)).push(
                            crate::ui::tooltip::with_tooltip(
                                button(text("Beautify").size(TEXT_BODY))
                                    .padding([4, 10])
                                    .style(secondary_button)
                                    .on_press(wrap_msg(TabMessage::BeautifyBody)),
                                "Format the JSON body",
                                iced::widget::tooltip::Position::Bottom,
                            ),
                        );
                    }

                    let editor = highlighted_multiline_input(
                        "",
                        &tab.request_body,
                        10,
                        multiline_height(MultilineFieldKind::RawBody(tab_id)),
                        tab.raw_type.syntax(),
                        move |action| wrap_msg(TabMessage::BodyChanged(action)),
                        wrap_msg(TabMessage::ShowFieldContextMenu(
                            TabFieldTarget::BodyEditor,
                            tab.request_body
                                .selection()
                                .unwrap_or_else(|| tab.request_body.text()),
                        )),
                        on_multiline_resize_start(MultilineFieldKind::RawBody(tab_id)),
                    );

                    column![raw_toolbar, container(editor).style(editor_surface)]
                        .spacing(SPACE_MD)
                        .into()
                }

                BodyType::GraphQl => {
                    let query_editor = multiline_input(
                        "query { ... }",
                        &tab.graphql_query,
                        10,
                        multiline_height(MultilineFieldKind::GraphQlQuery(tab_id)),
                        move |action| wrap_msg(TabMessage::GraphQlQueryAction(action)),
                        wrap_msg(TabMessage::ShowFieldContextMenu(
                            TabFieldTarget::GraphQlQueryEditor,
                            tab.graphql_query
                                .selection()
                                .unwrap_or_else(|| tab.graphql_query.text()),
                        )),
                        on_multiline_resize_start(MultilineFieldKind::GraphQlQuery(tab_id)),
                    );

                    let variables_editor = multiline_input(
                        "{}",
                        &tab.graphql_variables,
                        10,
                        multiline_height(MultilineFieldKind::GraphQlVariables(tab_id)),
                        move |action| wrap_msg(TabMessage::GraphQlVariablesAction(action)),
                        wrap_msg(TabMessage::ShowFieldContextMenu(
                            TabFieldTarget::GraphQlVariablesEditor,
                            tab.graphql_variables
                                .selection()
                                .unwrap_or_else(|| tab.graphql_variables.text()),
                        )),
                        on_multiline_resize_start(MultilineFieldKind::GraphQlVariables(tab_id)),
                    );

                    let query_pane = column![
                        text("Query").size(TEXT_BODY),
                        container(query_editor).style(editor_surface),
                    ]
                    .spacing(SPACE_SM)
                    .width(Length::FillPortion(3));

                    let variables_pane = column![
                        text("Variables (JSON)").size(TEXT_BODY),
                        container(variables_editor).style(editor_surface),
                    ]
                    .spacing(SPACE_SM)
                    .width(Length::FillPortion(2));

                    row![query_pane, variables_pane].spacing(SPACE_LG).into()
                }

                BodyType::Binary => {
                    let select_file_btn = button(text("Select File").size(TEXT_BASE))
                        .padding([7, 16])
                        .style(secondary_button)
                        .on_press(wrap_msg(TabMessage::SelectBinaryFile));

                    let file_info = if let Some(path) = &tab.binary_file_path {
                        text(format!("Selected file: {}", path))
                    } else {
                        text("No file selected").color(crate::theme::colors().text_muted)
                    };

                    container(
                        row![select_file_btn, file_info]
                            .spacing(SPACE_LG)
                            .align_y(Alignment::Center),
                    )
                    .padding(SPACE_XL)
                    .style(editor_surface)
                    .width(Length::Fill)
                    .into()
                }
            };

            column![radio_bar, body_input].spacing(SPACE_MD).into()
        }

        RequestSubTab::Docs => {
            use crate::ui::docs_view::{DocsMode, markdown_doc_view, mode_bar};
            column![
                mode_bar(
                    tab.docs.mode,
                    &[DocsMode::Edit, DocsMode::Preview],
                    move |m| { wrap_msg(TabMessage::DocsModeSelected(m)) }
                ),
                markdown_doc_view(
                    &tab.docs,
                    theme,
                    move |action| wrap_msg(TabMessage::DocsAction(action)),
                    move |uri| wrap_msg(TabMessage::DocsLinkClicked(uri)),
                    move |field, value| {
                        let target = match field {
                            crate::ui::docs_view::DocsField::Editor => TabFieldTarget::DocsEditor,
                            crate::ui::docs_view::DocsField::Preview => TabFieldTarget::DocsPreview,
                        };
                        wrap_msg(TabMessage::ShowFieldContextMenu(target, value))
                    },
                ),
            ]
            .spacing(SPACE_MD)
            .height(Length::Fill)
            .into()
        }

        RequestSubTab::Scripts => {
            let mut radio_bar = row![].spacing(SPACE_LG).align_y(Alignment::Center);
            for variant in ScriptTab::ALL.iter() {
                let radio_btn = radio(variant.label(), *variant, Some(tab.script_tab), move |s| {
                    wrap_msg(TabMessage::ScriptTabChanged(s))
                });
                radio_bar = radio_bar.push(radio_btn);
            }

            let script_input = match tab.script_tab {
                ScriptTab::PreRequest => script_editor(
                    &tab.pre_request_script,
                    move |action| wrap_msg(TabMessage::PreRequestScriptChanged(action)),
                    wrap_msg(TabMessage::ShowFieldContextMenu(
                        TabFieldTarget::PreRequestScriptEditor,
                        tab.pre_request_script.selection_or_text(),
                    )),
                ),
                ScriptTab::PostResponse => script_editor(
                    &tab.post_response_script,
                    move |action| wrap_msg(TabMessage::PostResponseScriptChanged(action)),
                    wrap_msg(TabMessage::ShowFieldContextMenu(
                        TabFieldTarget::PostResponseScriptEditor,
                        tab.post_response_script.selection_or_text(),
                    )),
                ),
            };

            column![radio_bar, script_input]
                .spacing(SPACE_MD)
                .height(Length::Fill)
                .into()
        }
    };

    column![sub_tab_bar, inner_input_field]
        .spacing(SPACE_MD)
        .into()
}
