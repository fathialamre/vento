//! The actions a wheel cell can trigger.

use crate::i18n::tr;

/// Whether this build is for macOS, the only platform with the system
/// services some actions need.
const ON_MACOS: bool = cfg!(target_os = "macos");

/// Whether this build has a PDF engine for the PDF action: PDFKit on macOS,
/// Windows.Data.Pdf on Windows, poppler on Linux.
const HAS_PDF_ENGINE: bool = cfg!(any(target_os = "macos", target_os = "linux", windows));

/// An action that can be placed on the wheel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionId {
    /// Park the dragged items in the Pocket, a holding shelf.
    Pocket,
    /// Put the dragged files on the clipboard, ready to paste.
    Copy,
    /// Move the dragged files to a chosen folder.
    Move,
    /// Put the dragged files' paths on the clipboard.
    CopyPath,
    /// Open a terminal at the dragged files' location.
    Terminal,
    /// Copy the dragged files to a chosen folder.
    CopyTo,
    /// Compress the dragged files to a zip, or extract the archives among them.
    Archive,
    /// Show the size of the dragged files and folders in a window.
    Info,
    /// Convert the dragged images to another format, chosen from a ring.
    Convert,
    /// Open a window to merge, split, reorder or export the dragged PDFs.
    Pdf,
    /// Send the dragged items with AirDrop, or with a service from a ring.
    Share,
    /// Open a window to rename the dragged items in a batch.
    Rename,
    /// Open a window to mark up the dragged picture.
    Markup,
}

impl ActionId {
    /// Every action, in the order the settings list offers the ones not yet
    /// placed.
    pub const ALL: [ActionId; 13] = [
        ActionId::Pocket,
        ActionId::Copy,
        ActionId::Move,
        ActionId::CopyPath,
        ActionId::Terminal,
        ActionId::CopyTo,
        ActionId::Archive,
        ActionId::Info,
        ActionId::Convert,
        ActionId::Pdf,
        ActionId::Share,
        ActionId::Rename,
        ActionId::Markup,
    ];

    /// Whether this platform can run the action. PDF pages need the system's
    /// PDF engine, which macOS, Windows and Linux have, and sharing needs its
    /// sharing services, which only macOS has so far; the other platforms
    /// never offer those actions.
    pub fn available(self) -> bool {
        match self {
            ActionId::Pdf => HAS_PDF_ENGINE,
            ActionId::Share => ON_MACOS,
            _ => true,
        }
    }

    /// Whether the action opens the folder ring when the pointer rests on its
    /// cell.
    pub fn takes_ring(self) -> bool {
        matches!(
            self,
            ActionId::Move | ActionId::CopyTo | ActionId::Convert | ActionId::Share
        )
    }

    /// Stable key used in the settings file.
    pub fn key(self) -> &'static str {
        match self {
            ActionId::Pocket => "pocket",
            ActionId::Copy => "copy",
            ActionId::Move => "move",
            ActionId::CopyPath => "copy_path",
            ActionId::Terminal => "terminal",
            ActionId::CopyTo => "copy_to",
            ActionId::Archive => "archive",
            ActionId::Info => "info",
            ActionId::Convert => "convert",
            ActionId::Pdf => "pdf",
            ActionId::Share => "share",
            ActionId::Rename => "rename",
            ActionId::Markup => "markup",
        }
    }

    /// Human-readable label shown on the wheel, in the interface language.
    pub fn label(self) -> String {
        match self {
            ActionId::Pocket => tr("Pocket"),
            ActionId::Copy => tr("Copy"),
            ActionId::Move => tr("Move"),
            ActionId::CopyPath => tr("Copy path"),
            ActionId::Terminal => tr("Terminal"),
            ActionId::CopyTo => tr("Copy to"),
            ActionId::Archive => tr("Archive"),
            ActionId::Info => tr("Info"),
            ActionId::Convert => tr("Convert"),
            ActionId::Pdf => tr("PDF"),
            ActionId::Share => tr("Share"),
            ActionId::Rename => tr("Rename"),
            ActionId::Markup => tr("Markup"),
        }
    }

    /// Parses a settings-file key; `None` for unknown keys.
    pub fn from_key(key: &str) -> Option<ActionId> {
        match key {
            "pocket" => Some(ActionId::Pocket),
            "copy" => Some(ActionId::Copy),
            "move" => Some(ActionId::Move),
            "copy_path" => Some(ActionId::CopyPath),
            "terminal" => Some(ActionId::Terminal),
            "copy_to" => Some(ActionId::CopyTo),
            "archive" => Some(ActionId::Archive),
            "info" => Some(ActionId::Info),
            "convert" => Some(ActionId::Convert),
            "pdf" => Some(ActionId::Pdf),
            "share" => Some(ActionId::Share),
            "rename" => Some(ActionId::Rename),
            "markup" => Some(ActionId::Markup),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_and_labels_roundtrip() {
        for a in ActionId::ALL {
            assert_eq!(ActionId::from_key(a.key()), Some(a));
        }
        assert_eq!(ActionId::CopyPath.label(), "Copy path");
        assert_eq!(ActionId::from_key("teleport"), None);
    }

    #[test]
    fn pocket_action_key_and_label() {
        assert_eq!(ActionId::Pocket.key(), "pocket");
        assert_eq!(ActionId::Pocket.label(), "Pocket");
        assert_eq!(ActionId::from_key("pocket"), Some(ActionId::Pocket));
    }

    #[test]
    fn copy_to_key_label_and_ring() {
        assert_eq!(ActionId::CopyTo.key(), "copy_to");
        assert_eq!(ActionId::CopyTo.label(), "Copy to");
        let ringed: Vec<_> = ActionId::ALL
            .into_iter()
            .filter(|a| a.takes_ring())
            .collect();
        assert_eq!(
            ringed,
            [
                ActionId::Move,
                ActionId::CopyTo,
                ActionId::Convert,
                ActionId::Share
            ]
        );
    }

    #[test]
    fn archive_key_label_and_no_ring() {
        assert_eq!(ActionId::Archive.key(), "archive");
        assert_eq!(ActionId::Archive.label(), "Archive");
        assert_eq!(ActionId::from_key("archive"), Some(ActionId::Archive));
        assert!(!ActionId::Archive.takes_ring());
    }

    #[test]
    fn info_key_and_label() {
        assert_eq!(ActionId::Info.key(), "info");
        assert_eq!(ActionId::Info.label(), "Info");
        assert_eq!(ActionId::from_key("info"), Some(ActionId::Info));
        assert!(!ActionId::Info.takes_ring());
    }

    #[test]
    fn convert_key_label_and_ring() {
        assert_eq!(ActionId::Convert.key(), "convert");
        assert_eq!(ActionId::Convert.label(), "Convert");
        assert_eq!(ActionId::from_key("convert"), Some(ActionId::Convert));
        assert!(ActionId::Convert.takes_ring());
    }

    #[test]
    fn pdf_key_label_and_no_ring() {
        assert_eq!(ActionId::Pdf.key(), "pdf");
        assert_eq!(ActionId::Pdf.label(), "PDF");
        assert_eq!(ActionId::from_key("pdf"), Some(ActionId::Pdf));
        assert!(!ActionId::Pdf.takes_ring());
    }

    #[test]
    fn share_key_label_and_ring() {
        assert_eq!(ActionId::Share.key(), "share");
        assert_eq!(ActionId::Share.label(), "Share");
        assert_eq!(ActionId::from_key("share"), Some(ActionId::Share));
        assert!(ActionId::Share.takes_ring());
    }

    #[test]
    fn rename_key_label_and_no_ring() {
        assert_eq!(ActionId::Rename.key(), "rename");
        assert_eq!(ActionId::Rename.label(), "Rename");
        assert_eq!(ActionId::from_key("rename"), Some(ActionId::Rename));
        assert!(!ActionId::Rename.takes_ring());
        assert!(ActionId::Rename.available());
    }

    #[test]
    fn markup_key_round_trips() {
        assert_eq!(ActionId::Markup.key(), "markup");
        assert_eq!(ActionId::Markup.label(), "Markup");
        assert_eq!(ActionId::from_key("markup"), Some(ActionId::Markup));
        assert!(!ActionId::Markup.takes_ring());
        assert!(ActionId::Markup.available());
        assert_eq!(ActionId::ALL.last(), Some(&ActionId::Markup));
    }

    #[test]
    fn all_has_thirteen() {
        assert_eq!(ActionId::ALL.len(), 13);
        for (i, a) in ActionId::ALL.iter().enumerate() {
            assert!(!ActionId::ALL[..i].contains(a), "{a:?} listed twice");
        }
    }

    #[test]
    fn platform_actions() {
        assert_eq!(
            ActionId::Pdf.available(),
            cfg!(any(target_os = "macos", target_os = "linux", windows))
        );
        assert_eq!(ActionId::Share.available(), cfg!(target_os = "macos"));
        assert!(
            ActionId::ALL
                .iter()
                .filter(|a| !matches!(a, ActionId::Pdf | ActionId::Share))
                .all(|a| a.available())
        );
    }

    #[test]
    fn labels_are_translated() {
        crate::i18n::with_language("ar", || {
            let labels: Vec<_> = ActionId::ALL.iter().map(|a| a.label()).collect();
            assert_eq!(
                labels,
                [
                    "الجيب",
                    "نسخ",
                    "نقل",
                    "نسخ المسار",
                    "الطرفية",
                    "نسخ إلى",
                    "أرشفة",
                    "معلومات",
                    "تحويل",
                    "\u{200f}PDF",
                    "مشاركة",
                    "إعادة تسمية",
                    "التعليم"
                ]
            );
            assert_eq!(ActionId::Move.label(), "نقل");
        });
        assert_eq!(ActionId::Move.label(), "Move");
    }
}
