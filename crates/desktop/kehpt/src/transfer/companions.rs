//! Edits travel as opaque files. Only a stem XMP belongs to both members
//! of a RAW/JPEG pair. All Greycard copies belong to a single original.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Role {
    StemXmp,
    FileXmp,
    Greycard { hidden: bool, other: bool },
}

impl Role {
    pub(super) fn greycard() -> impl Iterator<Item = Self> {
        [false, true].into_iter().flat_map(|hidden| {
            [false, true]
                .into_iter()
                .map(move |other| Self::Greycard { hidden, other })
        })
    }

    pub(super) fn all(greycard: bool) -> impl Iterator<Item = Self> {
        [Self::StemXmp, Self::FileXmp]
            .into_iter()
            .chain(Self::greycard().filter(move |_| greycard))
    }

    pub(super) fn name(self, photo: &Path, source: Option<&Path>) -> Result<PathBuf> {
        match self {
            Self::Greycard { hidden, other } => {
                let parent = photo.parent().context("Missing photo folder")?;
                let suffix = if other { "gcd.other" } else { "gcd" };
                let leaf = format!("{}.{suffix}", file_name(photo)?);
                let path = if hidden {
                    parent.join(".greycard").join(leaf)
                } else {
                    parent.join(leaf)
                };
                within(parent, &path)
            }
            Self::StemXmp | Self::FileXmp => {
                let suffix = source
                    .and_then(Path::extension)
                    .and_then(|s| s.to_str())
                    .unwrap_or("xmp");
                xmp_name(photo, self == Self::FileXmp, suffix)
            }
        }
    }

    pub(super) fn existing(self, photo: &Path) -> Result<Option<PathBuf>> {
        match self {
            Self::Greycard { .. } => {
                let path = self.name(photo, None)?;
                if !path.try_exists()? {
                    return Ok(None);
                }
                ensure!(
                    path.is_file(),
                    "Expected a Greycard file at {}",
                    path.display()
                );
                Ok(Some(path))
            }
            Self::StemXmp | Self::FileXmp => existing_xmp(photo, self == Self::FileXmp),
        }
    }
}

// Only accept a hidden folder directly above an exact full-name companion.
// A generic .other file, a stem-only edit or a second hidden level is invalid.
pub(super) fn greycard_owner(path: &Path) -> Option<(Role, PathBuf)> {
    let name = path.file_name()?.to_str()?;
    let (stem, other) = if let Some(stem) = name.strip_suffix(".gcd.other") {
        (stem, true)
    } else {
        (name.strip_suffix(".gcd")?, false)
    };
    let dir = path.parent()?;
    let hidden = dir.file_name().is_some_and(|s| s == ".greycard");
    let owner = if hidden { dir.parent()? } else { dir }.join(stem);
    (photo(&owner) && !stem.starts_with('.')).then_some((Role::Greycard { hidden, other }, owner))
}
