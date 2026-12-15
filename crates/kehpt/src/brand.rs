//! Self-contained UI assets. A proof gallery must also work directly from disk.
use std::sync::LazyLock;

macro_rules! asset {
    ($file:literal) => {
        include_bytes!(concat!("../../../kehpt/ui/brand/", $file))
    };
}

static HEAD: LazyLock<String> = LazyLock::new(|| {
    let mut css = concat!(
        include_str!("../../../kehpt/ui/brand/theme.css"),
        include_str!("../../../kehpt/ui/brand/horizon.css")
    )
    .to_owned();
    for (path, mime, bytes) in [
        (
            "../Type/Quicksand.ttf",
            "font/ttf",
            &asset!("Quicksand.ttf")[..],
        ),
        (
            "../Type/Inter-Latin.woff2",
            "font/woff2",
            &asset!("Inter-Latin.woff2")[..],
        ),
        (
            "../Type/InstrumentSerif-Italic-Latin.woff2",
            "font/woff2",
            &asset!("InstrumentSerif-Italic-Latin.woff2")[..],
        ),
        (
            "Signature-Reverse.svg",
            "image/svg+xml",
            &asset!("Signature-Reverse.svg")[..],
        ),
        (
            "Signature-Ink.svg",
            "image/svg+xml",
            &asset!("Signature-Ink.svg")[..],
        ),
    ] {
        css = css.replace(
            path,
            &format!("data:{mime};base64,{}", base64::encode(bytes)),
        );
    }
    let icon = base64::encode(asset!("favicon.svg"));
    let notices = concat!(
        include_str!("../../../kehpt/ui/brand/OFL-Quicksand.txt"),
        include_str!("../../../kehpt/ui/brand/OFL-Inter.txt"),
        include_str!("../../../kehpt/ui/brand/OFL-InstrumentSerif.txt")
    );
    format!(
        r#"<link rel="icon" href="data:image/svg+xml;base64,{icon}"><style>{css}/*{notices}*/</style>"#
    )
});

pub fn embed(page: &str) -> String {
    page.replacen("<!-- Horizon -->", HEAD.as_str(), 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offline_assets_are_complete() {
        for template in [
            include_str!("../../../kehpt/ui/templates/review.html"),
            include_str!("../../../kehpt/ui/templates/edit.html"),
            include_str!("../../../kehpt/ui/templates/proof.html"),
            include_str!("../../../kehpt/ui/templates/library.html"),
            include_str!("../../../kehpt/ui/templates/cloud.html"),
            include_str!("../../../kehpt/ui/templates/transcript.html"),
        ] {
            let page = embed(template);
            assert_eq!(page.matches("data:font/woff2;base64,").count(), 2);
            assert_eq!(page.matches("data:image/svg+xml;base64,").count(), 3);
            assert_eq!(page.matches("data:font/ttf;base64,").count(), 1);
            assert!(page.contains("--font-rounded: Quicksand"));
            assert!(page.contains("The Quicksand Project Authors"));
            assert!(page.contains("SIL OPEN FONT LICENSE"));
            assert!(!page.contains("../Type/") && !page.contains("<!-- Horizon -->"));
        }
    }
}
