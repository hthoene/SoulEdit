//! What the items of a player do.

use serde::{Deserialize, Serialize};
use souledit_core::clipboard::HeldClipboard;
use souledit_core::common::context::Captured;

/// A brush on a kind of item. Its texts are read again at every click, so that each one has its
/// own random choices and follows changed limits.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Binding {
    /// The first name of the brush.
    pub brush: String,
    /// Its arguments as typed.
    pub line: String,
    /// Which blocks it may change.
    pub mask: Option<String>,
    /// What the view stops at.
    pub trace_mask: Option<String>,
    /// How far the view reaches; `None` for as far as the settings allow.
    pub range: Option<u32>,
    /// What was there when it was bound. It does not outlive the server; what is there at the
    /// click counts then.
    #[serde(skip)]
    pub captured: Option<Captured>,
    /// What was in the clipboard when it was bound, for brushes that paste it. As `captured`.
    #[serde(skip)]
    pub clipboard: Option<HeldClipboard>,
}
