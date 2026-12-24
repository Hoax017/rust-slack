//! Thin outline icons of the rail and of its "Créer" menu.

/// Icons drawn on a 24 px grid with a 1.5 px line.
pub fn icon(path: &str) -> Option<&'static str> {
    macro_rules! thin {
        ($body:literal) => {
            concat!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round">"#,
                $body,
                "</svg>"
            )
        };
    }
    Some(match path {
        "icons/rail/slackbot.svg" => thin!(
            r#"<rect x="4" y="7" width="16" height="13" rx="5"/><path d="M12 7V4"/><circle cx="12" cy="3" r="1"/><path d="M9 12v1M15 12v1M9.5 16.5c1.500 1 3.500 1 5 0"/>"#
        ),
        "icons/rail/home.svg" => thin!(
            r#"<path d="M3.500 10.500 12 3.500l8.500 7V19a1.500 1.500 0 0 1-1.500 1.500h-4.500V15h-5v5.500H5A1.500 1.500 0 0 1 3.500 19Z"/>"#
        ),
        "icons/rail/dms.svg" => thin!(
            r#"<path d="M14 9a5.500 5.500 0 1 0-10 3.200L3.500 15.500l3.200-.8A5.500 5.500 0 0 0 14 9Z"/><path d="M15.500 9.500a5 5 0 0 1 4.300 7.700l.7 3.300-3.200-.9a5 5 0 0 1-6.600-2"/>"#
        ),
        "icons/rail/activity.svg" => thin!(
            r#"<path d="M18 9a6 6 0 0 0-12 0c0 6-2.500 8-2.500 8h17S18 15 18 9M10 20.500a2.200 2.200 0 0 0 4 0"/>"#
        ),
        "icons/rail/files.svg" => thin!(
            r#"<path d="M13 3H7a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V9Z"/><path d="M13 3v6h6"/>"#
        ),
        "icons/rail/lists.svg" => thin!(
            r#"<path d="m4 6 1.500 1.500L8 5M4 12l1.500 1.500L8 11M4 18l1.500 1.500L8 17M11 6.500h9M11 12.500h9M11 18.500h9"/>"#
        ),
        "icons/rail/agents.svg" => thin!(
            r#"<path d="M10 3.500 12 9l5.500 2-5.500 2-2 5.500L8 13l-5.500-2L8 9ZM18 15.500l1 2.500 2.500 1-2.500 1-1 2.500-1-2.500-2.500-1 2.500-1Z"/>"#
        ),
        "icons/workflow.svg" => thin!(
            r#"<rect x="3" y="3.500" width="7" height="6" rx="1.500"/><rect x="14" y="14.500" width="7" height="6" rx="1.500"/><path d="M10 6.500h5.500a2 2 0 0 1 2 2v6"/>"#
        ),
        "icons/invite.svg" => thin!(
            r#"<circle cx="9" cy="8" r="4"/><path d="M2.500 20.500a6.500 6.500 0 0 1 13 0M18.500 8v6M15.500 11h6"/>"#
        ),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use crate::assets::SlackAssets;
    use gpui::AssetSource;

    #[test]
    fn every_icon_of_the_rail_and_its_menu_exists() {
        let sources = [include_str!("rail.rs"), include_str!("create_menu.rs")];
        let paths: Vec<&str> = sources
            .iter()
            .flat_map(|s| s.split('"'))
            .filter(|p| p.starts_with("icons/") && p.ends_with(".svg"))
            .collect();
        assert!(paths.len() > 10);
        for path in paths {
            assert!(SlackAssets.load(path).unwrap().is_some(), "{path}");
        }
    }
}
