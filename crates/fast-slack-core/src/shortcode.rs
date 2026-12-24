//! Slack's emoji shortcodes, including the ones the `emojis` crate does not know.

/// Slack-only names and the crate's shortcode for the same emoji.
const ALIASES: &[(&str, &str)] = &[
    ("simple_smile", "slightly_smiling_face"),
    ("thinking_face", "thinking"),
    ("hugging_face", "hugs"),
    ("face_with_rolling_eyes", "roll_eyes"),
    ("zipper_mouth_face", "zipper_mouth_face"),
    ("rolling_on_the_floor_laughing", "rofl"),
    ("face_with_raised_eyebrow", "raised_eyebrow"),
    ("the_horns", "metal"),
    ("sign_of_the_horns", "metal"),
    ("spock-hand", "vulcan_salute"),
    ("large_blue_circle", "large_blue_circle"),
    ("knife_fork_plate", "plate_with_cutlery"),
    ("male-technologist", "man_technologist"),
    ("female-technologist", "woman_technologist"),
    ("woman-shrugging", "woman_shrugging"),
    ("man-shrugging", "man_shrugging"),
    ("woman-raising-hand", "raising_hand_woman"),
    ("man-raising-hand", "raising_hand_man"),
    ("woman-facepalming", "woman_facepalming"),
    ("man-facepalming", "man_facepalming"),
];

/// Two-letter names Slack accepts as flags. Other pairs (`:tm:`, `:cl:`) are
/// not flags.
const SHORT_FLAGS: &[&str] = &["cn", "de", "es", "fr", "gb", "uk", "it", "jp", "kr", "ru", "us"];

/// The emoji behind a shortcode, with or without colons and skin tone.
pub fn emoji_char(name: &str) -> Option<&'static str> {
    let name = name.trim_matches(':');
    let name = name.split("::").next().unwrap_or(name);
    if let Some(e) = emojis::get_by_shortcode(name) {
        return Some(e.as_str());
    }
    if let Some(country) = name.strip_prefix("flag-") {
        return match country {
            "england" => tag_flag("gbeng"),
            "scotland" => tag_flag("gbsct"),
            "wales" => tag_flag("gbwls"),
            code => flag(code),
        };
    }
    if SHORT_FLAGS.contains(&name) {
        return flag(if name == "uk" { "gb" } else { name });
    }
    ALIASES
        .iter()
        .find(|(slack, _)| *slack == name)
        .and_then(|(_, known)| emojis::get_by_shortcode(known))
        .map(|e| e.as_str())
}

/// A country code written as two regional indicator letters.
fn flag(code: &str) -> Option<&'static str> {
    if code.len() != 2 || !code.bytes().all(|b| b.is_ascii_lowercase()) {
        return None;
    }
    let letters: String = code
        .bytes()
        .filter_map(|b| char::from_u32(0x1F1E6 + u32::from(b - b'a')))
        .collect();
    emojis::get(&letters).map(|e| e.as_str())
}

/// A subdivision flag: a black flag followed by tag letters.
fn tag_flag(code: &str) -> Option<&'static str> {
    let mut s = String::from('\u{1F3F4}');
    s.extend(code.bytes().filter_map(|b| char::from_u32(0xE0000 + u32::from(b))));
    s.push('\u{E007F}');
    emojis::get(&s).map(|e| e.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slack_names_resolve() {
        for name in ["flag-ru", ":flag-ru:", "ru"] {
            assert_eq!(emoji_char(name), Some("🇷🇺"), "{name}");
        }
        assert_eq!(emoji_char("flag-br"), Some("🇧🇷"));
        assert_eq!(emoji_char("uk"), Some("🇬🇧"));
        assert!(emoji_char("flag-scotland").is_some());
        assert_eq!(emoji_char("+1::skin-tone-2"), Some("👍"));
        for (slack, _) in ALIASES {
            assert!(emoji_char(slack).is_some(), "{slack}");
        }
        assert_eq!(emoji_char("flag-zz"), None);
        assert_eq!(emoji_char("party-parrot"), None);
    }
}
