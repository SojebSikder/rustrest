use super::protocol_common::kv_rows_id;
use super::types::{FormDataRow, FormDataType, KeyValuePair};
use crate::message::{KvValueField, MultilineFieldKind};
use crate::ui::context_menu::with_context_menu;
use crate::ui::multiline_input::multiline_input;
use crate::ui::tokens::{
    SPACE_MD, SPACE_SM, TEXT_BASE, TEXT_BODY, TEXT_SMALL, icon_button, input_style,
    secondary_button,
};
use crate::ui::undo;
use crate::ui::var_assist::var_input;
use iced::widget::{
    button, checkbox, column, pick_list, row, scrollable, space, text, text_editor, text_input,
};
use iced::{Alignment, Element, Length};

/// a key/value table whose "Add" button sits right under the last row,
/// scrolling as a whole once it outgrows the pane.
// TODO: later will reduce arguments
#[allow(clippy::too_many_arguments)]
pub fn kv_editor_pane<'a, Message>(
    pairs: &[KeyValuePair],
    value_contents: &'a [text_editor::Content],
    add_button_label: &'a str,
    on_change: impl Fn(usize, KeyValuePair) -> Message + Copy + 'a,
    on_value_action: impl Fn(usize, text_editor::Action) -> Message + Copy + 'a,
    on_add: Message,
    on_remove: impl Fn(usize) -> Message + Copy + 'a,
    on_show_key_menu: impl Fn(usize, String) -> Message + Copy + 'a,
    on_show_value_menu: impl Fn(usize, String) -> Message + Copy + 'a,
    tab_id: usize,
    field: KvValueField,
    get_height: impl Fn(MultilineFieldKind) -> f32 + Copy + 'a,
    on_resize_start: impl Fn(MultilineFieldKind) -> Message + Copy + 'a,
) -> Element<'a, Message>
where
    Message: Clone + 'a,
{
    kv_rows_scrollable(
        kv_rows(
            pairs,
            value_contents,
            add_button_label,
            on_change,
            on_value_action,
            on_add,
            on_remove,
            on_show_key_menu,
            on_show_value_menu,
            tab_id,
            field,
            get_height,
            on_resize_start,
        ),
        tab_id,
    )
}

/// wraps a tab's row editor in the scrollable that "Add row" snaps to the end of.
pub fn kv_rows_scrollable<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    tab_id: usize,
) -> Element<'a, Message> {
    scrollable(content)
        .id(kv_rows_id(tab_id))
        .height(Length::Fill)
        .into()
}

/// the rows of [`kv_editor_pane`] followed by its "Add" button, unscrolled,
/// for panes that stack several tables in one scrollable.
#[allow(clippy::too_many_arguments)]
pub fn kv_rows<'a, Message>(
    pairs: &[KeyValuePair],
    value_contents: &'a [text_editor::Content],
    add_button_label: &'a str,
    on_change: impl Fn(usize, KeyValuePair) -> Message + Copy + 'a,
    on_value_action: impl Fn(usize, text_editor::Action) -> Message + Copy + 'a,
    on_add: Message,
    on_remove: impl Fn(usize) -> Message + Copy + 'a,
    on_show_key_menu: impl Fn(usize, String) -> Message + Copy + 'a,
    on_show_value_menu: impl Fn(usize, String) -> Message + Copy + 'a,
    tab_id: usize,
    field: KvValueField,
    get_height: impl Fn(MultilineFieldKind) -> f32 + Copy + 'a,
    on_resize_start: impl Fn(MultilineFieldKind) -> Message + Copy + 'a,
) -> Element<'a, Message>
where
    Message: Clone + 'a,
{
    let mut content = column![].spacing(SPACE_SM);

    for (idx, item) in pairs.iter().enumerate() {
        let item_clone = item.clone();
        let key_clone = item.key.clone();
        let val_clone = item.value.clone();

        let value_field = match value_contents.get(idx) {
            Some(value_content) => {
                let key = MultilineFieldKind::KvValue {
                    tab_id,
                    field,
                    row: idx,
                };
                multiline_input(
                    "Value",
                    value_content,
                    8,
                    get_height(key),
                    move |action| on_value_action(idx, action),
                    on_show_value_menu(idx, item.value.clone()),
                    on_resize_start(key),
                )
            }
            None => text_input("Value", &item.value)
                .padding([6, 8])
                .style(input_style)
                .into(),
        };

        let row_element = row![
            checkbox(item.is_active).on_toggle(move |checked| {
                on_change(
                    idx,
                    KeyValuePair {
                        is_active: checked,
                        key: key_clone.clone(),
                        value: val_clone.clone(),
                    },
                )
            }),
            with_context_menu(
                var_input("Key", &item.key)
                    .on_input(move |k| {
                        on_change(
                            idx,
                            KeyValuePair {
                                is_active: item_clone.is_active,
                                key: k,
                                value: item_clone.value.clone(),
                            },
                        )
                    })
                    .padding([6, 8]),
                on_show_key_menu(idx, item.key.clone()),
            ),
            value_field,
            button(text("✕").size(TEXT_BODY))
                .on_press(on_remove(idx))
                .padding([5, 8])
                .style(icon_button)
        ]
        .spacing(SPACE_MD)
        .align_y(Alignment::Center);

        content = content.push(row_element);
    }

    column![
        content,
        button(
            row![
                text("+").size(TEXT_BASE),
                text(add_button_label).size(TEXT_BODY)
            ]
            .spacing(SPACE_SM)
            .align_y(Alignment::Center),
        )
        .on_press(on_add)
        .padding([6, 12])
        .style(secondary_button),
    ]
    .spacing(SPACE_MD)
    .into()
}

#[allow(clippy::too_many_arguments)]
pub fn form_data_editor_pane<'a, Message>(
    rows: &'a [FormDataRow],
    value_contents: &'a [text_editor::Content],
    on_change: impl Fn(usize, FormDataRow) -> Message + Copy + 'a,
    on_value_action: impl Fn(usize, text_editor::Action) -> Message + Copy + 'a,
    on_type_change: impl Fn(usize, FormDataType) -> Message + Copy + 'a,
    on_file_pick: impl Fn(usize) -> Message + Copy + 'a,
    on_add: Message,
    on_remove: impl Fn(usize) -> Message + Copy + 'a,
    on_show_key_menu: impl Fn(usize, String) -> Message + Copy + 'a,
    on_show_value_menu: impl Fn(usize, String) -> Message + Copy + 'a,
    tab_id: usize,
    get_height: impl Fn(MultilineFieldKind) -> f32 + Copy + 'a,
    on_resize_start: impl Fn(MultilineFieldKind) -> Message + Copy + 'a,
    show_content_type: bool,
    on_toggle_content_type: Message,
) -> Element<'a, Message>
where
    Message: Clone + 'a,
{
    let mut content = column![].spacing(SPACE_SM);

    for (idx, item) in rows.iter().enumerate() {
        // dropdown type picker (Text vs File)
        let type_picker = pick_list(&FormDataType::ALL[..], Some(item.field_type), move |t| {
            on_type_change(idx, t)
        })
        .padding([6, 8]);

        // dynamically toggle value input field based on selected type
        let value_field: Element<'a, Message> = match item.field_type {
            FormDataType::Text => match value_contents.get(idx) {
                Some(value_content) => {
                    let key = MultilineFieldKind::FormDataValue { tab_id, row: idx };
                    multiline_input(
                        "Value",
                        value_content,
                        8,
                        get_height(key),
                        move |action| on_value_action(idx, action),
                        on_show_value_menu(idx, item.value.clone()),
                        on_resize_start(key),
                    )
                }
                None => text_input("Value", &item.value).padding([6, 8]).into(),
            },
            FormDataType::File => {
                let pick_label = if item.files.is_empty() {
                    "Select Files"
                } else {
                    "Add Files"
                };
                let pick_btn = button(text(pick_label).size(TEXT_BODY))
                    .padding([4, 10])
                    .style(secondary_button)
                    .on_press(on_file_pick(idx));

                if item.files.is_empty() {
                    row![pick_btn, text("No files selected").size(TEXT_BODY)]
                        .spacing(SPACE_MD)
                        .align_y(Alignment::Center)
                        .width(Length::Fill)
                        .into()
                } else {
                    // one line per file, each removable on its own
                    let mut files_list = column![].spacing(4).width(Length::Fill);
                    for (file_idx, path) in item.files.iter().enumerate() {
                        let file_row_item = item.clone();
                        files_list = files_list.push(
                            row![
                                text(path).size(TEXT_BODY).width(Length::Fill),
                                button(text("\u{2715}").size(TEXT_SMALL))
                                    .padding([2, 6])
                                    .style(icon_button)
                                    .on_press_with(move || {
                                        let mut files = file_row_item.files.clone();
                                        files.remove(file_idx);
                                        on_change(
                                            idx,
                                            FormDataRow {
                                                files,
                                                ..file_row_item.clone()
                                            },
                                        )
                                    }),
                            ]
                            .spacing(SPACE_SM)
                            .align_y(Alignment::Center),
                        );
                    }
                    row![pick_btn, files_list]
                        .spacing(SPACE_MD)
                        .align_y(Alignment::Center)
                        .width(Length::Fill)
                        .into()
                }
            }
        };

        let cb_item_clone = item.clone();
        let ki_item_clone = item.clone();
        let ct_item_clone = item.clone();

        let mut row_element = row![
            checkbox(item.is_active).on_toggle(move |checked| {
                on_change(
                    idx,
                    FormDataRow {
                        is_active: checked,
                        ..cb_item_clone.clone()
                    },
                )
            }),
            with_context_menu(
                var_input("Key", &item.key)
                    .on_input(move |k| {
                        on_change(
                            idx,
                            FormDataRow {
                                key: k,
                                ..ki_item_clone.clone()
                            },
                        )
                    })
                    .padding([6, 8])
                    .width(Length::Fixed(150.0)),
                on_show_key_menu(idx, item.key.clone()),
            ),
            type_picker,
            value_field,
        ]
        .spacing(SPACE_MD)
        .align_y(Alignment::Center);

        // per-part Content-Type, e.g. `application/json` for a JSON text
        // field sent alongside files. blank means the default: no header for
        // text, a type guessed from the extension for files, the placeholder shows which.
        if show_content_type {
            let placeholder = match item.field_type {
                FormDataType::File if !item.files.is_empty() => {
                    let mut mimes: Vec<&str> = item
                        .files
                        .iter()
                        .map(|path| {
                            let file_name = std::path::Path::new(path)
                                .file_name()
                                .and_then(|n| n.to_str())
                                .unwrap_or_default();
                            rustrest_core::http::guess_mime(file_name)
                        })
                        .collect();
                    mimes.sort_unstable();
                    mimes.dedup();
                    if mimes.len() == 1 {
                        format!("Auto ({})", mimes[0])
                    } else {
                        "Auto (per file)".to_string()
                    }
                }
                _ => "Auto".to_string(),
            };
            row_element = row_element.push(undo::input(
                text_input(&placeholder, &item.content_type)
                    .on_input(move |content_type| {
                        on_change(
                            idx,
                            FormDataRow {
                                content_type,
                                ..ct_item_clone.clone()
                            },
                        )
                    })
                    .padding([6, 8])
                    .width(Length::Fixed(170.0)),
                &item.content_type,
            ));
        }

        row_element = row_element.push(
            button(text("✕").size(TEXT_BODY))
                .on_press(on_remove(idx))
                .padding([5, 8])
                .style(icon_button),
        );

        content = content.push(row_element);
    }

    let toggle_label = if show_content_type {
        "Hide Content-Type"
    } else {
        "Show Content-Type"
    };

    column![
        row![
            space::horizontal(),
            button(text(toggle_label).size(TEXT_BODY))
                .on_press(on_toggle_content_type)
                .padding([2, 8])
                .style(button::text),
        ],
        kv_rows_scrollable(
            column![
                content,
                button(
                    row![
                        text("+").size(TEXT_BASE),
                        text("Add Form Field").size(TEXT_BODY)
                    ]
                    .spacing(SPACE_SM)
                    .align_y(Alignment::Center),
                )
                .on_press(on_add)
                .padding([6, 12])
                .style(secondary_button),
            ]
            .spacing(SPACE_MD),
            tab_id,
        ),
    ]
    .spacing(SPACE_SM)
    .into()
}

/// the URL's `:name` path variables: the key comes from the URL (read-only),
/// only the value is editable, and rows are added/removed by editing the URL.
pub fn path_variables_pane<'a, Message>(
    pairs: &[KeyValuePair],
    value_contents: &'a [text_editor::Content],
    on_value_action: impl Fn(usize, text_editor::Action) -> Message + Copy + 'a,
    on_show_value_menu: impl Fn(usize, String) -> Message + Copy + 'a,
    tab_id: usize,
    get_height: impl Fn(MultilineFieldKind) -> f32 + Copy + 'a,
    on_resize_start: impl Fn(MultilineFieldKind) -> Message + Copy + 'a,
) -> Element<'a, Message>
where
    Message: Clone + 'a,
{
    let mut content = column![].spacing(SPACE_SM);

    for (idx, (item, value_content)) in pairs.iter().zip(value_contents).enumerate() {
        let key = MultilineFieldKind::KvValue {
            tab_id,
            field: KvValueField::PathVariable,
            row: idx,
        };
        let row_element = row![
            text_input("Key", &item.key)
                .padding([6, 8])
                .style(input_style),
            multiline_input(
                "Value",
                value_content,
                8,
                get_height(key),
                move |action| on_value_action(idx, action),
                on_show_value_menu(idx, item.value.clone()),
                on_resize_start(key),
            ),
        ]
        .spacing(SPACE_MD)
        .align_y(Alignment::Center);
        content = content.push(row_element);
    }

    content.into()
}
