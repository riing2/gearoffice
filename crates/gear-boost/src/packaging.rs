// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Single-Executable & Windows Installer Packaging Manifest (`GearApp` 1.0, §1, §9).
//!
//! Enforces the All-in-One architecture: ONE `GearOffice.exe`, ONE installer, unified file
//! associations, and clean uninstallation. Source configuration only — no packaging executed.

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileAssociationSpec {
    pub extension: &'static str,
    pub prog_id: &'static str,
    pub description: &'static str,
}

#[derive(Clone, Debug)]
pub struct SingleExePackagingManifest {
    pub executable_name: &'static str,
    pub product_name: &'static str,
    pub publisher: &'static str,
    pub associations: Vec<FileAssociationSpec>,
    pub clean_uninstall_removes_registry_assoc: bool,
    pub preserves_user_documents_on_uninstall: bool,
}

impl Default for SingleExePackagingManifest {
    fn default() -> Self {
        Self {
            executable_name: "GearOffice.exe",
            product_name: gear_core::product::NAME,
            publisher: gear_core::product::DEVELOPER,
            associations: vec![
                FileAssociationSpec { extension: ".docx", prog_id: "GearOffice.Writer.Docx", description: "Word Document" },
                FileAssociationSpec { extension: ".docm", prog_id: "GearOffice.Writer.Docm", description: "Word Macro-Enabled Document" },
                FileAssociationSpec { extension: ".odt", prog_id: "GearOffice.Writer.Odt", description: "OpenDocument Text" },
                FileAssociationSpec { extension: ".xlsx", prog_id: "GearOffice.Spreadsheet.Xlsx", description: "Excel Workbook" },
                FileAssociationSpec { extension: ".xlsm", prog_id: "GearOffice.Spreadsheet.Xlsm", description: "Excel Macro-Enabled Workbook" },
                FileAssociationSpec { extension: ".ods", prog_id: "GearOffice.Spreadsheet.Ods", description: "OpenDocument Spreadsheet" },
                FileAssociationSpec { extension: ".pptx", prog_id: "GearOffice.Presentation.Pptx", description: "PowerPoint Presentation" },
                FileAssociationSpec { extension: ".pptm", prog_id: "GearOffice.Presentation.Pptm", description: "PowerPoint Macro-Enabled Presentation" },
                FileAssociationSpec { extension: ".odp", prog_id: "GearOffice.Presentation.Odp", description: "OpenDocument Presentation" },
                FileAssociationSpec { extension: ".pdf", prog_id: "GearOffice.Pdf.Document", description: "PDF Document" },
            ],
            clean_uninstall_removes_registry_assoc: true,
            preserves_user_documents_on_uninstall: true,
        }
    }
}
