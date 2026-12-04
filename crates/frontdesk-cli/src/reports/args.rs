//! Command-line arguments whose values are filesystem paths.
//!
//! Paths are kept as `OsString`s until converted to `PathBuf`, so paths on
//! Unix do not need to be valid UTF-8. Text arguments such as publication job
//! IDs are kept separate from path parsing.

use std::ffi::OsString;
use std::path::PathBuf;

#[derive(Debug, Eq, PartialEq)]
pub(crate) enum ReportCommand {
    ReportPreview,
    Generate(Option<PathBuf>),
    GeneratePdf(Option<PathBuf>),
    PublishWord {
        source: PathBuf,
        report_root: PathBuf,
        archive_root: PathBuf,
    },
    PublishBatch {
        report_root: PathBuf,
        archive_root: PathBuf,
        sources: Vec<PathBuf>,
    },
    GenerateAndPublish {
        report_root: PathBuf,
        archive_root: PathBuf,
    },
    RetryPublication(OsString),
    PublicationJobs,
}

/// Parse report and publication commands before any arguments are decoded as text.
///
/// `Ok(None)` means the first argument belongs to the existing CLI parser.
pub(crate) fn parse(args: &[OsString]) -> Result<Option<ReportCommand>, String> {
    let Some(flag) = args.first().and_then(|argument| argument.to_str()) else {
        return Ok(None);
    };

    let command = match flag {
        "--report-preview" => {
            require_count(flag, args, 1)?;
            ReportCommand::ReportPreview
        }
        "--generate" => {
            require_max_count(flag, args, 2)?;
            ReportCommand::Generate(args.get(1).map(|path| PathBuf::from(path.clone())))
        }
        "--generate-pdf" => {
            require_max_count(flag, args, 2)?;
            ReportCommand::GeneratePdf(args.get(1).map(|path| PathBuf::from(path.clone())))
        }
        "--publish-batch" => {
            let [_, report_root, archive_root, sources @ ..] = args else {
                return Err("use --publish-batch REPORT_ROOT ARCHIVE_ROOT FILE...".into());
            };
            if sources.is_empty() {
                return Err("Select at least one Word report.".into());
            }
            ReportCommand::PublishBatch {
                report_root: report_root.into(),
                archive_root: archive_root.into(),
                sources: sources.iter().map(PathBuf::from).collect(),
            }
        }
        "--publish-word" => {
            require_count(flag, args, 4)?;
            ReportCommand::PublishWord {
                source: PathBuf::from(args[1].clone()),
                report_root: PathBuf::from(args[2].clone()),
                archive_root: PathBuf::from(args[3].clone()),
            }
        }
        "--generate-and-publish" => {
            require_count(flag, args, 3)?;
            ReportCommand::GenerateAndPublish {
                report_root: PathBuf::from(args[1].clone()),
                archive_root: PathBuf::from(args[2].clone()),
            }
        }
        "--retry-publication" => {
            require_count(flag, args, 2)?;
            ReportCommand::RetryPublication(args[1].clone())
        }
        "--publication-jobs" => {
            require_count(flag, args, 1)?;
            ReportCommand::PublicationJobs
        }
        _ => return Ok(None),
    };

    Ok(Some(command))
}

fn require_count(flag: &str, args: &[OsString], expected: usize) -> Result<(), String> {
    if args.len() == expected {
        Ok(())
    } else {
        Err(format!(
            "use {flag} with the documented arguments. See --help."
        ))
    }
}

fn require_max_count(flag: &str, args: &[OsString], maximum: usize) -> Result<(), String> {
    if args.len() <= maximum {
        Ok(())
    } else {
        Err(format!("use {flag} [DIRECTORY]. See --help."))
    }
}

#[cfg(test)]
mod tests {
    use super::{ReportCommand, parse};
    use std::ffi::OsString;
    use std::path::PathBuf;

    fn args(values: &[&str]) -> Vec<OsString> {
        values.iter().map(OsString::from).collect()
    }

    #[test]
    fn parses_report_paths_without_utf8_conversion() {
        let values = vec![
            OsString::from("--publish-word"),
            OsString::from("source.docx"),
            OsString::from("reports"),
            OsString::from("archive"),
        ];
        assert_eq!(
            parse(&values).unwrap(),
            Some(ReportCommand::PublishWord {
                source: PathBuf::from("source.docx"),
                report_root: PathBuf::from("reports"),
                archive_root: PathBuf::from("archive"),
            })
        );
    }

    #[cfg(unix)]
    #[test]
    fn preserves_non_unicode_paths() {
        use std::os::unix::ffi::OsStringExt;

        let path = OsString::from_vec(b"report-\xff.docx".to_vec());
        let args = vec![OsString::from("--generate"), path.clone()];
        assert_eq!(
            parse(&args).unwrap(),
            Some(ReportCommand::Generate(Some(path.into())))
        );
    }

    #[test]
    fn checks_report_command_arity() {
        assert!(parse(&args(&["--generate", "reports", "extra"])).is_err());
        assert!(parse(&args(&["--publish-word", "source.docx"])).is_err());
        assert!(parse(&args(&["--retry-publication"])).is_err());
        assert_eq!(parse(&args(&["--list"])).unwrap(), None);
    }
}
