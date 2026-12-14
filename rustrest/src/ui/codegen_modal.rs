//! "Generate Code" modal: turns the active request into a snippet for any
//! target in `rustrest_core::codegen`, with that target's options.

use crate::message::Message;
use crate::ui::modal::{card, muted_text_color};
use crate::ui::tooltip::with_tooltip;
use iced::widget::tooltip::Position;
use iced::widget::{Space, button, checkbox, column, container, pick_list, row, text, text_editor};
use iced::{Alignment, Element, Font, Length, Theme};
use rustrest_core::codegen::{self, CodeGenerator, CodegenRequest};
use std::collections::HashMap;

#[derive(Debug, Clone)]
pub enum CodegenMessage {
    LanguageSelected(Language),
    /// (option key, checked)
    OptionToggled(String, bool),
    ResolveVariablesToggled(bool),
    EditorAction(text_editor::Action),
    Copy,
    Close,
}

/// identifies a generator: one built into `rustrest_core::codegen`, or one
/// an active plugin declared via `Capability::CodeGenerator`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum GeneratorKey {
    Builtin(&'static str),
    Plugin {
        plugin_id: String,
        generator_id: String,
    },
}

#[derive(Debug, Clone)]
pub struct GeneratorOptionInfo {
    pub key: String,
    pub label: String,
    pub description: String,
    pub default: bool,
}

/// a generator as the modal shows it, whichever kind it is.
#[derive(Debug, Clone)]
pub struct GeneratorInfo {
    pub key: GeneratorKey,
    pub label: String,
    /// syntax-highlighting token, e.g. `sh`.
    pub syntax: String,
    pub options: Vec<GeneratorOptionInfo>,
}

impl GeneratorInfo {
    pub fn builtin(generator: &'static dyn CodeGenerator) -> Self {
        Self {
            key: GeneratorKey::Builtin(generator.id()),
            label: generator.label().to_string(),
            syntax: generator.syntax().to_string(),
            options: generator
                .options()
                .iter()
                .map(|o| GeneratorOptionInfo {
                    key: o.key.to_string(),
                    label: o.label.to_string(),
                    description: o.description.to_string(),
                    default: o.default,
                })
                .collect(),
        }
    }
}

/// the user's picks, kept across opens for the session.
#[derive(Debug, Clone)]
pub struct CodegenPrefs {
    pub generator: GeneratorKey,
    pub resolve_variables: bool,
    /// option key -> checked, per generator
    pub options: HashMap<GeneratorKey, HashMap<String, bool>>,
}

impl Default for CodegenPrefs {
    fn default() -> Self {
        Self {
            generator: GeneratorKey::Builtin(codegen::generators()[0].id()),
            resolve_variables: true,
            options: HashMap::new(),
        }
    }
}

impl CodegenPrefs {
    /// every option `generator` declares, set to the user's pick or its default.
    pub fn option_values(&self, generator: &GeneratorInfo) -> HashMap<String, bool> {
        let picked = self.options.get(&generator.key);
        generator
            .options
            .iter()
            .map(|o| {
                let value = picked.and_then(|p| p.get(&o.key)).copied();
                (o.key.clone(), value.unwrap_or(o.default))
            })
            .collect()
    }
}

pub struct CodegenModalState {
    pub request_name: String,
    /// with environment, collection and global variables substituted.
    pub resolved: Result<CodegenRequest, String>,
    /// with `{{var}}` placeholders left as typed.
    pub unresolved: Result<CodegenRequest, String>,
    /// built-in generators, then plugin ones, as of when the modal opened.
    pub generators: Vec<GeneratorInfo>,
    /// the snippet for the current prefs, or why there isn't one. Cached,
    /// since a plugin generator can only run from `update`.
    pub snippet: Result<String, String>,
    /// read-only editor holding the generated snippet, so it can be selected.
    pub code: text_editor::Content,
}

impl CodegenModalState {
    /// the generator the prefs pick, falling back to the first one if it's
    /// gone (e.g. its plugin was disabled).
    pub fn generator(&self, prefs: &CodegenPrefs) -> &GeneratorInfo {
        self.generators
            .iter()
            .find(|g| g.key == prefs.generator)
            .unwrap_or(&self.generators[0])
    }

    pub fn request(&self, prefs: &CodegenPrefs) -> &Result<CodegenRequest, String> {
        if prefs.resolve_variables {
            &self.resolved
        } else {
            &self.unresolved
        }
    }

    pub fn set_snippet(&mut self, snippet: Result<String, String>) {
        self.code = text_editor::Content::with_text(snippet.as_deref().unwrap_or_default());
        self.snippet = snippet;
    }
}

/// a picker entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Language {
    pub key: GeneratorKey,
    pub label: String,
}

impl From<&GeneratorInfo> for Language {
    fn from(generator: &GeneratorInfo) -> Self {
        Self {
            key: generator.key.clone(),
            label: generator.label.clone(),
        }
    }
}

impl std::fmt::Display for Language {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.label)
    }
}

fn wrap(msg: CodegenMessage) -> Message {
    Message::Codegen(msg)
}

fn muted(label: impl text::IntoFragment<'static>) -> iced::widget::Text<'static> {
    text(label).size(12).style(|theme: &Theme| text::Style {
        color: Some(muted_text_color(theme)),
    })
}

fn field_label(label: &'static str) -> iced::widget::Text<'static> {
    text(label).size(12).font(Font {
        weight: iced::font::Weight::Bold,
        ..Font::DEFAULT
    })
}

pub fn view_codegen_modal<'a>(
    state: &'a CodegenModalState,
    prefs: &'a CodegenPrefs,
) -> Element<'a, Message> {
    let generator = state.generator(prefs);
    let values = prefs.option_values(generator);

    let title = column![
        text("Generate Code").size(18).font(Font {
            weight: iced::font::Weight::Bold,
            ..Font::DEFAULT
        }),
        muted(format!(
            "Snippet for \u{201c}{}\u{201d}",
            state.request_name
        )),
    ]
    .spacing(2);

    let languages: Vec<Language> = state.generators.iter().map(Language::from).collect();
    let language_picker = column![
        field_label("Language"),
        pick_list(languages, Some(Language::from(generator)), |lang| {
            wrap(CodegenMessage::LanguageSelected(lang))
        })
        .text_size(13)
        .padding([6, 10])
        .width(Length::Fixed(200.0)),
    ]
    .spacing(6);

    let resolve_toggle = with_tooltip(
        checkbox(prefs.resolve_variables)
            .label("Resolve variables")
            .text_size(12)
            .on_toggle(|v| wrap(CodegenMessage::ResolveVariablesToggled(v))),
        "Substitute environment, collection and global {{variables}}",
        Position::Bottom,
    );

    let top_row = row![
        language_picker,
        iced::widget::space::horizontal(),
        resolve_toggle,
    ]
    .align_y(Alignment::End);

    let mut option_row = row![].spacing(16).align_y(Alignment::Center);
    for option in &generator.options {
        let key = option.key.clone();
        let checked = values.get(&option.key).copied().unwrap_or(option.default);
        let toggle = checkbox(checked)
            .label(option.label.as_str())
            .text_size(12)
            .on_toggle(move |v| wrap(CodegenMessage::OptionToggled(key.clone(), v)));
        option_row = option_row.push(if option.description.is_empty() {
            Element::from(toggle)
        } else {
            with_tooltip(toggle, option.description.as_str(), Position::Bottom)
        });
    }
    let options_section: Element<'a, Message> = if generator.options.is_empty() {
        Space::new().into()
    } else {
        column![field_label("Options"), option_row.wrap()]
            .spacing(6)
            .into()
    };

    let snippet = &state.snippet;
    let code_view: Element<'a, Message> = match snippet {
        Ok(_) => text_editor(&state.code)
            .on_action(|action| wrap(CodegenMessage::EditorAction(action)))
            .highlight_with::<crate::theme::syntax::Highlighter>(
                crate::theme::syntax::Settings {
                    theme: crate::theme::syntax(),
                    token: generator.syntax.clone(),
                },
                crate::theme::syntax::Highlight::to_format,
            )
            .font(Font::MONOSPACE)
            .size(13)
            .padding(12)
            .height(Length::Fixed(340.0))
            .into(),
        Err(e) => container(text(e.as_str()).size(13).style(|_: &Theme| text::Style {
            color: Some(crate::theme::colors().error),
        }))
        .padding(12)
        .width(Length::Fill)
        .height(Length::Fixed(340.0))
        .style(|theme: &Theme| {
            let mut s = container::bordered_box(theme);
            s.border.radius = 6.0.into();
            s
        })
        .into(),
    };

    let copy_btn = button(text("Copy").size(14))
        .on_press_maybe(snippet.is_ok().then_some(wrap(CodegenMessage::Copy)))
        .padding([8, 16])
        .style(button::primary);
    let close_btn = button(text("Close").size(14))
        .on_press(wrap(CodegenMessage::Close))
        .padding([8, 16])
        .style(button::secondary);

    let footer = row![
        muted("Pre-request scripts and plugin request hooks aren't applied."),
        iced::widget::space::horizontal(),
        copy_btn,
        close_btn,
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let body = column![title, top_row, options_section, code_view, footer]
        .spacing(16)
        .padding(24);

    card(body, 760.0)
}
