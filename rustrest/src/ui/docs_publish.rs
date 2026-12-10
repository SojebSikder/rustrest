//! "Publish Docs" modal: publishes a cloud collection's documentation as a
//! hosted, white-labeled site (custom title, logo, colors, CSS, domain) that
//! can be public or password protected.

use crate::message::Message;
use crate::ui::cloud::{badge, callout, divider, fill_text, muted, section, small_button};
use crate::ui::modal::{card, danger_text_color};
use crate::ui::spinner::spinner_with_label;
use crate::ui::tokens::{semibold, subtab_style};
use iced::widget::{
    Space, button, checkbox, column, container, pick_list, row, scrollable, text, text_editor,
    text_input,
};
use iced::{Alignment, Element, Font, Length, Theme};
use rustrest_cloud::wire::{DocBranding, DocLink, DocSite, DocVisibility};
use rustrest_core::docs::PublishOptions;

const CARD_WIDTH: f32 = 620.0;
const BODY_MAX_HEIGHT: f32 = 480.0;
const LABEL_WIDTH: f32 = 120.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PublishTab {
    #[default]
    General,
    Branding,
    Domain,
}

impl PublishTab {
    const ALL: [PublishTab; 3] = [
        PublishTab::General,
        PublishTab::Branding,
        PublishTab::Domain,
    ];

    fn label(self) -> &'static str {
        match self {
            PublishTab::General => "General",
            PublishTab::Branding => "Branding",
            PublishTab::Domain => "Custom Domain",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeChoice {
    Auto,
    Light,
    Dark,
}

impl ThemeChoice {
    const ALL: [ThemeChoice; 3] = [ThemeChoice::Auto, ThemeChoice::Light, ThemeChoice::Dark];

    fn from_str(s: &str) -> Self {
        match s {
            "light" => ThemeChoice::Light,
            "dark" => ThemeChoice::Dark,
            _ => ThemeChoice::Auto,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            ThemeChoice::Auto => "auto",
            ThemeChoice::Light => "light",
            ThemeChoice::Dark => "dark",
        }
    }
}

impl std::fmt::Display for ThemeChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            ThemeChoice::Auto => "Follow visitor's system",
            ThemeChoice::Light => "Light",
            ThemeChoice::Dark => "Dark",
        })
    }
}

#[derive(Debug, Clone)]
pub enum DocsPublishMessage {
    Loaded(Result<Option<Box<DocSite>>, String>),
    TabSelected(PublishTab),
    SlugChanged(String),
    VisibilityChanged(bool),
    PasswordChanged(String),
    DomainChanged(String),
    SiteTitleChanged(String),
    LogoChanged(String),
    FaviconChanged(String),
    ColorChanged(String),
    ThemeChanged(ThemeChoice),
    FooterChanged(String),
    HidePoweredByToggled(bool),
    LinksAction(text_editor::Action),
    CssAction(text_editor::Action),
    OptionsChanged(PublishOptions),
    Save,
    Publish,
    Unpublish,
    VerifyDomain,
    Delete,
    CancelDelete,
    /// a request finished: the site as the server now has it (None after a
    /// delete), plus the toast to show
    Done(Result<Option<Box<DocSite>>, String>, &'static str),
    CopyLink(String),
    OpenLink(String),
    OpenCloud,
    /// switch to the cloud server this collection syncs with
    SwitchServer(String),
    Close,
}

#[derive(Debug)]
pub struct DocsPublishState {
    pub collection_id: usize,
    pub collection_name: String,
    /// None while the collection isn't uploaded to Rustrest Cloud
    pub cloud_collection_id: Option<String>,
    /// the cloud server this collection syncs with, when it isn't the active one
    pub other_server: Option<String>,
    pub signed_in: bool,
    pub loading: bool,
    pub busy: bool,
    pub error: Option<String>,
    pub site: Option<DocSite>,
    pub tab: PublishTab,
    pub confirm_delete: bool,

    // ---- form ----
    pub slug: String,
    pub password_protected: bool,
    /// a new password; empty keeps the stored one
    pub password: String,
    pub custom_domain: String,
    pub site_title: String,
    pub logo_url: String,
    pub favicon_url: String,
    pub primary_color: String,
    pub theme: ThemeChoice,
    pub footer_text: String,
    pub hide_powered_by: bool,
    /// one `Label | https://url` per line
    pub links: text_editor::Content,
    pub custom_css: text_editor::Content,
    pub options: PublishOptions,
}

impl DocsPublishState {
    pub fn new(
        collection_id: usize,
        collection_name: String,
        cloud_collection_id: Option<String>,
        signed_in: bool,
    ) -> Self {
        Self {
            collection_id,
            collection_name,
            loading: signed_in && cloud_collection_id.is_some(),
            cloud_collection_id,
            other_server: None,
            signed_in,
            busy: false,
            error: None,
            site: None,
            tab: PublishTab::General,
            confirm_delete: false,
            slug: String::new(),
            password_protected: false,
            password: String::new(),
            custom_domain: String::new(),
            site_title: String::new(),
            logo_url: String::new(),
            favicon_url: String::new(),
            primary_color: String::new(),
            theme: ThemeChoice::Auto,
            footer_text: String::new(),
            hide_powered_by: false,
            links: text_editor::Content::new(),
            custom_css: text_editor::Content::new(),
            options: PublishOptions::default(),
        }
    }

    /// fills the form from what the server has.
    pub fn apply_site(&mut self, site: Option<DocSite>) {
        self.password.clear();
        self.confirm_delete = false;
        let Some(site) = site else {
            self.site = None;
            return;
        };
        let b = &site.branding;
        self.slug = site.slug.clone();
        self.password_protected = site.visibility == DocVisibility::Password;
        self.custom_domain = site.custom_domain.clone().unwrap_or_default();
        self.site_title = b.site_title.clone();
        self.logo_url = b.logo_url.clone();
        self.favicon_url = b.favicon_url.clone();
        self.primary_color = b.primary_color.clone();
        self.theme = ThemeChoice::from_str(&b.theme);
        self.footer_text = b.footer_text.clone();
        self.hide_powered_by = b.hide_powered_by;
        let links: Vec<String> = b
            .header_links
            .iter()
            .map(|l| format!("{} | {}", l.label, l.url))
            .collect();
        self.links = text_editor::Content::with_text(&links.join("\n"));
        self.custom_css = text_editor::Content::with_text(&b.custom_css);
        self.site = Some(site);
    }

    /// header links parsed from the editor; lines without a `|` are skipped.
    pub fn header_links(&self) -> Vec<DocLink> {
        self.links
            .text()
            .lines()
            .filter_map(|line| {
                let (label, url) = line.split_once('|')?;
                let (label, url) = (label.trim(), url.trim());
                (!label.is_empty() || !url.is_empty()).then(|| DocLink {
                    label: label.to_string(),
                    url: url.to_string(),
                })
            })
            .collect()
    }

    pub fn branding(&self) -> DocBranding {
        DocBranding {
            site_title: self.site_title.trim().to_string(),
            logo_url: self.logo_url.trim().to_string(),
            favicon_url: self.favicon_url.trim().to_string(),
            primary_color: self.primary_color.trim().to_string(),
            theme: self.theme.as_str().to_string(),
            footer_text: self.footer_text.trim().to_string(),
            header_links: self.header_links(),
            custom_css: self.custom_css.text().trim_end().to_string(),
            hide_powered_by: self.hide_powered_by,
        }
    }

    fn has_password(&self) -> bool {
        self.site.as_ref().is_some_and(|s| s.has_password)
    }

    /// a password must exist (stored or typed) before protecting the site.
    pub fn password_missing(&self) -> bool {
        self.password_protected && !self.has_password() && self.password.is_empty()
    }
}

fn field<'a>(label: &'a str, input: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    row![
        text(label).size(13).width(Length::Fixed(LABEL_WIDTH)),
        container(input).width(Length::Fill),
    ]
    .spacing(10)
    .align_y(Alignment::Center)
    .into()
}

fn input<'a>(
    placeholder: &'a str,
    value: &'a str,
    on_change: impl Fn(String) -> DocsPublishMessage + 'a,
) -> Element<'a, Message> {
    text_input(placeholder, value)
        .on_input(move |v| Message::DocsPublish(on_change(v)))
        .size(13)
        .padding([7, 10])
        .into()
}

pub fn view_docs_publish_modal(
    state: &DocsPublishState,
    spinner_tick: u64,
) -> Element<'_, Message> {
    let wrap = Message::DocsPublish;

    let mut header = row![
        column![
            text("Publish Docs").size(18).font(semibold()),
            muted(format!(
                "Host {}'s documentation as a branded website.",
                state.collection_name
            )),
        ]
        .spacing(2)
        .width(Length::Fill),
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    if let Some(site) = &state.site {
        let colors = crate::theme::colors();
        header = header.push(if site.published {
            badge("LIVE", colors.success)
        } else {
            badge("NOT PUBLISHED", colors.text_muted)
        });
    }

    let body: Element<'_, Message> = if !state.signed_in || state.cloud_collection_id.is_none() {
        not_linked_view(state)
    } else if state.loading {
        container(spinner_with_label(spinner_tick, "Loading docs site..."))
            .padding(20)
            .into()
    } else {
        let tabs = PublishTab::ALL.iter().fold(
            row![].spacing(6).align_y(Alignment::Center),
            |bar, &tab| {
                let btn = button(text(tab.label()).size(13)).padding([4, 12]);
                bar.push(if tab == state.tab {
                    btn.style(subtab_style(true))
                } else {
                    btn.style(subtab_style(false))
                        .on_press(wrap(DocsPublishMessage::TabSelected(tab)))
                })
            },
        );
        let content = match state.tab {
            PublishTab::General => general_tab(state),
            PublishTab::Branding => branding_tab(state),
            PublishTab::Domain => domain_tab(state),
        };
        column![
            tabs,
            scrollable(container(content).padding(iced::Padding {
                right: 8.0,
                ..iced::Padding::ZERO
            }))
            .height(Length::Shrink),
        ]
        .spacing(14)
        .into()
    };

    // ---- footer ----
    let status: Element<'_, Message> = if let Some(err) = &state.error {
        fill_text(err.as_str(), 12)
            .style(|theme: &Theme| text::Style {
                color: Some(danger_text_color(theme)),
            })
            .into()
    } else if state.busy {
        container(spinner_with_label(spinner_tick, "Working..."))
            .width(Length::Fill)
            .into()
    } else {
        Space::new().width(Length::Fill).into()
    };

    let ready = state.signed_in && state.cloud_collection_id.is_some() && !state.loading;
    let idle = ready && !state.busy && !state.password_missing();
    let mut footer = row![status].spacing(8).align_y(Alignment::Center);
    footer = footer.push(
        button(text("Close").size(13))
            .on_press(wrap(DocsPublishMessage::Close))
            .padding([6, 14])
            .style(button::secondary),
    );
    if ready {
        footer = footer.push(
            button(text("Save Settings").size(13))
                .on_press_maybe(idle.then_some(wrap(DocsPublishMessage::Save)))
                .padding([6, 14])
                .style(button::secondary),
        );
        let publish_label = if state.site.as_ref().is_some_and(|s| s.published) {
            "Update Published Docs"
        } else {
            "Publish"
        };
        footer = footer.push(
            button(text(publish_label).size(13))
                .on_press_maybe(idle.then_some(wrap(DocsPublishMessage::Publish)))
                .padding([6, 14])
                .style(button::primary),
        );
    }

    card(
        column![
            header,
            divider(),
            container(body).max_height(BODY_MAX_HEIGHT),
            divider(),
            footer,
        ]
        .spacing(14)
        .padding(20)
        .width(Length::Fill),
        CARD_WIDTH,
    )
}

fn not_linked_view(state: &DocsPublishState) -> Element<'_, Message> {
    if let Some(server) = &state.other_server {
        return callout(
            column![
                fill_text(
                    format!("This collection syncs with {server}. Switch to that server to publish its docs."),
                    13,
                ),
                small_button("Switch Server")
                    .on_press(Message::DocsPublish(DocsPublishMessage::SwitchServer(
                        server.clone()
                    )))
                    .style(button::primary),
            ]
            .spacing(10),
            false,
        );
    }
    let message = if !state.signed_in {
        "Publishing hosts your docs on Rustrest Cloud. Sign in, upload this collection, then come back here to publish it."
    } else {
        "Publishing hosts your docs on Rustrest Cloud. Upload this collection to a team first, then come back here to publish it."
    };
    let action = if state.signed_in {
        "Upload to Cloud..."
    } else {
        "Sign in to Cloud..."
    };
    callout(
        column![
            fill_text(message, 13),
            small_button(action)
                .on_press(Message::DocsPublish(DocsPublishMessage::OpenCloud))
                .style(button::primary),
        ]
        .spacing(10),
        false,
    )
}

fn link_row<'a>(label: &'a str, url: &'a str) -> Element<'a, Message> {
    row![
        text(label).size(13).width(Length::Fixed(LABEL_WIDTH)),
        fill_text(url, 13).font(Font::MONOSPACE),
        small_button("Copy")
            .on_press(Message::DocsPublish(DocsPublishMessage::CopyLink(
                url.to_string()
            )))
            .style(button::secondary),
        small_button("Open")
            .on_press(Message::DocsPublish(DocsPublishMessage::OpenLink(
                url.to_string()
            )))
            .style(button::secondary),
    ]
    .spacing(8)
    .align_y(Alignment::Center)
    .into()
}

fn general_tab(state: &DocsPublishState) -> Element<'_, Message> {
    let wrap = Message::DocsPublish;
    let mut col = column![].spacing(16);

    // ---- status & links ----
    if let Some(site) = &state.site {
        let mut links = column![link_row("Public link", &site.url)].spacing(8);
        if let Some(domain_url) = &site.domain_url {
            links = links.push(link_row("Custom domain", domain_url));
        }
        let status = match (&site.published, &site.published_at) {
            (true, Some(at)) => format!("Live since your last publish ({}).", short_date(at)),
            (true, None) => "Live.".to_string(),
            (false, _) => "Not published: visitors get a 404 until you publish.".to_string(),
        };
        links = links.push(muted(status));
        let mut actions = row![Space::new().width(Length::Fill)].spacing(8);
        if site.published {
            actions = actions.push(
                small_button("Unpublish")
                    .on_press_maybe((!state.busy).then_some(wrap(DocsPublishMessage::Unpublish)))
                    .style(button::secondary),
            );
        }
        actions = actions.push(
            small_button("Delete Site...")
                .on_press_maybe((!state.busy).then_some(wrap(DocsPublishMessage::Delete)))
                .style(button::danger),
        );
        links = links.push(actions);
        if state.confirm_delete {
            links = links.push(callout(
                row![
                    fill_text(
                        "Delete this docs site? Its link stops working and the slug becomes free.",
                        12
                    ),
                    small_button("Cancel")
                        .on_press(wrap(DocsPublishMessage::CancelDelete))
                        .style(button::secondary),
                    small_button("Delete")
                        .on_press(wrap(DocsPublishMessage::Delete))
                        .style(button::danger),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
                true,
            ));
        }
        col = col.push(section("Site", None, links));
    } else {
        col = col.push(callout(
            fill_text(
                "This collection hasn't been published yet. Pick a URL and options below, then press Publish.",
                12,
            ),
            false,
        ));
    }

    // ---- address & access ----
    let mut access = column![
        field(
            "URL slug",
            input(
                "auto-generated from the collection name",
                &state.slug,
                DocsPublishMessage::SlugChanged
            )
        ),
        checkbox(state.password_protected)
            .label("Require a password to view")
            .text_size(13)
            .on_toggle(move |v| wrap(DocsPublishMessage::VisibilityChanged(v))),
    ]
    .spacing(10);
    if state.password_protected {
        let placeholder = if state.has_password() {
            "leave blank to keep the current password"
        } else {
            "at least 6 characters"
        };
        access = access.push(field(
            "Password",
            text_input(placeholder, &state.password)
                .on_input(move |v| wrap(DocsPublishMessage::PasswordChanged(v)))
                .secure(true)
                .size(13)
                .padding([7, 10]),
        ));
    }
    col = col.push(section("Access", None, access));

    // ---- content ----
    let options = state.options;
    let toggle = |label: &'static str, value: bool, apply: fn(&mut PublishOptions, bool)| {
        checkbox(value)
            .label(label)
            .text_size(13)
            .on_toggle(move |v| {
                let mut next = options;
                apply(&mut next, v);
                wrap(DocsPublishMessage::OptionsChanged(next))
            })
    };
    col = col.push(section(
        "Content",
        None,
        column![
            toggle("Example responses", options.include_examples, |o, v| o
                .include_examples =
                v),
            toggle(
                "Pre-request and test scripts",
                options.include_scripts,
                |o, v| o.include_scripts = v
            ),
            toggle(
                "Collection variables (may expose secrets)",
                options.include_variables,
                |o, v| o.include_variables = v
            ),
            muted("Header values are published as written; keep tokens in variables."),
        ]
        .spacing(8),
    ));

    col.into()
}

fn branding_tab(state: &DocsPublishState) -> Element<'_, Message> {
    let wrap = Message::DocsPublish;
    let identity = column![
        field(
            "Site title",
            input(
                &state.collection_name,
                &state.site_title,
                DocsPublishMessage::SiteTitleChanged
            )
        ),
        field(
            "Logo URL",
            input(
                "https://example.com/logo.svg",
                &state.logo_url,
                DocsPublishMessage::LogoChanged
            )
        ),
        field(
            "Favicon URL",
            input(
                "https://example.com/favicon.ico",
                &state.favicon_url,
                DocsPublishMessage::FaviconChanged
            )
        ),
        field(
            "Accent color",
            input(
                "#6366f1",
                &state.primary_color,
                DocsPublishMessage::ColorChanged
            )
        ),
        field(
            "Theme",
            pick_list(&ThemeChoice::ALL[..], Some(state.theme), move |t| {
                wrap(DocsPublishMessage::ThemeChanged(t))
            })
            .text_size(13)
            .padding([6, 10])
            .width(Length::Fill),
        ),
    ]
    .spacing(10);

    let links_editor = text_editor(&state.links)
        .placeholder("Website | https://example.com\nSupport | mailto:support@example.com")
        .on_action(move |a| wrap(DocsPublishMessage::LinksAction(a)))
        .size(13)
        .padding(8)
        .height(Length::Fixed(72.0));
    let chrome = column![
        muted("Header links, one \"Label | URL\" per line (up to 8)."),
        crate::ui::undo::editor(links_editor, &state.links),
        field(
            "Footer text",
            input(
                "© Acme Inc.",
                &state.footer_text,
                DocsPublishMessage::FooterChanged
            )
        ),
        checkbox(state.hide_powered_by)
            .label("Hide \"Powered by Rustrest\"")
            .text_size(13)
            .on_toggle(move |v| wrap(DocsPublishMessage::HidePoweredByToggled(v))),
    ]
    .spacing(10);

    let css_editor = text_editor(&state.custom_css)
        .placeholder(":root { --radius: 2px; }\nheader.top { background: #0b1020; }")
        .on_action(move |a| wrap(DocsPublishMessage::CssAction(a)))
        .font(Font::MONOSPACE)
        .size(12)
        .padding(8)
        .height(Length::Fixed(140.0));
    let css = column![
        muted("Applied after the built-in styles. Variables: --accent, --bg, --bg2, --fg, --muted, --border, --code, --radius."),
        crate::ui::undo::editor(css_editor, &state.custom_css),
    ]
    .spacing(8);

    column![
        section("Identity", None, identity),
        section("Header & footer", None, chrome),
        section("Custom CSS", None, css),
        muted("Branding changes go live when you save settings or publish."),
    ]
    .spacing(16)
    .into()
}

fn domain_tab(state: &DocsPublishState) -> Element<'_, Message> {
    let wrap = Message::DocsPublish;
    let mut col = column![
        field(
            "Domain",
            input("docs.example.com", &state.custom_domain, DocsPublishMessage::DomainChanged)
        ),
        muted("Serve the docs from your own domain. Save settings after changing it to get the DNS records."),
    ]
    .spacing(10);

    let Some(site) = &state.site else {
        return col.into();
    };
    let saved = site.custom_domain.as_deref().unwrap_or_default();
    let (Some(dns), true) = (
        &site.dns,
        saved == state.custom_domain.trim().to_lowercase(),
    ) else {
        if !state.custom_domain.trim().is_empty() {
            col = col.push(callout(
                fill_text("Save settings to get the DNS records for this domain.", 12),
                false,
            ));
        }
        return col.into();
    };

    let record = |kind: &'static str, name: &str, value: &str| -> Element<'_, Message> {
        let mono = |s: String| fill_text(s, 12).font(Font::MONOSPACE);
        column![
            row![
                text(kind)
                    .size(12)
                    .font(semibold())
                    .width(Length::Fixed(56.0)),
                mono(name.to_string()),
            ]
            .spacing(8),
            row![
                Space::new().width(Length::Fixed(56.0)),
                mono(value.to_string()),
                small_button("Copy")
                    .on_press(wrap(DocsPublishMessage::CopyLink(value.to_string())))
                    .style(button::secondary),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        ]
        .spacing(4)
        .into()
    };

    let colors = crate::theme::colors();
    let status: Element<'_, Message> = if site.domain_verified {
        row![
            badge("VERIFIED", colors.success),
            muted("The domain is live once its CNAME resolves and TLS is set up for it."),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .into()
    } else {
        row![
            badge("PENDING", colors.warning),
            muted("Add both records at your DNS provider, then verify."),
            small_button("Verify Domain")
                .on_press_maybe((!state.busy).then_some(wrap(DocsPublishMessage::VerifyDomain)))
                .style(button::primary),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .into()
    };

    let mut records = column![status].spacing(12);
    if !dns.cname_target.is_empty() {
        records = records.push(record("CNAME", &dns.cname_name, &dns.cname_target));
    }
    records = records.push(record("TXT", &dns.txt_name, &dns.txt_value));
    col = col.push(section("DNS records", None, records));
    col.into()
}

/// `2026-12-10T08:30:00Z` → `2026-12-10`
fn short_date(ts: &str) -> &str {
    ts.get(..10).unwrap_or(ts)
}
