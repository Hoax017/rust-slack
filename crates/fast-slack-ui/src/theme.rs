use gpui::{Hsla, rgb, rgba};

/// Faithful Slack desktop color tokens (Aubergine Dark + Crisp Light modes).
#[derive(Debug, Clone, Copy)]
pub struct SlackTheme {
    pub is_dark: bool,
    // Top bar & far-left workspace/app rail (Slack Aubergine)
    pub top_bar_bg: Hsla,
    pub rail_bg: Hsla,
    pub rail_border: Hsla,
    pub rail_active_bg: Hsla,
    pub rail_hover_bg: Hsla,
    pub rail_text: Hsla,
    pub rail_text_muted: Hsla,
    // Conversation sidebar
    pub sidebar_bg: Hsla,
    pub sidebar_border: Hsla,
    pub sidebar_hover: Hsla,
    pub sidebar_active: Hsla,
    pub sidebar_text: Hsla,
    pub sidebar_text_active: Hsla,
    pub sidebar_text_muted: Hsla,
    // Main canvas & right pane
    pub canvas_bg: Hsla,
    pub surface_bg: Hsla,
    pub surface_hover: Hsla,
    pub border: Hsla,
    pub border_subtle: Hsla,
    pub text_primary: Hsla,
    pub text_secondary: Hsla,
    pub text_muted: Hsla,
    // Accents
    pub link_blue: Hsla,
    pub presence_green: Hsla,
    pub presence_away: Hsla,
    pub mention_red: Hsla,
    pub send_green: Hsla,
    pub send_green_hover: Hsla,
    pub reaction_bg: Hsla,
    pub reaction_active_bg: Hsla,
    pub reaction_active_border: Hsla,
    pub huddle_card_bg: Hsla,
    pub huddle_card_border: Hsla,
    pub code_bg: Hsla,
}

impl SlackTheme {
    pub fn aubergine_dark() -> Self {
        Self {
            is_dark: true,
            top_bar_bg: rgb(0x350D36).into(),
            rail_bg: rgb(0x3F0E40).into(),
            rail_border: rgba(0xFFFFFF1A).into(),
            rail_active_bg: rgba(0xFFFFFF2E).into(),
            rail_hover_bg: rgba(0xFFFFFF18).into(),
            rail_text: rgb(0xFFFFFF).into(),
            rail_text_muted: rgba(0xFFFFFFB8).into(),

            sidebar_bg: rgb(0x19171D).into(),
            sidebar_border: rgb(0x2C2933).into(),
            sidebar_hover: rgb(0x27242C).into(),
            sidebar_active: rgb(0x1164A3).into(),
            sidebar_text: rgb(0xCFC3CF).into(),
            sidebar_text_active: rgb(0xFFFFFF).into(),
            sidebar_text_muted: rgb(0x9A8F9B).into(),

            canvas_bg: rgb(0x1A1D21).into(),
            surface_bg: rgb(0x222529).into(),
            surface_hover: rgb(0x26292E).into(),
            border: rgb(0x383A3F).into(),
            border_subtle: rgb(0x2B2D31).into(),
            text_primary: rgb(0xD1D2D3).into(),
            text_secondary: rgb(0xABABAD).into(),
            text_muted: rgb(0x7C7E82).into(),

            link_blue: rgb(0x1D9BD1).into(),
            presence_green: rgb(0x2BAC76).into(),
            presence_away: rgb(0xE8912D).into(),
            mention_red: rgb(0xCD2553).into(),
            send_green: rgb(0x007A5A).into(),
            send_green_hover: rgb(0x148567).into(),
            reaction_bg: rgb(0x222529).into(),
            reaction_active_bg: rgba(0x1D9BD12E).into(),
            reaction_active_border: rgb(0x1D9BD1).into(),
            huddle_card_bg: rgb(0x14362A).into(),
            huddle_card_border: rgb(0x2BAC76).into(),
            code_bg: rgb(0x26292E).into(),
        }
    }

    pub fn aubergine_light() -> Self {
        Self {
            is_dark: false,
            top_bar_bg: rgb(0x350D36).into(),
            rail_bg: rgb(0x3F0E40).into(),
            rail_border: rgba(0xFFFFFF1A).into(),
            rail_active_bg: rgba(0xFFFFFF2E).into(),
            rail_hover_bg: rgba(0xFFFFFF18).into(),
            rail_text: rgb(0xFFFFFF).into(),
            rail_text_muted: rgba(0xFFFFFFC0).into(),

            sidebar_bg: rgb(0x3F0E40).into(),
            sidebar_border: rgb(0x522653).into(),
            sidebar_hover: rgb(0x350D36).into(),
            sidebar_active: rgb(0x1164A3).into(),
            sidebar_text: rgba(0xFFFFFFCC).into(),
            sidebar_text_active: rgb(0xFFFFFF).into(),
            sidebar_text_muted: rgba(0xFFFFFF99).into(),

            canvas_bg: rgb(0xFFFFFF).into(),
            surface_bg: rgb(0xF8F8F8).into(),
            surface_hover: rgb(0xF2F2F2).into(),
            border: rgb(0xDDDDDD).into(),
            border_subtle: rgb(0xECECEC).into(),
            text_primary: rgb(0x1D1C1D).into(),
            text_secondary: rgb(0x616061).into(),
            text_muted: rgb(0x868686).into(),

            link_blue: rgb(0x1264A3).into(),
            presence_green: rgb(0x2BAC76).into(),
            presence_away: rgb(0xE8912D).into(),
            mention_red: rgb(0xCD2553).into(),
            send_green: rgb(0x007A5A).into(),
            send_green_hover: rgb(0x148567).into(),
            reaction_bg: rgb(0xF2F2F2).into(),
            reaction_active_bg: rgba(0x1264A31F).into(),
            reaction_active_border: rgb(0x1264A3).into(),
            huddle_card_bg: rgb(0x14362A).into(),
            huddle_card_border: rgb(0x2BAC76).into(),
            code_bg: rgb(0xF4F4F4).into(),
        }
    }
}
