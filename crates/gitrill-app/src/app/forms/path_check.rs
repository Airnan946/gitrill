//! A dialog owns one in-flight filesystem probe. While a slow directory is
//! being read, typing updates the desired path without starting more threads.
use super::*;
use inspector::Read;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::app) enum Rule {
    Worktree,
    Patch,
    Output,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Status {
    Valid,
    Invalid,
    ExistingFile,
}

impl Rule {
    fn inspect(self, path: &Path) -> Status {
        use Status::*;
        let result = match self {
            Self::Worktree => std::fs::read_dir(path).map(|mut entries| {
                if entries.next().is_none() {
                    Valid
                } else {
                    Invalid
                }
            }),
            Self::Patch => return if path.is_file() { Valid } else { Invalid },
            Self::Output => path.symlink_metadata().map(|metadata| {
                if metadata.is_file() {
                    ExistingFile
                } else {
                    Invalid
                }
            }),
        };
        match result {
            Ok(status) => status,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Valid,
            Err(_) => Invalid,
        }
    }
    fn message(self) -> &'static str {
        match self {
            Self::Worktree => "create-empty",
            Self::Patch => "path-missing",
            Self::Output => "path-not-file",
        }
    }

    /// The form preview can be stale. Recheck the path on the write worker.
    pub(in crate::app) fn recheck(self, path: &Path, overwrite: bool) -> Result<(), GitError> {
        match self.inspect(path) {
            Status::Valid => Ok(()),
            Status::ExistingFile if overwrite => Ok(()),
            _ => Err(GitError::Io(t!(self.message()).to_string())),
        }
    }
}

#[derive(Default)]
pub(in crate::app) struct PathCheck {
    key: Option<(Rule, PathBuf)>,
    result: Read<Status>,
}

impl PathCheck {
    fn status(&mut self, waker: &Waker, rule: Rule, path: PathBuf) -> Option<Status> {
        self.result.poll();
        if matches!(self.result, Read::Pending(_)) {
            return None;
        }
        if self
            .key
            .as_ref()
            .is_some_and(|(previous, key)| *previous == rule && key.as_os_str() == path.as_os_str())
        {
            match self.result {
                Read::Ready(status) => return Some(status),
                // Saturation is a stable failure until the user retries or
                // selects a different path. Never submit a probe every frame.
                Read::Failed(_) => return None,
                _ => {}
            }
        }
        self.key = Some((rule, path.clone()));
        self.result.load(waker, move || Ok(rule.inspect(&path)));
        None
    }

    pub(in crate::app) fn field(
        &mut self,
        ui: &mut Ui<'_>,
        root: Option<&Path>,
        field: &mut String,
        label: &'static str,
        rule: Rule,
        mut overwrite: Option<&mut bool>,
    ) -> bool {
        if path_field(ui, field, label, root) {
            self.key = None;
            if let Some(confirmed) = overwrite.as_deref_mut() {
                *confirmed = false;
            }
        }
        let Some(root) = root.filter(|_| !field.trim().is_empty()) else {
            return false;
        };
        match self.status(&ui.waker(), rule, root.join(field.trim())) {
            Some(Status::Valid) => return true,
            Some(Status::ExistingFile) => {
                if let Some(confirmed) = overwrite {
                    ui.checkbox(confirmed, t!("path-overwrite"));
                    return *confirmed;
                }
            }
            Some(Status::Invalid) => {
                ui.row().w_fill().gap(8).items_center().children(|ui| {
                    ui.text(t!(rule.message())).text_sm().muted();
                    if ui.button(t!("diff-retry")).small().ghost().clicked() {
                        self.key = None;
                        ui.request_repaint();
                    }
                });
            }
            None if matches!(self.result, Read::Failed(_)) => self.result.feedback(ui),
            None => {
                ui.spinner();
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_probe_waits_for_retry_or_a_new_path() {
        let path = PathBuf::from("test");
        let mut check = PathCheck {
            key: Some((Rule::Patch, path.clone())),
            result: Read::Failed("busy".into()),
        };
        let waker = Waker::new(|| {});
        for _ in 0..10 {
            assert_eq!(check.status(&waker, Rule::Patch, path.clone()), None);
            assert!(matches!(check.result, Read::Failed(_)));
        }
        check.result = Read::Idle;
        assert_eq!(check.status(&waker, Rule::Patch, path), None);
        assert!(matches!(check.result, Read::Pending(_)));
    }

    #[test]
    fn path_requests_coalesce_and_only_the_latest_result_can_enable_submit() {
        let temp = tempfile::tempdir().unwrap();
        let target = temp.path().join("existing");
        std::fs::write(&target, "keep").unwrap();
        let waker = Waker::new(|| {});
        let (release, block) = mpsc::channel();
        let mut check = PathCheck {
            key: Some((Rule::Output, temp.path().join("old"))),
            ..Default::default()
        };
        check.result.load(&waker, move || {
            block.recv().unwrap();
            Ok(Status::Valid)
        });
        for n in 0..100 {
            assert_eq!(
                check.status(&waker, Rule::Output, temp.path().join(n.to_string())),
                None
            );
        }
        assert_eq!(check.key.as_ref().unwrap().1, temp.path().join("old"));
        release.send(()).unwrap();
        for _ in 0..500 {
            if let Some(status) = check.status(&waker, Rule::Output, target.clone()) {
                assert_eq!(status, Status::ExistingFile);
                std::fs::remove_file(&target).unwrap();
                assert_eq!(
                    check.status(&waker, Rule::Output, target.clone()),
                    Some(status)
                );
                assert_eq!(Rule::Output.inspect(&target), Status::Valid);
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        panic!("path check timed out");
    }

    #[test]
    fn path_rules_distinguish_patch_input_empty_worktree_and_late_output_creation() {
        let temp = tempfile::tempdir().unwrap();
        let output = temp.path().join("result");
        assert_eq!(Rule::Worktree.inspect(temp.path()), Status::Valid);
        assert_eq!(Rule::Worktree.inspect(&output), Status::Valid);
        assert_eq!(Rule::Patch.inspect(&output), Status::Invalid);
        assert!(Rule::Output.recheck(&output, false).is_ok());
        std::fs::write(&output, "keep").unwrap();
        assert_eq!(Rule::Worktree.inspect(temp.path()), Status::Invalid);
        assert_eq!(Rule::Worktree.inspect(&output), Status::Invalid);
        assert_eq!(Rule::Patch.inspect(&output), Status::Valid);
        assert!(Rule::Output.recheck(&output, false).is_err());
        assert!(Rule::Output.recheck(&output, true).is_ok());
        assert!(Rule::Output.recheck(temp.path(), true).is_err());
        #[cfg(unix)]
        {
            let link = temp.path().join("link");
            std::os::unix::fs::symlink(&output, &link).unwrap();
            assert!(Rule::Output.recheck(&link, true).is_err());
            std::fs::remove_file(&output).unwrap();
            assert!(Rule::Output.recheck(&link, true).is_err());
        }
    }
}
