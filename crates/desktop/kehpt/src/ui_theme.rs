//! Keep exported galleries and local views fully usable offline.
use std::sync::LazyLock;

const CSS: &str = include_str!("../../../../kehpt/ui/theme.css");
static HEAD: LazyLock<String> = LazyLock::new(|| {
    let icon = base64::encode(include_bytes!("../../../../kehpt/ui/favicon.svg"));
    format!(r#"<link rel="icon" href="data:image/svg+xml;base64,{icon}"><style>{CSS}</style>"#)
});

pub fn embed(page: &str) -> String {
    page.replacen("<!-- Theme -->", HEAD.as_str(), 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_views_use_the_same_offline_system_theme() {
        for template in [
            include_str!("../../../../kehpt/ui/templates/review.html"),
            include_str!("../../../../kehpt/ui/templates/edit.html"),
            include_str!("../../../../kehpt/ui/templates/proof.html"),
            include_str!("../../../../kehpt/ui/templates/library.html"),
            include_str!("../../../../kehpt/ui/templates/cloud.html"),
            include_str!("../../../../kehpt/ui/templates/transcript.html"),
            include_str!("../../../../kehpt/ui/templates/duplicates.html"),
            include_str!("../../../../kehpt/ui/templates/people.html"),
        ] {
            let page = embed(template);
            assert_eq!(page.matches(HEAD.as_str()).count(), 1);
            assert_eq!(embed(&page), page);
            assert!(!page.contains("@font-face"));
            assert!(!page.contains("<!-- Theme -->"));
            assert!(!page.contains("data-theme=\"dark\""));
        }
    }
}
