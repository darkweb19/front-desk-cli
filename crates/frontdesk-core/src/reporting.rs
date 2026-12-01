use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};

use tempfile::NamedTempFile;
use thiserror::Error;

use crate::file_install::install_new_file;
use crate::pdf::{LibreOffice, PdfError};
use crate::publisher::ReportName;
use crate::report::{ReportError, render_docx};
use crate::{Activity, Error, Note, Shift, ShiftLog};

pub const WEATHER_UNAVAILABLE: &str = "Weather unavailable";

/// Activities and handover notes read from one SQLite snapshot.
pub struct ReportSnapshot {
    pub shift: Shift,
    pub activities: Vec<Activity>,
    pub notes: Vec<Note>,
}

#[derive(Debug, Error)]
pub enum ExportError {
    #[error("the shift cannot be represented by a report filename")]
    InvalidReportName,
    #[error(transparent)]
    Document(#[from] ReportError),
    #[error(transparent)]
    Pdf(#[from] PdfError),
    #[error("could not prepare the report: {0}")]
    Workspace(#[from] io::Error),
    #[error("could not install {destination}: {source}")]
    Install {
        destination: PathBuf,
        #[source]
        source: io::Error,
    },
}

impl ReportSnapshot {
    pub fn load(log: &mut ShiftLog, shift: Shift) -> Result<Self, Error> {
        let transaction = log.connection.unchecked_transaction()?;
        let activities = log.activities(shift)?;
        let notes = log.notes(shift)?;
        transaction.commit()?;
        Ok(Self {
            shift,
            activities,
            notes,
        })
    }

    pub fn export_word(&self, directory: &Path) -> Result<PathBuf, ExportError> {
        let name = self.report_name()?;
        let destination = directory.join(name.word_basename());
        let mut staged = NamedTempFile::new_in(directory)?;
        self.render_word(staged.as_file_mut())?;
        staged.as_file().sync_all()?;
        let staged = staged.into_temp_path();
        install(&staged, destination)
    }

    pub fn export_pdf(&self, directory: &Path) -> Result<PathBuf, ExportError> {
        let name = self.report_name()?;
        let destination = directory.join(name.pdf_basename());
        let work = tempfile::tempdir()?;
        let word = work.path().join(name.word_basename());
        self.write_word(&word)?;
        let pdf_dir = work.path().join("pdf");
        std::fs::create_dir(&pdf_dir)?;
        let pdf = LibreOffice::discover()?.convert(&word, &pdf_dir)?;
        install(&pdf, destination)
    }

    pub(crate) fn report_name(&self) -> Result<ReportName, ExportError> {
        ReportName::new(self.shift.date(), self.shift.code()).ok_or(ExportError::InvalidReportName)
    }

    pub(crate) fn write_word(&self, path: &Path) -> Result<(), ExportError> {
        let mut file = File::create_new(path)?;
        self.render_word(&mut file)?;
        file.sync_all()?;
        Ok(())
    }

    fn render_word(&self, writer: &mut File) -> Result<(), ReportError> {
        render_docx(
            self.shift,
            &self.activities,
            &self.notes,
            WEATHER_UNAVAILABLE,
            writer,
        )
    }
}

fn install(source_path: &Path, destination: PathBuf) -> Result<PathBuf, ExportError> {
    install_new_file(source_path, &destination).map_err(|source| ExportError::Install {
        destination: destination.clone(),
        source,
    })?;
    Ok(destination)
}
