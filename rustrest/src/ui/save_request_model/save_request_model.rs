use crate::ui::context_menu::{FieldTarget, with_context_menu};
use crate::ui::modal::{card, danger_text_color, muted_text_color};
use crate::ui::undo;
use crate::{app::Rustrest, message::Message};
use iced::widget::{Space, button, column, pick_list, row, text, text_input};
use iced::{Element, Font, Length, Theme};

pub fn view_save_request_modal(app: &Rustrest) -> Option<Element<'_, Message>> {
    let modal = app.workbench.save_request_model.as_ref()?;

    let collection_options: Vec<String> = app
        .collections
        .iter()
        .map(|c| c.info.name.clone())
        .collect();

    let selected_label = modal
        .selected_collection_id
        .and_then(|id| app.collections.iter().find(|c| c.id == id))
        .map(|c| c.info.name.clone());

    let title = text("Save Request").size(18).font(Font {
        weight: iced::font::Weight::Bold,
        ..Font::DEFAULT
    });

    let name_label = text("Request name")
        .size(13)
        .style(|theme: &Theme| text::Style {
            color: Some(muted_text_color(theme)),
        });
    let name_input = with_context_menu(
        undo::input(
            text_input("e.g. Get user profile", &modal.request_name)
                .on_input(Message::SaveRequestNameChanged)
                .padding([8, 12])
                .size(14)
                .width(Length::Fill),
            &modal.request_name,
        ),
        Message::ShowTextFieldContextMenu(FieldTarget::SaveRequestName, modal.request_name.clone()),
    );

    let collection_label = text("Save to collection")
        .size(13)
        .style(|theme: &Theme| text::Style {
            color: Some(muted_text_color(theme)),
        });
    let collection_picker = pick_list(collection_options, selected_label, |picked_name| {
        let col_id = app
            .collections
            .iter()
            .find(|c| c.info.name == picked_name)
            .map(|c| c.id)
            .unwrap_or_default();
        Message::SaveRequestModalCollectionSelected(col_id)
    })
    .placeholder("Choose a collection...")
    .padding([8, 12])
    .width(Length::Fill);

    let no_collections_hint: Option<Element<Message>> = if app.collections.is_empty() {
        Some(
            text("You don't have any collections yet. Create one first.")
                .size(12)
                .style(|theme: &Theme| text::Style {
                    color: Some(danger_text_color(theme)),
                })
                .into(),
        )
    } else {
        None
    };

    let cancel_btn = button(text("Cancel").size(13))
        .on_press(Message::CloseSaveRequestModal)
        .padding([7, 16])
        .style(button::secondary);

    let save_btn = button(text("Save").size(13))
        .on_press_maybe(
            modal
                .selected_collection_id
                .map(|_| Message::SaveRequestConfirmed),
        )
        .padding([7, 18])
        .style(button::primary);

    let footer = row![Space::new().width(Length::Fill), cancel_btn, save_btn]
        .spacing(10)
        .align_y(iced::Alignment::Center);

    let mut body = column![
        title,
        column![name_label, name_input].spacing(6),
        column![collection_label, collection_picker].spacing(6),
    ]
    .spacing(18);

    if let Some(hint) = no_collections_hint {
        body = body.push(hint);
    }

    body = body.push(footer);

    Some(card(body.spacing(18).padding(24), 420.0))
}
