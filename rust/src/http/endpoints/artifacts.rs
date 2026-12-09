use std::cmp::Reverse;
use std::ffi::OsStr;
use std::fs;
use std::io::Error;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use crate::dto::query::listing::Listing;
use crate::dto::request::artifacts::ArtifactRequest;
use crate::dto::response::artifacts::ArtifactResponse;
use laravel::http::NoContent;
use laravel::pagination::Paginator;
use laravel::prelude::*;
use laravel::time::Timestamp;

const ARTIFACTS: &str = "app/artifacts";
const SUFFIX: &str = ".html";
const FORMAT: &str = "%Y-%m-%d %H:%M";
const MAX_NAME: usize = 99;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Visibility {
    Private,
    Public,
}

impl Visibility {
    const ALL: [Visibility; 2] = [Visibility::Private, Visibility::Public];

    fn dir(self) -> &'static str {
        match self {
            Self::Private => "private",
            Self::Public => "public",
        }
    }

    fn named(raw: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|seen| seen.dir() == raw)
    }
}

struct Artifact {
    name: String,
    visibility: Visibility,
    modified: i64,
}

impl From<Artifact> for ArtifactResponse {
    fn from(artifact: Artifact) -> Self {
        Self {
            name: artifact.name,
            visibility: artifact.visibility.dir().to_owned(),
            modified: stamp(artifact.modified),
        }
    }
}

pub struct Artifacts {
    root: PathBuf,
}

impl Artifacts {
    pub fn open() -> Self {
        Self {
            root: laravel::config().app.storage_path(ARTIFACTS),
        }
    }

    fn listed(&self) -> laravel::Result<Vec<Artifact>> {
        let mut found = Vec::new();

        for visibility in Visibility::ALL {
            let Ok(entries) = fs::read_dir(self.root.join(visibility.dir())) else {
                continue;
            };

            for path in entries.filter_map(Result::ok).map(|entry| entry.path()) {
                if !path.is_file() {
                    continue;
                }

                let Some(name) = listed_name(&path) else {
                    continue;
                };

                found.push(Artifact {
                    name,
                    visibility,
                    modified: modified(&path)?,
                });
            }
        }

        found.sort_by_key(|artifact| Reverse(artifact.modified));

        Ok(found)
    }

    fn found(&self, raw: &str) -> laravel::Result<Option<Artifact>> {
        let Some(name) = requested_name(raw) else {
            return Ok(None);
        };

        for visibility in Visibility::ALL {
            let path = self.path(&name, visibility);

            if path.is_file() {
                return Ok(Some(Artifact {
                    name,
                    visibility,
                    modified: modified(&path)?,
                }));
            }
        }

        Ok(None)
    }

    fn relocated(&self, raw: &str, visibility: Visibility) -> laravel::Result<Option<Artifact>> {
        let Some(moved) = self.found(raw)? else {
            return Ok(None);
        };

        if moved.visibility == visibility {
            return Ok(Some(moved));
        }

        let from = self.path(&moved.name, moved.visibility);
        let to = self.path(&moved.name, visibility);

        if let Some(parent) = to.parent() {
            fs::create_dir_all(parent).map_err(|error| trouble(&to, &error))?;
        }

        fs::rename(&from, &to).map_err(|error| trouble(&from, &error))?;

        Ok(Some(Artifact {
            name: moved.name,
            visibility,
            modified: modified(&to)?,
        }))
    }

    fn erased(&self, raw: &str) -> laravel::Result<bool> {
        let Some(artifact) = self.found(raw)? else {
            return Ok(false);
        };

        let path = self.path(&artifact.name, artifact.visibility);

        fs::remove_file(&path)
            .map(|()| true)
            .map_err(|error| trouble(&path, &error))
    }

    fn path(&self, name: &str, visibility: Visibility) -> PathBuf {
        self.root
            .join(visibility.dir())
            .join(format!("{name}{SUFFIX}"))
    }
}

pub async fn all(
    Query(listing): Query<Listing>,
) -> laravel::Result<Json<Paginator<ArtifactResponse>>> {
    let (per_page, page, offset) = listing.window()?;

    let found = Artifacts::open().listed()?;
    let total = found.len() as u64;
    let items = found
        .into_iter()
        .skip(offset as usize)
        .take(per_page as usize)
        .map(ArtifactResponse::from)
        .collect();

    Ok(Json(Paginator::new(
        items,
        total,
        u64::from(per_page),
        u64::from(page),
    )))
}

pub async fn store(
    Params(id): Params<String>,
    Valid(body): Valid<ArtifactRequest>,
) -> laravel::Result<Json<ArtifactResponse>> {
    let Some(visibility) = Visibility::named(&body.visibility) else {
        laravel::abort!(422, "The visibility field must be private or public");
    };

    let Some(moved) = Artifacts::open().relocated(&id, visibility)? else {
        laravel::abort!(404, "Not found");
    };

    Ok(Json(ArtifactResponse::from(moved)))
}

pub async fn destroy(Params(id): Params<String>) -> laravel::Result<NoContent> {
    if !Artifacts::open().erased(&id)? {
        laravel::abort!(404, "Not found");
    }

    Ok(NoContent)
}

fn listed_name(path: &Path) -> Option<String> {
    let file = path.file_name().and_then(OsStr::to_str)?;

    usable_name(file.strip_suffix(SUFFIX)?)
}

fn requested_name(raw: &str) -> Option<String> {
    let file = Path::new(raw).file_name().and_then(OsStr::to_str)?;

    usable_name(file.strip_suffix(SUFFIX).unwrap_or(file))
}

fn usable_name(name: &str) -> Option<String> {
    let mut rest = name.chars();

    if rest.next()?.is_ascii_alphanumeric()
        && rest.count() <= MAX_NAME
        && name
            .chars()
            .all(|letter| letter.is_ascii_alphanumeric() || matches!(letter, '.' | '_' | '-'))
    {
        return Some(name.to_owned());
    }

    None
}

fn modified(path: &Path) -> laravel::Result<i64> {
    let meta = fs::metadata(path).map_err(|error| trouble(path, &error))?;
    let since = meta.modified().map_err(|error| trouble(path, &error))?;

    Ok(since
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64)
}

fn stamp(epoch: i64) -> String {
    let Ok(at) = Timestamp::from_second(epoch) else {
        return String::new();
    };

    match at.in_tz("system") {
        Ok(local) => local.format(FORMAT),
        Err(_) => at.format(FORMAT),
    }
}

fn trouble(path: &Path, error: &Error) -> laravel::Error {
    laravel::Error::msg(format!("{}: {error}", path.display()))
}
