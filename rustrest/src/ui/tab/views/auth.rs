//! The Authorization tab: a type dropdown, and the field set for whichever type is selected.

use super::super::Tab;
use super::super::auth_form::AuthFormState;
use super::super::messages::{AuthMessage, TabMessage};
use crate::message::MultilineFieldKind;
use crate::ui::context_menu::TabFieldTarget;
use crate::ui::multiline_input::multiline_input;
use crate::ui::spinner::spinner_with_label;
use crate::ui::var_assist::var_input;
use iced::widget::{Space, button, column, pick_list, row, text};
use iced::{Alignment, Element, Length};
use rustrest_core::{
    AuthLocation, AuthType, ClientAuthStyle, JwtAlgorithm, OAuth1SignatureMethod, OAuth2GrantType,
};

const LABEL_WIDTH: f32 = 150.0;

fn field_row<'a, Message: 'a>(label: &'a str, input: Element<'a, Message>) -> Element<'a, Message> {
    row![
        text(label).size(12).width(Length::Fixed(LABEL_WIDTH)),
        input
    ]
    .spacing(10)
    .align_y(Alignment::Center)
    .into()
}

fn hint<'a, Message: 'a>(text_str: &'a str) -> Element<'a, Message> {
    text(text_str)
        .size(11)
        .color(crate::theme::colors().text_muted)
        .into()
}

/// a request tab's Authorization pane.
pub fn render_auth_pane<'a, Message>(
    tab: &'a Tab,
    wrap_msg: impl Fn(TabMessage) -> Message + Copy + 'static,
    multiline_height: impl Fn(MultilineFieldKind) -> f32 + Copy + 'a,
    on_multiline_resize_start: impl Fn(MultilineFieldKind) -> Message + Copy + 'a,
    spinner_tick: u64,
) -> Element<'a, Message>
where
    Message: Clone + 'a,
{
    render_auth_form(
        &tab.request_auth,
        AuthFormContext {
            tab_id: tab.id,
            auth_types: &AuthType::ALL,
            no_auth_note: "This request does not use any authorization.",
            inherit_note: "This request uses its collection's authorization.                            Set it on the collection's Authorization tab.",
        },
        move |m| wrap_msg(TabMessage::Auth(m)),
        move |target, text| wrap_msg(TabMessage::ShowFieldContextMenu(target, text)),
        multiline_height,
        on_multiline_resize_start,
        spinner_tick,
    )
}

/// what differs between the request and collection Authorization panes.
pub struct AuthFormContext {
    /// the tab showing the form, keying its resizable multiline fields
    pub tab_id: usize,
    pub auth_types: &'static [AuthType],
    pub no_auth_note: &'static str,
    pub inherit_note: &'static str,
}

/// the auth type picker plus the fields for the selected type, for any
/// `AuthFormState` (a request's or a collection's).
pub fn render_auth_form<'a, Message>(
    form: &'a AuthFormState,
    ctx: AuthFormContext,
    wrap_auth: impl Fn(AuthMessage) -> Message + Copy + 'static,
    on_context_menu: impl Fn(TabFieldTarget, String) -> Message + Copy + 'a,
    multiline_height: impl Fn(MultilineFieldKind) -> f32 + Copy + 'a,
    on_multiline_resize_start: impl Fn(MultilineFieldKind) -> Message + Copy + 'a,
    spinner_tick: u64,
) -> Element<'a, Message>
where
    Message: Clone + 'a,
{
    let tab_id = ctx.tab_id;

    // built-in types, then one entry per plugin-provided auth type
    let providers = crate::plugin_auth::providers();
    let mut choices: Vec<AuthChoice> = ctx
        .auth_types
        .iter()
        .copied()
        .map(AuthChoice::Builtin)
        .collect();
    choices.extend(providers.iter().map(|p| AuthChoice::Plugin {
        plugin_id: p.plugin_id.clone(),
        provider_id: p.def.id.clone(),
        label: p.def.label.clone(),
    }));
    let selected = if form.auth_type == AuthType::Plugin {
        choices
            .iter()
            .find(|c| {
                matches!(c, AuthChoice::Plugin { plugin_id, provider_id, .. }
                    if *plugin_id == form.plugin_id && *provider_id == form.plugin_provider)
            })
            .cloned()
            .unwrap_or_else(|| AuthChoice::Plugin {
                plugin_id: form.plugin_id.clone(),
                provider_id: form.plugin_provider.clone(),
                label: format!("{} (unavailable)", form.plugin_provider),
            })
    } else {
        AuthChoice::Builtin(form.auth_type)
    };

    let type_picker = pick_list(choices, Some(selected), move |choice| match choice {
        AuthChoice::Builtin(t) => wrap_auth(AuthMessage::TypeChanged(t)),
        AuthChoice::Plugin {
            plugin_id,
            provider_id,
            ..
        } => wrap_auth(AuthMessage::PluginProviderSelected {
            plugin_id,
            provider_id,
        }),
    })
    .padding(8);

    let content = column![type_picker].spacing(14).width(Length::Fill);

    let fields: Element<'a, Message> = match form.auth_type {
        AuthType::Inherit => text(ctx.inherit_note)
            .color(crate::theme::colors().text_muted)
            .into(),

        AuthType::NoAuth => text(ctx.no_auth_note)
            .color(crate::theme::colors().text_muted)
            .into(),

        AuthType::Custom => multiline_input(
            "Authorization: ...",
            &form.custom_raw,
            10,
            multiline_height(MultilineFieldKind::Auth(tab_id)),
            move |action| wrap_auth(AuthMessage::CustomRawAction(action)),
            on_context_menu(TabFieldTarget::AuthCustom, form.custom_raw.text()),
            on_multiline_resize_start(MultilineFieldKind::Auth(tab_id)),
        ),

        AuthType::Bearer => column![field_row(
            "Token",
            var_input("your_token_here", &form.bearer_token)
                .on_input(move |v| wrap_auth(AuthMessage::BearerTokenChanged(v)))
                .padding(8)
                .into(),
        )]
        .spacing(10)
        .into(),

        AuthType::ApiKey => column![
            field_row(
                "Key",
                var_input("X-API-Key", &form.api_key_key)
                    .on_input(move |v| wrap_auth(AuthMessage::ApiKeyKeyChanged(v)))
                    .padding(8)
                    .into(),
            ),
            field_row(
                "Value",
                var_input("your_api_key", &form.api_key_value)
                    .on_input(move |v| wrap_auth(AuthMessage::ApiKeyValueChanged(v)))
                    .padding(8)
                    .into(),
            ),
            field_row(
                "Add to",
                pick_list(&AuthLocation::ALL[..], Some(form.api_key_add_to), move |v| {
                    wrap_auth(AuthMessage::ApiKeyAddToChanged(v))
                })
                .padding(8)
                .into(),
            ),
        ]
        .spacing(10)
        .into(),

        AuthType::Basic => column![
            field_row(
                "Username",
                var_input("username", &form.basic_username)
                    .on_input(move |v| wrap_auth(AuthMessage::BasicUsernameChanged(v)))
                    .padding(8)
                    .into(),
            ),
            field_row(
                "Password",
                var_input("password", &form.basic_password)
                    .on_input(move |v| wrap_auth(AuthMessage::BasicPasswordChanged(v)))
                    .secure(true)
                    .padding(8)
                    .into(),
            ),
        ]
        .spacing(10)
        .into(),

        AuthType::JwtBearer => {
            let payload_editor = multiline_input(
                r#"{"sub": "1234567890"}"#,
                &form.jwt_payload,
                10,
                multiline_height(MultilineFieldKind::AuthJwtPayload(tab_id)),
                move |action| wrap_auth(AuthMessage::JwtPayloadAction(action)),
                on_context_menu(TabFieldTarget::AuthJwtPayload, form.jwt_payload.text()),
                on_multiline_resize_start(MultilineFieldKind::AuthJwtPayload(tab_id)),
            );

            column![
                field_row(
                    "Algorithm",
                    pick_list(&JwtAlgorithm::ALL[..], Some(form.jwt_algorithm), move |v| {
                        wrap_auth(AuthMessage::JwtAlgorithmChanged(v))
                    })
                    .padding(8)
                    .into(),
                ),
                field_row(
                    "Secret",
                    var_input("your_secret", &form.jwt_secret)
                        .on_input(move |v| wrap_auth(AuthMessage::JwtSecretChanged(v)))
                        .secure(true)
                        .padding(8)
                        .into(),
                ),
                field_row(
                    "Header Prefix",
                    var_input("Bearer", &form.jwt_header_prefix)
                        .on_input(move |v| wrap_auth(AuthMessage::JwtHeaderPrefixChanged(v)))
                        .padding(8)
                        .into(),
                ),
                field_row(
                    "Add to",
                    pick_list(&AuthLocation::ALL[..], Some(form.jwt_add_to), move |v| {
                        wrap_auth(AuthMessage::JwtAddToChanged(v))
                    })
                    .padding(8)
                    .into(),
                ),
                text("Payload").size(12),
                payload_editor,
                hint("Signed locally (HS256/384/512) into a JWT and sent as the token - the payload above becomes its claims."),
            ]
            .spacing(10)
            .into()
        }

        AuthType::OAuth1 => column![
            field_row(
                "Signature Method",
                pick_list(
                    &OAuth1SignatureMethod::ALL[..],
                    Some(form.oauth1_signature_method),
                    move |v| wrap_auth(AuthMessage::OAuth1SignatureMethodChanged(v)),
                )
                .padding(8)
                .into(),
            ),
            field_row(
                "Consumer Key",
                var_input("consumer key", &form.oauth1_consumer_key)
                    .on_input(move |v| wrap_auth(AuthMessage::OAuth1ConsumerKeyChanged(v)))
                    .padding(8)
                    .into(),
            ),
            field_row(
                "Consumer Secret",
                var_input("consumer secret", &form.oauth1_consumer_secret)
                    .on_input(move |v| wrap_auth(AuthMessage::OAuth1ConsumerSecretChanged(v)))
                    .secure(true)
                    .padding(8)
                    .into(),
            ),
            field_row(
                "Access Token",
                var_input("token (optional)", &form.oauth1_token)
                    .on_input(move |v| wrap_auth(AuthMessage::OAuth1TokenChanged(v)))
                    .padding(8)
                    .into(),
            ),
            field_row(
                "Token Secret",
                var_input("token secret (optional)", &form.oauth1_token_secret)
                    .on_input(move |v| wrap_auth(AuthMessage::OAuth1TokenSecretChanged(v)))
                    .secure(true)
                    .padding(8)
                    .into(),
            ),
            field_row(
                "Realm",
                var_input("realm (optional)", &form.oauth1_realm)
                    .on_input(move |v| wrap_auth(AuthMessage::OAuth1RealmChanged(v)))
                    .padding(8)
                    .into(),
            ),
            field_row(
                "Add params to",
                pick_list(&AuthLocation::ALL[..], Some(form.oauth1_add_to), move |v| {
                    wrap_auth(AuthMessage::OAuth1AddToChanged(v))
                })
                .padding(8)
                .into(),
            ),
            hint("Signs the request per RFC 5849. RSA-SHA1 isn't supported - use HMAC-SHA1 or PLAINTEXT."),
        ]
        .spacing(10)
        .into(),

        AuthType::OAuth2 => {
            let mut col = column![field_row(
                "Grant Type",
                pick_list(&OAuth2GrantType::ALL[..], Some(form.oauth2_grant_type), move |v| {
                    wrap_auth(AuthMessage::OAuth2GrantTypeChanged(v))
                })
                .padding(8)
                .into(),
            )]
            .spacing(10);

            if form.oauth2_grant_type == OAuth2GrantType::ClientCredentials {
                col = col
                    .push(field_row(
                        "Token URL",
                        var_input("https://auth.example.com/oauth/token", &form.oauth2_token_url)
                            .on_input(move |v| wrap_auth(AuthMessage::OAuth2TokenUrlChanged(v)))
                            .padding(8)
                            .into(),
                    ))
                    .push(field_row(
                        "Client ID",
                        var_input("client id", &form.oauth2_client_id)
                            .on_input(move |v| wrap_auth(AuthMessage::OAuth2ClientIdChanged(v)))
                            .padding(8)
                            .into(),
                    ))
                    .push(field_row(
                        "Client Secret",
                        var_input("client secret", &form.oauth2_client_secret)
                            .on_input(move |v| wrap_auth(AuthMessage::OAuth2ClientSecretChanged(v)))
                            .secure(true)
                            .padding(8)
                            .into(),
                    ))
                    .push(field_row(
                        "Scope",
                        var_input("scope (optional)", &form.oauth2_scope)
                            .on_input(move |v| wrap_auth(AuthMessage::OAuth2ScopeChanged(v)))
                            .padding(8)
                            .into(),
                    ))
                    .push(field_row(
                        "Client Authentication",
                        pick_list(
                            &ClientAuthStyle::ALL[..],
                            Some(form.oauth2_client_auth),
                            move |v| wrap_auth(AuthMessage::OAuth2ClientAuthChanged(v)),
                        )
                        .padding(8)
                        .into(),
                    ));

                let fetch_control: Element<'a, Message> = if form.oauth2_fetching_token {
                    spinner_with_label(spinner_tick, "Fetching token...")
                } else {
                    let can_fetch = !form.oauth2_token_url.trim().is_empty()
                        && !form.oauth2_client_id.trim().is_empty();
                    button(text("Get New Access Token").size(13))
                        .style(button::secondary)
                        .padding([6, 12])
                        .on_press_maybe(
                            can_fetch.then(|| wrap_auth(AuthMessage::OAuth2FetchToken)),
                        )
                        .into()
                };
                col = col.push(row![fetch_control, Space::new().width(Length::Fill)]);
            }

            col = col
                .push(field_row(
                    "Access Token",
                    var_input("access token", &form.oauth2_access_token)
                        .on_input(move |v| wrap_auth(AuthMessage::OAuth2AccessTokenChanged(v)))
                        .padding(8)
                        .into(),
                ))
                .push(field_row(
                    "Header Prefix",
                    var_input("Bearer", &form.oauth2_header_prefix)
                        .on_input(move |v| wrap_auth(AuthMessage::OAuth2HeaderPrefixChanged(v)))
                        .padding(8)
                        .into(),
                ))
                .push(field_row(
                    "Add to",
                    pick_list(&AuthLocation::ALL[..], Some(form.oauth2_add_to), move |v| {
                        wrap_auth(AuthMessage::OAuth2AddToChanged(v))
                    })
                    .padding(8)
                    .into(),
                ));

            if form.oauth2_access_token.trim().is_empty() {
                col = col.push(hint(
                    "No access token yet - paste one, or use Client Credentials and fetch one above.",
                ));
            }

            col.into()
        }

        AuthType::Plugin => {
            let provider = providers
                .into_iter()
                .find(|p| p.plugin_id == form.plugin_id && p.def.id == form.plugin_provider);
            match provider {
                None => text(format!(
                    "This auth type comes from the plugin '{}', which isn't installed or is \
                     disabled. Install or enable it to send this request.",
                    form.plugin_id
                ))
                .color(crate::theme::colors().text_muted)
                .into(),
                Some(provider) => {
                    let mut col = column![].spacing(10);
                    if !provider.def.description.trim().is_empty() {
                        col = col.push(
                            text(provider.def.description.clone())
                                .size(11)
                                .color(crate::theme::colors().text_muted),
                        );
                    }
                    for field in provider.def.fields {
                        let key = field.key.clone();
                        let input = var_input(&field.placeholder, form.plugin_field(&field.key))
                            .on_input(move |v| {
                                wrap_auth(AuthMessage::PluginFieldChanged(key.clone(), v))
                            })
                            .secure(field.secret)
                            .padding(8);
                        col = col.push(
                            row![
                                text(field.label).size(12).width(Length::Fixed(LABEL_WIDTH)),
                                input
                            ]
                            .spacing(10)
                            .align_y(Alignment::Center),
                        );
                    }
                    col.push(
                        text(format!("Provided by the '{}' plugin.", provider.plugin_id))
                            .size(11)
                            .color(crate::theme::colors().text_muted),
                    )
                    .into()
                }
            }
        }
    };

    content.push(fields).into()
}

/// an entry in the auth type picker: a built-in type, or a plugin's provider.
#[derive(Debug, Clone, PartialEq, Eq)]
enum AuthChoice {
    Builtin(AuthType),
    Plugin {
        plugin_id: String,
        provider_id: String,
        label: String,
    },
}

impl std::fmt::Display for AuthChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Builtin(t) => write!(f, "{t}"),
            Self::Plugin { label, .. } => f.write_str(label),
        }
    }
}
