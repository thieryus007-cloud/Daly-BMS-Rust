//! Bibliothèques JavaScript embarquées dans le binaire (React, ReactFlow), servies
//! sous `/static/vendor/<fichier>` : les pages fonctionnent sans accès à Internet.
//! Provenance, versions et empreintes : `static/vendor/README.md`.

use axum::{
    extract::Path,
    http::{header, StatusCode},
    response::{IntoResponse, Response},
};

/// (nom servi, type MIME, contenu). Le nom porte la version : cache d'un an.
const ASSETS: &[(&str, &str, &[u8])] = &[
    (
        "react-18.3.1.production.min.js",
        "text/javascript; charset=utf-8",
        include_bytes!("../../static/vendor/react-18.3.1.production.min.js"),
    ),
    (
        "react-dom-18.3.1.production.min.js",
        "text/javascript; charset=utf-8",
        include_bytes!("../../static/vendor/react-dom-18.3.1.production.min.js"),
    ),
    (
        "reactflow-11.11.4.umd.js",
        "text/javascript; charset=utf-8",
        include_bytes!("../../static/vendor/reactflow-11.11.4.umd.js"),
    ),
    (
        "reactflow-11.11.4.css",
        "text/css; charset=utf-8",
        include_bytes!("../../static/vendor/reactflow-11.11.4.css"),
    ),
];

pub(super) fn find(name: &str) -> Option<(&'static str, &'static [u8])> {
    ASSETS.iter().find(|(n, _, _)| *n == name).map(|(_, mime, body)| (*mime, *body))
}

/// `GET /static/vendor/{file}`
pub async fn vendor_asset(Path(file): Path<String>) -> Response {
    match find(&file) {
        Some((mime, body)) => (
            [
                (header::CONTENT_TYPE, mime),
                (header::CACHE_CONTROL, "public, max-age=31536000, immutable"),
            ],
            body,
        )
            .into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assets_are_present_and_named_with_version() {
        for (name, _, body) in ASSETS {
            assert!(!body.is_empty(), "{name} vide");
            assert!(name.contains("18.3.1") || name.contains("11.11.4"), "{name} sans version");
        }
        assert!(find("reactflow-11.11.4.umd.js").is_some());
        assert!(find("../Cargo.toml").is_none());
    }
}
