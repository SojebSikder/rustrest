use super::super::Tab;
use super::super::messages::TabMessage;
use super::super::types::{ResponseMode, ResponseSubTab, ResponseView, SavedResponse};
use crate::ui::context_menu::{TabFieldTarget, with_context_menu};
use crate::ui::tokens::{
    RADIUS_MD, RADIUS_SM, SPACE_LG, SPACE_MD, SPACE_SM, TEXT_BASE, TEXT_BODY, TEXT_SMALL,
    TEXT_SUBTITLE, chip, editor_surface, icon_button, primary_button, secondary_button, semibold,
    subtab_style,
};
use iced::widget::text::Wrapping;
use iced::widget::{
    Space, button, column, container, pick_list, responsive, row, scrollable, stack, text,
    text_editor,
};
use iced::{Alignment, Element, Font, Length};
use std::collections::HashMap;

const RESPONSE_BODY_FONT_SIZE: f32 = crate::ui::tokens::CODE_TEXT.size;
const RESPONSE_BODY_LINE_HEIGHT: f32 = crate::ui::tab::response_scroll::LINE_HEIGHT;
const RESPONSE_BODY_PADDING: f32 = crate::ui::tab::response_scroll::PADDING;
const FOLD_GUTTER_WIDTH: f32 = 18.0;

/// '▾/▸' column beside the response body, for the rows currently in view.
fn fold_gutter<'a, Message>(
    tab: &'a Tab,
    viewport_height: f32,
    offset: f32,
    wrap_msg: impl Fn(TabMessage) -> Message + Copy + 'static,
) -> Element<'a, Message>
where
    Message: Clone + 'static,
{
    // first row whose top edge is inside the viewport, and the last row that
    // starts before its bottom edge
    let first = ((offset - RESPONSE_BODY_PADDING) / RESPONSE_BODY_LINE_HEIGHT)
        .ceil()
        .max(0.0) as usize;
    let last = ((offset - RESPONSE_BODY_PADDING + viewport_height) / RESPONSE_BODY_LINE_HEIGHT)
        .floor()
        .max(0.0) as usize;

    let mut gutter = column![].width(Length::Fixed(FOLD_GUTTER_WIDTH));
    let mut gap = RESPONSE_BODY_PADDING + first as f32 * RESPONSE_BODY_LINE_HEIGHT - offset;
    let rows = tab.response_fold.display_lines();

    for dl in rows.iter().take(last + 1).skip(first) {
        if !dl.foldable {
            gap += RESPONSE_BODY_LINE_HEIGHT;
            continue;
        }
        if gap > 0.0 {
            gutter = gutter.push(Space::new().height(Length::Fixed(gap)));
            gap = 0.0;
        }
        let icon = if dl.collapsed { "▶" } else { "▼" };
        gutter = gutter.push(
            button(
                container(text(icon).size(9).color(crate::theme::colors().text_muted))
                    .center(Length::Fill),
            )
            .padding(0)
            .width(Length::Fixed(FOLD_GUTTER_WIDTH))
            .height(Length::Fixed(RESPONSE_BODY_LINE_HEIGHT))
            .style(button::text)
            .on_press(wrap_msg(TabMessage::ToggleResponseFold(dl.line))),
        );
    }
    // the last row may hang off the bottom
    container(gutter)
        .width(Length::Fixed(FOLD_GUTTER_WIDTH))
        .height(Length::Fill)
        .clip(true)
        .into()
}

/// estimated pixel width of the widest line in the response body; errs a bit
/// wide since monospace advance varies by platform font (~0.55-0.6em)
fn response_body_content_width(tab: &Tab) -> f32 {
    // cached on the fold state. scanning the editor's lines here walked the
    // whole body on every frame
    let longest = tab.response_fold.max_line_chars();

    // extra space for the editor's padding and the trailing cursor
    (longest + 4) as f32 * RESPONSE_BODY_FONT_SIZE * 0.62
}

pub fn render_response_pane<'a, Message>(
    tab: &'a Tab,
    wrap_msg: impl Fn(TabMessage) -> Message + Copy + 'static,
) -> Element<'a, Message>
where
    Message: Clone + 'static,
{
    stack![response_pane(tab, wrap_msg), priming_editor(tab)].into()
}

/// an invisible editor over `tab.response_editor_spare`, so that empty
/// content gets its first layout (font size and height) now, while that's
/// free. the next response body is pasted into it, and then only the lines in
/// view are ever laid out.
fn priming_editor<'a, Message>(tab: &'a Tab) -> Element<'a, Message>
where
    Message: Clone + 'static,
{
    text_editor(&tab.response_editor_spare)
        .font(crate::ui::tokens::CODE_TEXT.font)
        .size(RESPONSE_BODY_FONT_SIZE)
        .line_height(iced::widget::text::LineHeight::Absolute(
            RESPONSE_BODY_LINE_HEIGHT.into(),
        ))
        .padding(RESPONSE_BODY_PADDING)
        .wrapping(Wrapping::None)
        .width(1.0)
        .height(Length::Fixed(1.0))
        .style(|_, _| text_editor::Style {
            background: iced::Color::TRANSPARENT.into(),
            border: iced::Border::default(),
            placeholder: iced::Color::TRANSPARENT,
            value: iced::Color::TRANSPARENT,
            selection: iced::Color::TRANSPARENT,
        })
        .into()
}

fn response_pane<'a, Message>(
    tab: &'a Tab,
    wrap_msg: impl Fn(TabMessage) -> Message + Copy + 'static,
) -> Element<'a, Message>
where
    Message: Clone + 'static,
{
    let content = match tab
        .viewing_saved_response
        .and_then(|idx| tab.saved_responses.get(idx).map(|saved| (idx, saved)))
    {
        Some((idx, saved)) => render_saved_response(tab, idx, saved, wrap_msg),
        None => render_live_response(tab, wrap_msg),
    };

    // requests that belong to a collection get their saved responses
    if tab.collection_id.is_some() || tab.saved_responses.is_empty() {
        return content;
    }

    column![render_saved_responses_bar(tab, wrap_msg), content]
        .spacing(SPACE_MD)
        .height(Length::Fill)
        .into()
}

/// standalone-request fallback
fn render_saved_responses_bar<'a, Message>(
    tab: &'a Tab,
    wrap_msg: impl Fn(TabMessage) -> Message + Copy + 'static,
) -> Element<'a, Message>
where
    Message: Clone + 'static,
{
    let live_is_active = tab.viewing_saved_response.is_none();
    let mut live_btn = button(text("Live").size(TEXT_BODY)).padding([4, 10]);
    live_btn = if live_is_active {
        live_btn.style(primary_button)
    } else {
        live_btn
            .style(secondary_button)
            .on_press(wrap_msg(TabMessage::ViewSavedResponse(None)))
    };
    let mut bar = row![live_btn].spacing(SPACE_SM).align_y(Alignment::Center);

    for (index, saved) in tab.saved_responses.iter().enumerate() {
        let is_active = tab.viewing_saved_response == Some(index);
        let mut select_btn = button(text(&saved.name).size(TEXT_BODY)).padding([4, 10]);
        select_btn = if is_active {
            select_btn.style(primary_button)
        } else {
            select_btn
                .style(secondary_button)
                .on_press(wrap_msg(TabMessage::ViewSavedResponse(Some(index))))
        };

        let delete_btn = button(text("✕").size(TEXT_BODY))
            .padding([4, 6])
            .style(icon_button)
            .on_press(wrap_msg(TabMessage::DeleteSavedResponse(index)));

        bar = bar.push(
            row![select_btn, delete_btn]
                .spacing(2)
                .align_y(Alignment::Center),
        );
    }

    bar.into()
}

fn response_tab_bar<Message>(
    active: ResponseSubTab,
    wrap_msg: impl Fn(TabMessage) -> Message + Copy + 'static,
) -> Element<'static, Message>
where
    Message: Clone + 'static,
{
    let mut resp_tab_bar = row![].spacing(SPACE_SM).align_y(Alignment::Center);

    for variant in ResponseSubTab::ALL.iter() {
        let is_resp_active = active == *variant;
        let variant_clone = *variant;
        let resp_btn = button(text(variant.label()).size(TEXT_BODY))
            .padding([5, 12])
            .style(subtab_style(is_resp_active));

        let resp_btn = if is_resp_active {
            resp_btn
        } else {
            resp_btn.on_press(wrap_msg(TabMessage::ResponseSubTabSelected(variant_clone)))
        };
        resp_tab_bar = resp_tab_bar.push(resp_btn);
    }

    resp_tab_bar.into()
}

/// the Pretty / Raw / Preview tabs above the response body. Pretty comes
/// back in the format it was last left in (JSON, Hex or Base64).
fn response_mode_bar<Message>(
    tab: &Tab,
    wrap_msg: impl Fn(TabMessage) -> Message + Copy + 'static,
) -> Element<'static, Message>
where
    Message: Clone + 'static,
{
    let active = tab.response_view.mode();
    let mut bar = row![].spacing(SPACE_SM).align_y(Alignment::Center);
    for mode in ResponseMode::ALL {
        let is_active = mode == active;
        let mut btn = button(text(mode.label()).size(TEXT_BODY))
            .padding([5, 12])
            .style(subtab_style(is_active));
        if !is_active {
            let view = match mode {
                ResponseMode::Pretty => tab.response_pretty_format,
                ResponseMode::Raw => ResponseView::Raw,
                ResponseMode::Preview => ResponseView::Preview,
            };
            btn = btn.on_press(wrap_msg(TabMessage::ResponseViewChanged(view)));
        }
        bar = bar.push(btn);
    }
    bar.into()
}

fn status_color(status: u16) -> iced::Color {
    let colors = crate::theme::colors();
    if (200..300).contains(&status) {
        colors.success
    } else {
        colors.error
    }
}

fn build_cookie_table<'a, Message>(
    headers: &HashMap<String, String>,
    wrap_msg: impl Fn(TabMessage) -> Message + Copy + 'static,
) -> Element<'a, Message>
where
    Message: Clone + 'static,
{
    let cookie_header = headers
        .get("set-cookie")
        .or_else(|| headers.get("Set-Cookie"));

    let rows: Vec<(String, String)> = cookie_header
        .map(|cookie_header| {
            cookie_header
                .split(';')
                .filter_map(|cookie_kv| {
                    let parts: Vec<&str> = cookie_kv.splitn(2, '=').collect();
                    let key = parts.first().unwrap_or(&"").trim().to_string();
                    let val = parts.get(1).unwrap_or(&"").trim().to_string();
                    if key.is_empty() {
                        None
                    } else {
                        Some((key, val))
                    }
                })
                .collect()
        })
        .unwrap_or_default();

    build_kv_table(
        ("Name", "Value"),
        (2, 4),
        "No cookies returned in response headers.",
        rows,
        wrap_msg,
    )
}

fn build_headers_table<'a, Message>(
    headers: &HashMap<String, String>,
    wrap_msg: impl Fn(TabMessage) -> Message + Copy + 'static,
) -> Element<'a, Message>
where
    Message: Clone + 'static,
{
    let mut rows: Vec<(String, String)> = headers
        .iter()
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    rows.sort_by(|a, b| a.0.cmp(&b.0));

    build_kv_table(
        ("Header Key", "Value"),
        (1, 2),
        "No headers returned.",
        rows,
        wrap_msg,
    )
}

/// builds a two-column key/value table (used for response headers and
/// cookies) where every cell offers a right-click "Copy" and every row has a
/// visible "Copy" button, plus a "Copy All" button that copies the whole
/// table as `key: value` lines.
fn build_kv_table<'a, Message>(
    column_labels: (&'static str, &'static str),
    column_portions: (u16, u16),
    empty_message: &'static str,
    rows: Vec<(String, String)>,
    wrap_msg: impl Fn(TabMessage) -> Message + Copy + 'static,
) -> Element<'a, Message>
where
    Message: Clone + 'static,
{
    let copy_all_area: Element<Message> = if !rows.is_empty() {
        let all_text = rows
            .iter()
            .map(|(k, v)| format!("{k}: {v}"))
            .collect::<Vec<_>>()
            .join("\n");
        container(
            button(text("Copy All").size(TEXT_SMALL))
                .padding([2, 8])
                .style(button::text)
                .on_press(wrap_msg(TabMessage::CopyToClipboard(all_text))),
        )
        .width(Length::Fixed(72.0))
        .align_x(Alignment::End)
        .into()
    } else {
        Space::new().width(Length::Fixed(72.0)).into()
    };

    let title_row = row![
        text(column_labels.0)
            .width(Length::FillPortion(column_portions.0))
            .size(TEXT_BODY)
            .color(crate::theme::colors().text_muted),
        text(column_labels.1)
            .width(Length::FillPortion(column_portions.1))
            .size(TEXT_BODY)
            .color(crate::theme::colors().text_muted),
        copy_all_area,
    ]
    .padding(8)
    .align_y(Alignment::Center);

    let mut table = column![]
        .spacing(1)
        .push(container(title_row).style(editor_surface));

    if rows.is_empty() {
        table = table.push(
            container(
                text(empty_message)
                    .size(TEXT_BASE)
                    .color(crate::theme::colors().text_muted),
            )
            .padding(10),
        );
    } else {
        for (index, (key, val)) in rows.into_iter().enumerate() {
            let row_text = format!("{key}: {val}");

            let key_field = with_context_menu(
                text(key.clone())
                    .font(semibold())
                    .size(TEXT_BASE)
                    .width(Length::FillPortion(column_portions.0)),
                wrap_msg(TabMessage::ShowFieldContextMenu(
                    TabFieldTarget::ResponseField,
                    key,
                )),
            );

            let value_field = with_context_menu(
                text(val.clone())
                    .font(Font::MONOSPACE)
                    .size(TEXT_BASE)
                    .width(Length::FillPortion(column_portions.1)),
                wrap_msg(TabMessage::ShowFieldContextMenu(
                    TabFieldTarget::ResponseField,
                    val,
                )),
            );

            let copy_area = container(
                button(text("Copy").size(TEXT_SMALL))
                    .padding([2, 8])
                    .style(button::text)
                    .on_press(wrap_msg(TabMessage::CopyToClipboard(row_text))),
            )
            .width(Length::Fixed(72.0))
            .align_x(Alignment::End);

            table = table.push(
                container(
                    row![key_field, value_field, copy_area]
                        .padding(8)
                        .align_y(Alignment::Center),
                )
                .style(move |_theme: &iced::Theme| container::Style {
                    background: if index % 2 == 0 {
                        Some(crate::theme::colors().element_hover.into())
                    } else {
                        None
                    },
                    ..Default::default()
                }),
            );
        }
    }

    scrollable(container(table).width(Length::Fill))
        .height(Length::Fill)
        .into()
}

fn render_live_response<'a, Message>(
    tab: &'a Tab,
    wrap_msg: impl Fn(TabMessage) -> Message + Copy + 'static,
) -> Element<'a, Message>
where
    Message: Clone + 'static,
{
    match &tab.response {
        None => {
            let empty_content = if tab.is_loading {
                column![
                    text("Sending Request...")
                        .size(TEXT_SUBTITLE)
                        .font(semibold()),
                    text("Awaiting network response from server...")
                        .size(TEXT_BODY)
                        .color(crate::theme::colors().text_muted),
                ]
                .spacing(SPACE_SM)
                .align_x(Alignment::Center)
            } else {
                column![
                    text("Ready to Send").size(TEXT_SUBTITLE).font(semibold()),
                    text("Enter a URL and click 'Send' to inspect the response.")
                        .size(TEXT_BODY)
                        .color(crate::theme::colors().text_muted),
                ]
                .spacing(SPACE_SM)
                .align_x(Alignment::Center)
            };

            container(empty_content)
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(Alignment::Center)
                .align_y(Alignment::Center)
                .into()
        }

        Some(Ok(resp)) => {
            let st_color = status_color(resp.status);
            let reason = crate::ui::badge::status_code_reason(resp.status);
            let status_text_str = if reason.is_empty() {
                format!("{}", resp.status)
            } else {
                format!("{} {}", resp.status, reason)
            };

            let status_badge = container(
                row![
                    text("●").size(8).color(st_color),
                    text(status_text_str)
                        .size(TEXT_BODY)
                        .font(semibold())
                        .color(st_color),
                ]
                .spacing(SPACE_SM)
                .align_y(Alignment::Center),
            )
            .padding(iced::Padding::from([4, 10]))
            .style(move |_theme: &iced::Theme| chip(st_color, 0.12, 0.3));

            let time_str = crate::ui::badge::format_duration(resp.elapsed.as_millis());
            let time_btn = button(
                text(time_str)
                    .size(TEXT_BODY)
                    .color(crate::theme::colors().text),
            )
            .padding([4, 10])
            .style(secondary_button)
            .on_press(wrap_msg(TabMessage::ShowResponseTimingModal(None)));

            let size_str = crate::ui::badge::format_bytes(resp.response_size);
            let size_badge = container(
                text(size_str)
                    .size(TEXT_BODY)
                    .color(crate::theme::colors().text),
            )
            .padding(iced::Padding::from([4, 10]))
            .style(|_theme: &iced::Theme| container::Style {
                background: Some(crate::theme::colors().surface_background.into()),
                border: iced::Border {
                    radius: RADIUS_MD.into(),
                    width: 1.0,
                    color: crate::theme::colors().border_variant,
                },
                ..Default::default()
            });

            let metadata_row = row![
                status_badge,
                time_btn,
                size_badge,
                button(text("Save Response").size(TEXT_BODY))
                    .padding([4, 10])
                    .style(secondary_button)
                    .on_press(wrap_msg(TabMessage::SaveResponse)),
            ]
            .spacing(SPACE_MD)
            .align_y(Alignment::Center);

            let postman_header = row![
                response_tab_bar(tab.active_response_tab, wrap_msg),
                Space::new().width(Length::Fill),
                metadata_row
            ]
            .width(Length::Fill)
            .align_y(Alignment::Center);

            let dynamic_pane: Element<Message> = match tab.active_response_tab {
                ResponseSubTab::Body if tab.sse_active => {
                    container(crate::ui::tab::protocol_common::message_log(
                        &tab.sse_log,
                        crate::ui::tab::protocol_common::sse_log_id(tab.id),
                    ))
                    .style(editor_surface)
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .into()
                }

                ResponseSubTab::Body => {
                    let foldable = tab.response_fold.has_regions();
                    let mut view_toggle_bar = row![response_mode_bar(tab, wrap_msg)]
                        .spacing(SPACE_MD)
                        .align_y(Alignment::Center);
                    if tab.response_view.mode() == ResponseMode::Pretty {
                        view_toggle_bar = view_toggle_bar.push(
                            pick_list(
                                &ResponseView::PRETTY_FORMATS[..],
                                Some(tab.response_view),
                                move |v| wrap_msg(TabMessage::ResponseViewChanged(v)),
                            )
                            .padding([4, 10]),
                        );
                    }
                    if tab.response_view == ResponseView::Base64 {
                        // copies one unbroken string, not the wrapped editor text.
                        // built only on click, never per frame
                        let bytes = resp.body_bytes.clone();
                        view_toggle_bar =
                            view_toggle_bar.push(Space::new().width(Length::Fill)).push(
                                button(text("Copy Base64").size(TEXT_BODY))
                                    .padding([4, 10])
                                    .style(secondary_button)
                                    .on_press_with(move || {
                                        wrap_msg(TabMessage::CopyToClipboard(
                                            crate::http_client::base64_encode(&bytes),
                                        ))
                                    }),
                            );
                    }
                    if foldable {
                        view_toggle_bar = view_toggle_bar
                            .push(Space::new().width(Length::Fill))
                            .push(
                                button(text("Expand all").size(TEXT_BODY))
                                    .padding([4, 10])
                                    .style(secondary_button)
                                    .on_press(wrap_msg(TabMessage::ExpandAllResponseFolds)),
                            )
                            .push(
                                button(text("Collapse all").size(TEXT_BODY))
                                    .padding([4, 10])
                                    .style(secondary_button)
                                    .on_press(wrap_msg(TabMessage::CollapseAllResponseFolds)),
                            );
                    }

                    let context_menu_msg = wrap_msg(TabMessage::ShowFieldContextMenu(
                        TabFieldTarget::ResponseBodyEditor,
                        tab.response_body_editor.selection().unwrap_or_default(),
                    ));

                    let content_width = response_body_content_width(tab);
                    let tab_id = tab.id;
                    // JSON view gets Postman-style "Pretty" highlighting; Raw stays plain
                    let highlight = tab.response_view == ResponseView::Json;

                    let response_editor = responsive(move |size| {
                        let gutter_width = if foldable { FOLD_GUTTER_WIDTH } else { 0.0 };
                        let lines = tab.response_body_editor.line_count();
                        // the editor fills the viewport and scrolls itself, so
                        // iced only lays out (and highlights) the lines in view
                        let scroll = &tab.response_editor_scroll;
                        scroll.set_editor_height(size.height);
                        let offset = scroll.offset(lines);
                        let max_offset = scroll.max_offset(lines);
                        let bar_width = if max_offset > 0.0 {
                            crate::ui::tab::response_vscrollbar::WIDTH
                        } else {
                            0.0
                        };
                        let editor = text_editor(&tab.response_body_editor)
                            .height(Length::Fill)
                            .font(crate::ui::tokens::CODE_TEXT.font)
                            .size(RESPONSE_BODY_FONT_SIZE)
                            .line_height(iced::widget::text::LineHeight::Absolute(
                                RESPONSE_BODY_LINE_HEIGHT.into(),
                            ))
                            .padding(RESPONSE_BODY_PADDING)
                            .wrapping(Wrapping::None)
                            .width(content_width.max(size.width - gutter_width - bar_width))
                            .on_action(move |act| {
                                wrap_msg(TabMessage::ResponseBodyEditorAction(act))
                            });

                        let editor: Element<Message> = if highlight {
                            editor
                                .highlight_with::<crate::theme::syntax::JsonHighlighter>(
                                    crate::theme::syntax::Settings {
                                        theme: crate::theme::syntax(),
                                        token: "json".to_string(),
                                    },
                                    crate::theme::syntax::Highlight::to_format,
                                )
                                .into()
                        } else {
                            editor.into()
                        };

                        let editor = with_context_menu(editor, context_menu_msg.clone());

                        // long lines don't wrap, so the editor is as wide as the
                        // widest line and scrolls sideways in here
                        let editor: Element<Message> = scrollable(editor)
                            .direction(scrollable::Direction::Horizontal(
                                scrollable::Scrollbar::default(),
                            ))
                            .width(Length::Fill)
                            .height(Length::Fill)
                            .id(crate::ui::tab::protocol_common::response_body_id(tab_id))
                            .on_scroll(move |viewport| {
                                wrap_msg(TabMessage::ResponseBodyScrolled(
                                    viewport.absolute_offset(),
                                ))
                            })
                            .into();

                        let mut body = row![].height(Length::Fill);
                        if foldable {
                            body = body.push(fold_gutter(tab, size.height, offset, wrap_msg));
                        }
                        body = body.push(editor);
                        if max_offset > 0.0 {
                            body = body.push(crate::ui::tab::response_vscrollbar::vscrollbar(
                                offset,
                                max_offset,
                                RESPONSE_BODY_LINE_HEIGHT,
                                move |to| wrap_msg(TabMessage::ResponseBodyScrollTo(to)),
                            ));
                        }
                        body.into()
                    });

                    let body_pane: Element<Message> = match tab.response_view {
                        ResponseView::Preview if tab.response_preview.is_some() => {
                            image_preview(tab, resp)
                        }
                        ResponseView::Json | ResponseView::Raw | ResponseView::Preview
                            if resp.body_kind.is_binary() =>
                        {
                            binary_summary(resp, tab.response_view)
                        }
                        _ => response_editor.into(),
                    };

                    column![
                        view_toggle_bar,
                        container(body_pane)
                            .style(editor_surface)
                            .width(Length::Fill)
                            .height(Length::Fill)
                    ]
                    .spacing(SPACE_MD)
                    .height(Length::Fill)
                    .into()
                }

                ResponseSubTab::Cookies => build_cookie_table(&resp.headers, wrap_msg),
                ResponseSubTab::Headers => build_headers_table(&resp.headers, wrap_msg),

                ResponseSubTab::TestResults => {
                    let mut test_list = column![].spacing(SPACE_MD);

                    if resp.test_results.is_empty() {
                        test_list = test_list.push(
                            container(
                                text("No test results. Add assertions in the Post-request script tab (e.g. pm.test(...)) to view test outcomes here.")
                                    .size(TEXT_BASE)
                                    .color(crate::theme::colors().text_muted),
                            )
                            .padding(10),
                        );
                    } else {
                        for test in &resp.test_results {
                            let (status_text, status_color) = if test.passed {
                                ("PASS", crate::theme::colors().success)
                            } else {
                                ("FAIL", crate::theme::colors().error)
                            };

                            let test_row = container(
                                row![
                                    container(
                                        text(status_text)
                                            .size(TEXT_SMALL)
                                            .color(iced::Color::WHITE)
                                    )
                                    .padding([2, 6])
                                    .style(move |_| {
                                        container::Style {
                                            background: Some(iced::Background::Color(status_color)),
                                            border: iced::Border {
                                                radius: RADIUS_SM.into(),
                                                ..Default::default()
                                            },
                                            ..Default::default()
                                        }
                                    }),
                                    text(&test.name).size(TEXT_BASE),
                                ]
                                .spacing(SPACE_MD)
                                .align_y(Alignment::Center),
                            )
                            .padding(8)
                            .width(Length::Fill)
                            .style(editor_surface);

                            test_list = test_list.push(test_row);
                        }
                    }

                    scrollable(container(test_list).width(Length::Fill))
                        .height(Length::Fill)
                        .into()
                }
            };

            column![postman_header, dynamic_pane]
                .spacing(SPACE_LG)
                .into()
        }

        Some(Err(err_msg)) => container(
            column![
                text("Transaction Failure")
                    .color(crate::theme::colors().error)
                    .size(TEXT_BASE)
                    .font(semibold()),
                scrollable(
                    text(err_msg)
                        .font(Font::MONOSPACE)
                        .size(TEXT_BODY)
                        .color(crate::theme::colors().text)
                )
                .height(Length::Fixed(140.0)),
            ]
            .spacing(SPACE_MD),
        )
        .padding(12)
        .width(Length::Fill)
        .style(|_theme: &iced::Theme| chip(crate::theme::colors().error, 0.08, 0.3))
        .into(),
    }
}

/// `"image/png · 21.3 KB"`, or just the size when there's no `Content-Type`
fn body_caption(resp: &crate::http_client::HttpResponse) -> String {
    let size = crate::ui::badge::format_bytes(resp.body_bytes.len() as u64);
    match resp
        .headers
        .get("content-type")
        .map(|ct| ct.split(';').next().unwrap_or_default().trim())
        .filter(|ct| !ct.is_empty())
    {
        Some(ct) => format!("{ct} · {size}"),
        None => size,
    }
}

/// the Preview view of an image or SVG response, scaled down to fit
fn image_preview<'a, Message>(
    tab: &'a Tab,
    resp: &'a crate::http_client::HttpResponse,
) -> Element<'a, Message>
where
    Message: Clone + 'static,
{
    use super::super::state::ResponsePreview;
    use iced::ContentFit;

    let picture: Element<'a, Message> = match &tab.response_preview {
        ResponsePreview::Image(handle) => iced::widget::image(handle.clone())
            .content_fit(ContentFit::ScaleDown)
            .width(Length::Fill)
            .height(Length::Fill)
            .into(),
        ResponsePreview::Svg(handle) => iced::widget::svg(handle.clone())
            .content_fit(ContentFit::ScaleDown)
            .width(Length::Fill)
            .height(Length::Fill)
            .into(),
        ResponsePreview::None => Space::new().into(),
    };

    column![
        container(picture).center(Length::Fill).padding(SPACE_LG),
        text(body_caption(resp))
            .size(TEXT_SMALL)
            .color(crate::theme::colors().text_muted),
    ]
    .spacing(SPACE_SM)
    .padding(SPACE_MD)
    .align_x(Alignment::Center)
    .into()
}

/// stands in for the body of a binary response in the views that would otherwise print it as text
fn binary_summary<'a, Message>(
    resp: &crate::http_client::HttpResponse,
    view: ResponseView,
) -> Element<'a, Message>
where
    Message: Clone + 'static,
{
    let hint = if view == ResponseView::Preview {
        "No preview is available for this content type. Switch to Hex or Base64 to inspect the bytes."
    } else {
        "This response isn't text. Switch to Preview, Hex or Base64 to inspect it."
    };
    container(
        column![
            text(format!(
                "Binary response ({})",
                crate::ui::badge::format_bytes(resp.body_bytes.len() as u64)
            ))
            .size(TEXT_SUBTITLE)
            .font(semibold()),
            text(body_caption(resp))
                .size(TEXT_BODY)
                .color(crate::theme::colors().text_muted),
            text(hint)
                .size(TEXT_BODY)
                .color(crate::theme::colors().text_muted),
        ]
        .spacing(SPACE_SM)
        .align_x(Alignment::Center),
    )
    .center(Length::Fill)
    .padding(SPACE_LG)
    .into()
}

/// renders a previously-saved response snapshot, read-only
fn render_saved_response<'a, Message>(
    tab: &'a Tab,
    index: usize,
    saved: &'a SavedResponse,
    wrap_msg: impl Fn(TabMessage) -> Message + Copy + 'static,
) -> Element<'a, Message>
where
    Message: Clone + 'static,
{
    let st_color = status_color(saved.status);
    let reason = crate::ui::badge::status_code_reason(saved.status);
    let status_text_str = if reason.is_empty() {
        format!("{}", saved.status)
    } else {
        format!("{} {}", saved.status, reason)
    };

    let status_badge = container(
        row![
            text("●").size(8).color(st_color),
            text(status_text_str)
                .size(TEXT_BODY)
                .font(semibold())
                .color(st_color),
        ]
        .spacing(SPACE_SM)
        .align_y(Alignment::Center),
    )
    .padding(iced::Padding::from([4, 10]))
    .style(move |_theme: &iced::Theme| chip(st_color, 0.12, 0.3));

    let time_str = crate::ui::badge::format_duration(saved.elapsed_ms);
    let time_btn = button(
        text(time_str)
            .size(TEXT_BODY)
            .color(crate::theme::colors().text),
    )
    .padding([4, 10])
    .style(secondary_button)
    .on_press(wrap_msg(TabMessage::ShowResponseTimingModal(Some(index))));

    let metadata_row = row![
        status_badge,
        time_btn,
        text(format!("Saved: {}", saved.name))
            .color(crate::theme::colors().text_muted)
            .size(TEXT_BODY),
        button(text("Back to Live").size(TEXT_BODY))
            .padding([4, 10])
            .style(secondary_button)
            .on_press(wrap_msg(TabMessage::ViewSavedResponse(None))),
    ]
    .spacing(SPACE_MD)
    .align_y(Alignment::Center);

    let postman_header = row![
        response_tab_bar(tab.active_response_tab, wrap_msg),
        Space::new().width(Length::Fill),
        metadata_row
    ]
    .width(Length::Fill)
    .align_y(Alignment::Center);

    let dynamic_pane: Element<Message> = match tab.active_response_tab {
        ResponseSubTab::Body => {
            let body_text = with_context_menu(
                text(saved.body.clone())
                    .font(Font::MONOSPACE)
                    .size(RESPONSE_BODY_FONT_SIZE)
                    .wrapping(Wrapping::None),
                wrap_msg(TabMessage::ShowFieldContextMenu(
                    TabFieldTarget::ResponseBodyEditor,
                    saved.body.clone(),
                )),
            );

            container(
                scrollable(body_text)
                    .direction(scrollable::Direction::Both {
                        vertical: scrollable::Scrollbar::default(),
                        horizontal: scrollable::Scrollbar::default(),
                    })
                    .width(Length::Fill)
                    .height(Length::Fill),
            )
            .style(editor_surface)
            .width(Length::Fill)
            .height(Length::Fill)
            .padding(10)
            .into()
        }

        ResponseSubTab::Cookies => build_cookie_table(&saved.headers, wrap_msg),
        ResponseSubTab::Headers => build_headers_table(&saved.headers, wrap_msg),

        ResponseSubTab::TestResults => container(
            text("Test results aren't captured in saved responses.")
                .size(TEXT_BASE)
                .color(crate::theme::colors().text_muted),
        )
        .padding(10)
        .into(),
    };

    column![postman_header, dynamic_pane]
        .spacing(SPACE_LG)
        .into()
}
