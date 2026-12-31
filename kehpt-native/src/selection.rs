//! Session-only import choices. A sheet is disposable, but its choices survive
//! paging and navigation. Losing the source never switches back to All Photos.
use std::{
    collections::BTreeSet,
    io::{self, Write},
};
use tempfile::NamedTempFile;

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    #[default]
    All,
    Selected,
    Resume,
}

#[derive(Default)]
pub struct Selection {
    pub scope: Scope,
    pub saved: String,
    pub locked: bool,
    pub notice: Option<&'static str>,
    source: String,
    hint: Option<String>,
    names: BTreeSet<String>,
    checking: Option<Vec<String>>,
    checked: Option<(Vec<String>, String)>,
}

impl Selection {
    pub fn source(&mut self, path: &str) {
        if self.source != path {
            self.source = path.to_owned();
            self.hint = None;
            self.reset();
        }
    }

    pub fn observe(&mut self, hint: &Option<String>) -> bool {
        let changed = self.hint.is_some() && &self.hint != hint;
        self.hint.clone_from(hint);
        if changed {
            self.reset();
        }
        changed
    }

    fn reset(&mut self) {
        if !self.names.is_empty() {
            self.notice = Some("The source changed. Choose the photos again.");
        }
        self.clear();
    }

    fn forget_check(&mut self) {
        self.checking = None;
        self.checked = None;
    }

    pub fn clear(&mut self) {
        self.names.clear();
        self.forget_check();
    }

    pub fn len(&self) -> usize {
        self.names.len()
    }

    pub fn is_empty(&self) -> bool {
        self.names.is_empty()
    }

    pub fn rows(&self, range: std::ops::Range<usize>) -> impl Iterator<Item = &String> {
        self.names.iter().skip(range.start).take(range.len())
    }

    pub fn contains(&self, name: &str) -> bool {
        self.names.contains(name)
    }

    pub fn set(&mut self, name: &str, selected: bool) {
        if self.locked || self.scope != Scope::Selected {
            return;
        }
        if selected && !representable(name) {
            self.notice =
                Some("A filename cannot be selected safely. Rename it before selecting it.");
            return;
        }
        let changed = if selected {
            self.names.insert(name.to_owned())
        } else {
            self.names.remove(name)
        };
        if changed {
            self.forget_check();
        }
    }

    pub fn reviewed(&mut self, args: &[&str]) -> bool {
        if self
            .checked
            .as_ref()
            .is_some_and(|(config, _)| config != args)
        {
            self.checked = None;
        }
        self.checked.is_some()
    }

    pub fn begin(&mut self, args: &[&str], dry: bool) -> Result<Option<Request>, String> {
        if self.scope == Scope::All {
            self.forget_check();
            return Ok(None);
        }
        if (self.scope == Scope::Selected && self.names.is_empty())
            || (self.scope == Scope::Resume && self.saved.is_empty())
            || args.get(1) != Some(&self.source.as_str())
        {
            return Err("Choose photos from the current source.".into());
        }
        if self.scope == Scope::Selected
            && self.names.iter().map(|name| name.len() + 1).sum::<usize>() > 8 << 20
        {
            return Err("The selection list is too large. Import fewer photos at a time.".into());
        }
        if !dry && !self.reviewed(args) {
            return Err("Check Import again before copying.".into());
        }
        let expected = self.checked.take().map(|(_, id)| id).filter(|_| !dry);
        self.checking = dry.then(|| args.iter().map(|s| s.to_string()).collect());
        Ok(Some(Request {
            names: (self.scope == Scope::Selected).then(|| self.names.clone()),
            expected,
        }))
    }

    pub fn finish(&mut self, id: Option<&str>) {
        self.checked = self.checking.take().zip(id.map(str::to_owned));
    }
}

// The contact stream uses lossy display names. Never resolve a replacement
// character to a different file or allow a name to add another list entry.
fn representable(name: &str) -> bool {
    !name.is_empty() && !name.contains(['\r', '\n', ':', char::REPLACEMENT_CHARACTER])
}

pub struct Request {
    names: Option<BTreeSet<String>>,
    expected: Option<String>,
}

impl Request {
    // The worker owns the list until the engine exits, including on Stop.
    pub fn attach(&self, args: &mut Vec<String>) -> io::Result<Option<NamedTempFile>> {
        if let Some(id) = &self.expected {
            args.extend(["--expect-plan".to_owned(), id.clone()]);
        }
        let Some(names) = &self.names else {
            if !args.iter().any(|arg| arg == "--resume") {
                return Err(io::Error::other("Missing saved selection"));
            }
            return Ok(None);
        };
        let mut file = NamedTempFile::new()?;
        let mut writer = io::BufWriter::new(file.as_file_mut());
        for name in names {
            writeln!(writer, "{name}")?;
        }
        writer.flush()?;
        drop(writer);
        let path = file
            .path()
            .to_str()
            .ok_or_else(|| io::Error::other("Invalid temporary folder"))?;
        args.extend(["--select".to_owned(), path.to_owned()]);
        Ok(Some(file))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ARGS: &[&str] = &["import", "card", "library"];

    fn setup() -> Selection {
        let mut picks = Selection {
            scope: Scope::Selected,
            ..Default::default()
        };
        picks.source("card");
        picks.set("DCIM/photo 1.jpg", true);
        picks
    }

    #[test]
    fn worker_uses_a_private_list_and_consumes_the_review_once() {
        let mut picks = setup();
        picks.set("Other/photo 1.jpg", true);
        picks.set("DCIM/photo 1.jpg", true);
        assert!(picks.begin(ARGS, false).is_err());
        let check = picks.begin(ARGS, true).unwrap().unwrap();
        let mut args = vec![];
        let list = check.attach(&mut args).unwrap();
        assert_eq!(args[0], "--select");
        assert_eq!(
            std::fs::read_to_string(&args[1]).unwrap(),
            "DCIM/photo 1.jpg\nOther/photo 1.jpg\n"
        );
        drop(list);
        assert!(!std::path::Path::new(&args[1]).exists());
        picks.finish(Some("review"));
        let copy = picks.begin(ARGS, false).unwrap().unwrap();
        let mut args = vec![];
        let _file = copy.attach(&mut args).unwrap();
        assert_eq!(&args[..2], &["--expect-plan", "review"]);
        assert!(picks.begin(ARGS, false).is_err());
    }

    #[test]
    fn changing_options_or_selection_invalidates_pending_or_completed_checks() {
        let mut picks = setup();
        picks.begin(ARGS, true).unwrap();
        picks.set("new.jpg", true);
        picks.finish(Some("stale"));
        assert!(!picks.reviewed(ARGS));
        picks.begin(ARGS, true).unwrap();
        picks.finish(Some("fresh"));
        assert!(!picks.reviewed(&["import", "card", "library", "--no-xmp"]));
        assert!(picks.begin(ARGS, false).is_err());
        picks.begin(ARGS, true).unwrap();
        picks.finish(None);
        assert!(!picks.reviewed(ARGS));
        picks.source("different card");
        assert!(picks.scope == Scope::Selected && picks.is_empty());
        assert!(picks.begin(ARGS, true).is_err());
        picks.scope = Scope::All;
        assert!(picks.begin(ARGS, false).unwrap().is_none());
    }

    #[test]
    fn saved_import_requires_a_matching_review_and_never_sends_current_picks() {
        let mut picks = setup();
        picks.scope = Scope::Resume;
        assert!(picks.begin(ARGS, true).is_err());
        picks.saved = "plan.json".into();
        let args = ["import", "card", "library", "--resume", "plan.json"];
        let check = picks.begin(&args, true).unwrap().unwrap();
        assert!(check.attach(&mut vec![]).is_err());
        picks.finish(Some("checked"));
        let copy = picks.begin(&args, false).unwrap().unwrap();
        let mut cmd = args.map(str::to_owned).to_vec();
        assert!(copy.attach(&mut cmd).unwrap().is_none());
        assert!(!cmd.iter().any(|arg| arg == "--select"));
        assert_eq!(&cmd[5..], &["--expect-plan", "checked"]);
    }

    #[test]
    fn unsafe_display_names_cannot_add_entries() {
        let mut picks = setup();
        picks.clear();
        for name in ["a.jpg\nb.jpg", "a.jpg\r", "�.jpg", "C:photo.jpg"] {
            picks.set(name, true);
            assert!(picks.notice.is_some());
            assert_eq!(picks.len(), 0);
        }
        assert!(picks.begin(ARGS, true).is_err());
    }
}
