//! Orders about how websites treat their visitors.

use serde::{Deserialize, Serialize};

/// What happens with one website.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "order",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum SiteOrder {
    /// Changes a website. Whatever is missing stays as it is.
    ShapeSite {
        /// Its name.
        name: String,
        /// The Cube with the pages and its port, for example `web:8080`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        to: Option<String>,
        /// Paths with pages from other Cubes, for example `/api=api:8080`, with commas
        /// between them.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        paths: Option<String>,
        /// Networks whose visitors get in, with commas between them. Empty for everybody.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from: Option<String>,
        /// Whether visitors need a name and a password, `on` or `off`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        login: Option<String>,
        /// Largest upload in MiB, or `any`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        upload: Option<String>,
        /// Longest answer in seconds, or `any`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        answer: Option<String>,
        /// Longest silence in seconds, or `any` for the usual one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        silence: Option<String>,
        /// Name of a website to which all visitors are sent on, or `none`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        onward: Option<String>,
        /// Whether browsers only use encrypted connections from now on, `on` or `off`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        strict: Option<String>,
    },
    /// Lets a visitor in who knows this password.
    SetVisitor {
        /// Name of the website.
        name: String,
        /// How the visitor is called.
        account: String,
        /// **Secret.**
        password: String,
    },
    /// Does not let this one in any more.
    RemoveVisitor {
        /// Name of the website.
        name: String,
        /// How the visitor is called.
        account: String,
    },
}
