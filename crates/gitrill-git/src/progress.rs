//! Git writes progress records to stderr separated by CR as well as LF.
use std::io::{BufReader, Read};
use std::sync::{Arc, Mutex};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloneStage {
    Enumerating,
    Counting,
    Compressing,
    Receiving,
    Resolving,
    Updating,
    Filtering,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CloneProgress {
    pub stage: CloneStage,
    pub percent: Option<u8>,
    pub counts: Option<(u64, u64)>,
}

#[derive(Clone, Default, Debug)]
pub struct CloneMonitor(Arc<Mutex<Option<CloneProgress>>>);

impl CloneMonitor {
    pub fn latest(&self) -> Option<CloneProgress> {
        *self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub(crate) fn drain(&self, pipe: impl Read, errors: &mut Vec<u8>) -> std::io::Result<()> {
        let mut record = Vec::new();
        for byte in BufReader::new(pipe).bytes() {
            let byte = byte?;
            if matches!(byte, b'\r' | b'\n') {
                self.consume(&record, errors);
                record.clear();
            } else {
                record.push(byte);
            }
        }
        self.consume(&record, errors);
        Ok(())
    }

    fn consume(&self, record: &[u8], errors: &mut Vec<u8>) {
        let line = String::from_utf8_lossy(record);
        let line = line.trim();
        if let Some(progress) = parse(line) {
            *self.0.lock().unwrap_or_else(|e| e.into_inner()) = Some(progress);
        } else if !line.is_empty() && !line.starts_with("Cloning into ") {
            errors.extend_from_slice(record);
            errors.push(b'\n');
        }
    }
}

fn parse(line: &str) -> Option<CloneProgress> {
    let (stage, detail) = line
        .strip_prefix("remote: ")
        .unwrap_or(line)
        .split_once(':')?;
    let stage = match stage {
        "Enumerating objects" => CloneStage::Enumerating,
        "Counting objects" => CloneStage::Counting,
        "Compressing objects" => CloneStage::Compressing,
        "Receiving objects" => CloneStage::Receiving,
        "Resolving deltas" => CloneStage::Resolving,
        "Updating files" | "Checking out files" => CloneStage::Updating,
        "Filtering content" => CloneStage::Filtering,
        _ => return None,
    };
    let percent = detail
        .split_once('%')
        .and_then(|(n, _)| n.trim().parse().ok())
        .filter(|n: &u8| *n <= 100);
    let counts = detail.split_once('(').and_then(|(_, rest)| {
        let (done, total) = rest.split_once(')')?.0.split_once('/')?;
        Some((done.parse().ok()?, total.parse().ok()?))
    });
    Some(CloneProgress {
        stage,
        percent,
        counts,
    })
}

#[test]
fn separates_progress_and_fatal_errors() {
    let monitor = CloneMonitor::default();
    let mut errors = Vec::new();
    let pipe = b"remote: Counting objects: 100% (9/9)\rReceiving objects:  62% (324/523), 1 MiB\rfatal: interrupted";
    monitor.drain(pipe.as_slice(), &mut errors).unwrap();
    assert_eq!(
        monitor.latest(),
        Some(CloneProgress {
            stage: CloneStage::Receiving,
            percent: Some(62),
            counts: Some((324, 523))
        })
    );
    assert_eq!(errors, b"fatal: interrupted\n");
    assert_eq!(
        parse("remote: Enumerating objects: 120, done.")
            .unwrap()
            .percent,
        None
    );
}

#[test]
fn clone_progress_reports_pipe_errors_after_partial_output() {
    struct BrokenPipe;
    impl Read for BrokenPipe {
        fn read(&mut self, _buf: &mut [u8]) -> std::io::Result<usize> {
            Err(std::io::ErrorKind::BrokenPipe.into())
        }
    }
    let pipe = b"Receiving objects: 10% (1/10)\rpartial"
        .as_slice()
        .chain(BrokenPipe);
    let monitor = CloneMonitor::default();
    let err = monitor.drain(pipe, &mut Vec::new()).unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::BrokenPipe);
    assert_eq!(monitor.latest().unwrap().percent, Some(10));
}
