//! The categories in the download service (docs/phase-6-plan.md, section 4.6; docs/api.md,
//! section 1.16; docs/roadmap.md, D100 and D107): what a download is sorted into when it is
//! added, by the ending of the name it will have or the kind its server stated; the folder of
//! its category, where the request names none; the rule of its category for the name of its
//! file, where the request names none; and the four methods.
//!
//! **Six categories come with the program,** each with its endings and its kinds and none with
//! a folder, so that a fresh program puts every file where it put them before. They are put on
//! record at a start that finds none of them (`BUILT_IN`), and they cannot be removed. **An
//! ending belongs to one category:** a request that gives a category an ending another has is
//! refused. **A category is decided when the download is added, and nothing is moved after the
//! first byte:** a download whose category is changed takes the folder of the new category
//! while nothing of its file is on the disk, and keeps its folder otherwise.

use download_engine::AddressParts;
use download_engine::naming::sanitise;
use ipc_protocol::{
    CategoriesResult, Category, CategoryClear, ConflictPolicy, CreateCategoryParams, ErrorBody, ErrorCode,
    Event, IdParams, Nothing, UpdateCategoryParams,
};
use serde_json::Value;
use storage::{CategoryPatch, CategoryRow, NewCategory, StorageError};

use super::adding::{absolute_folder, refusal};
use super::{Service, encode, number, unsigned};

/// The six categories that come with the program: the name, the endings and the kinds of each
/// (docs/phase-6-plan.md, section 4.6), in the order the settings show them.
pub(super) const BUILT_IN: [(&str, &[&str], &[&str]); 6] = [
    (
        "Documents",
        &[
            "pdf", "doc", "docx", "odt", "rtf", "txt", "xls", "xlsx", "ods", "ppt", "pptx", "odp", "epub",
            "md", "csv",
        ],
        &["application/pdf", "text/"],
    ),
    (
        "Video",
        &[
            "mp4", "mkv", "webm", "avi", "mov", "wmv", "flv", "m4v", "mpg", "mpeg", "ts",
        ],
        &["video/"],
    ),
    (
        "Audio",
        &["mp3", "m4a", "aac", "flac", "wav", "ogg", "opus", "wma", "aiff"],
        &["audio/"],
    ),
    (
        "Images",
        &[
            "jpg", "jpeg", "png", "gif", "webp", "bmp", "tiff", "tif", "svg", "heic", "avif",
        ],
        &["image/"],
    ),
    (
        "Archives",
        &["zip", "rar", "7z", "tar", "gz", "bz2", "xz", "zst", "iso"],
        &[
            "application/zip",
            "application/x-7z-compressed",
            "application/gzip",
        ],
    ),
    (
        "Programs",
        &[
            "exe", "msi", "msix", "appx", "dmg", "pkg", "deb", "rpm", "apk", "jar",
        ],
        &[
            "application/x-msdownload",
            "application/vnd.microsoft.portable-executable",
        ],
    ),
];

/// The categories as the service holds them: the record, read at a start and kept with every
/// write, in their order.
#[derive(Debug, Clone, Default)]
pub(super) struct Categories {
    rows: Vec<CategoryRow>,
}

impl Categories {
    pub(super) fn from_record(mut rows: Vec<CategoryRow>) -> Self {
        rows.sort_by_key(|row| (row.sort_order, row.id));
        Self { rows }
    }

    pub(super) fn row(&self, id: i64) -> Option<&CategoryRow> {
        self.rows.iter().find(|row| row.id == id)
    }

    pub(super) fn rows(&self) -> &[CategoryRow] {
        &self.rows
    }

    /// Takes a row as a write left it, in the place of the row it had, in their order.
    fn take(&mut self, row: CategoryRow) {
        self.rows.retain(|had| had.id != row.id);
        self.rows.push(row);
        self.rows.sort_by_key(|row| (row.sort_order, row.id));
    }

    fn remove(&mut self, id: i64) {
        self.rows.retain(|row| row.id != id);
    }

    /// The category an ending belongs to, if one names it.
    pub(super) fn by_ending(&self, ending: &str) -> Option<&CategoryRow> {
        self.rows
            .iter()
            .find(|row| row.extensions.iter().any(|named| named == ending))
    }

    /// The category a kind the server states belongs to: the first, in their order, that names
    /// the kind or its beginning up to the slash. The kind is read without its parameters, in
    /// lowercase.
    pub(super) fn by_kind(&self, media_type: &str) -> Option<&CategoryRow> {
        let kind = media_type
            .split(';')
            .next()
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        if kind.is_empty() {
            return None;
        }
        self.rows.iter().find(|row| {
            row.mime_prefixes.iter().any(|prefix| {
                if prefix.ends_with('/') {
                    kind.starts_with(prefix.as_str())
                } else {
                    kind == *prefix
                }
            })
        })
    }

    /// Whether any category has a folder: a download without a folder of its own may still
    /// have one to go into.
    pub(super) fn any_has_a_folder(&self) -> bool {
        self.rows.iter().any(|row| row.folder.is_some())
    }

    /// The category a download is sorted into (docs/phase-6-plan.md, section 4.6): the one
    /// named, where one is; else the one the ending of the name the download will have belongs
    /// to, the request's name before the address's; else the one the kind the server stated
    /// belongs to, where one was stated; else none.
    pub(super) fn decide(
        &self,
        named: Option<i64>,
        file_name: Option<&str>,
        name_in_address: Option<&str>,
        media_type: Option<&str>,
    ) -> Option<&CategoryRow> {
        match named {
            Some(id) => self.row(id),
            None => file_name
                .or(name_in_address)
                .and_then(ending_of)
                .and_then(|ending| self.by_ending(&ending))
                .or_else(|| media_type.and_then(|kind| self.by_kind(kind))),
        }
    }

    /// A category other than `except` that names `ending`.
    fn other_owner_of(&self, ending: &str, except: Option<i64>) -> Option<&CategoryRow> {
        self.rows
            .iter()
            .filter(|row| Some(row.id) != except)
            .find(|row| row.extensions.iter().any(|named| named == ending))
    }
}

/// The ending of the name of a file, in lowercase and without the dot: what follows the last
/// dot, where the dot is not the first character and something follows it. `None` for a name
/// without one.
pub(super) fn ending_of(name: &str) -> Option<String> {
    let dot = name.rfind('.')?;
    if dot == 0 || dot + 1 == name.len() {
        return None;
    }
    let ending = &name[dot + 1..];
    if ending.chars().any(char::is_whitespace) {
        return None;
    }
    Some(ending.to_lowercase())
}

/// The two parts of a name: what is before its last dot, and what is after it. A name without
/// an ending is all stem.
fn stem_and_ending(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(dot) if dot > 0 && dot + 1 < name.len() => (&name[..dot], &name[dot + 1..]),
        _ => (name, ""),
    }
}

/// The name a rule makes for a file: the rule with its fields filled in, as a name a file can
/// have. `name` is the name the download would have had, `host` the host of its address and
/// `date` the day as `YYYY-MM-DD`. `None` where the rules for a name make nothing of it: the
/// name is then what it would have been (docs/phase-6-plan.md, section 4.6).
pub(super) fn name_by_rule(rule: &str, name: &str, host: &str, date: &str) -> Option<String> {
    let (stem, ending) = stem_and_ending(name);
    let mut made = String::with_capacity(rule.len() + name.len());
    let mut rest = rule;
    while let Some(open) = rest.find('{') {
        made.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let Some(close) = after.find('}') else {
            made.push_str(&rest[open..]);
            rest = "";
            break;
        };
        made.push_str(match &after[..close] {
            "name" => name,
            "stem" => stem,
            "ext" => ending,
            "host" => host,
            "date" => date,
            // The words refused any other field when the rule was saved.
            _ => "",
        });
        rest = &after[close + 1..];
    }
    made.push_str(rest);
    sanitise(&made)
}

/// A category as a client is told it.
fn category_said(row: &CategoryRow) -> Category {
    Category {
        id: unsigned(row.id),
        name: row.name.clone(),
        folder: row.folder.clone(),
        extensions: row.extensions.clone(),
        mime_prefixes: row.mime_prefixes.clone(),
        name_rule: row.name_rule.clone(),
        conflict_policy: row.conflict_policy,
        is_builtin: row.is_builtin,
        sort_order: u32::try_from(row.sort_order).unwrap_or(u32::MAX),
    }
}

fn no_such_category(id: u64) -> ErrorBody {
    ErrorBody::new(ErrorCode::NotFound, format!("there is no category {id}"))
}

/// What was decided for one download when it was added, beside what its request says
/// (docs/phase-6-plan.md, section 4.6): its category, and what the category gives it where
/// the request names nothing.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct Sorted {
    pub(super) category: Option<i64>,
    /// The folder of the category, where it has one.
    pub(super) folder: Option<String>,
    /// The name the rule of the category makes, where it has one and the request names none.
    pub(super) file_name: Option<String>,
    /// The policy of the category for a file of the same name, where it has one.
    pub(super) conflict: Option<ConflictPolicy>,
}

impl Service {
    /// What the record refuses of a request for a category, as the client is told it.
    fn refusal_of_a_category(&self, operation: &str, error: StorageError) -> ErrorBody {
        match error {
            StorageError::NameTaken { name, .. } => {
                ErrorBody::conflict(format!("a category is called {name:?} already"))
            }
            StorageError::NoSuchCategory(id) => no_such_category(unsigned(id)),
            StorageError::BuiltinCategory(_) => {
                ErrorBody::conflict("a category that came with the program cannot be removed")
            }
            StorageError::TooLong {
                column,
                limit,
                length,
            } => ErrorBody::bad_request(format!(
                "{column} is {length} bytes long as it is stored; the limit is {limit}"
            )),
            error => self.faults.internal(operation, &error),
        }
    }

    /// Reads the categories at a start, and puts the six that come with the program on record
    /// where none of them is: a database made before this subphase, or a new one.
    pub(super) async fn read_the_categories(&mut self) -> Result<(), ErrorBody> {
        let mut rows = self
            .database
            .list_categories()
            .await
            .map_err(|error| self.faults.internal("reading the categories", &error))?;
        if !rows.iter().any(|row| row.is_builtin) {
            for (order, (name, extensions, kinds)) in (1..).zip(BUILT_IN) {
                let new = NewCategory {
                    name: (*name).to_owned(),
                    folder: None,
                    extensions: extensions.iter().map(|ending| (*ending).to_owned()).collect(),
                    mime_prefixes: kinds.iter().map(|kind| (*kind).to_owned()).collect(),
                    name_rule: None,
                    conflict_policy: None,
                    is_builtin: true,
                    sort_order: order,
                };
                match self.database.add_category(new).await {
                    Ok(row) => rows.push(row),
                    // A user's category of that name is there already: the built-in one is
                    // left out, and the rest are put on record.
                    Err(StorageError::NameTaken { .. }) => {
                        tracing::warn!(
                            name,
                            "a category of the user's has the name of one that comes with the program"
                        );
                    }
                    Err(error) => {
                        return Err(self.faults.internal("putting the categories on record", &error));
                    }
                }
            }
            tracing::info!("the six categories that come with the program are on record");
        }
        self.categories = Categories::from_record(rows);
        Ok(())
    }

    /// Sorts a download that is being added (docs/phase-6-plan.md, section 4.6): into the
    /// category the request names, else the one the ending of the name it will have belongs
    /// to (the request's name, else the address's), else the one the kind the server stated
    /// belongs to, where the request brought one, else none. With the category come its
    /// folder, the name its rule makes and its policy, each where the category has one.
    pub(super) fn sort(
        &self,
        named: Option<i64>,
        file_name: Option<&str>,
        address: Option<&AddressParts>,
        media_type: Option<&str>,
    ) -> Sorted {
        let name_in_address = address.and_then(|parts| parts.name.as_deref()).and_then(sanitise);
        let Some(category) = self
            .categories
            .decide(named, file_name, name_in_address.as_deref(), media_type)
        else {
            return Sorted::default();
        };
        // The rule for a name applies where the request names none, to the name the download
        // would have had: the one its address gives it. An address that gives none leaves the
        // name to the download's first answer, as it would be anyway.
        let file_name = match (&category.name_rule, file_name, &name_in_address, address) {
            (Some(rule), None, Some(name), Some(parts)) => {
                name_by_rule(rule, name, &parts.host, &self.schedules.today())
            }
            _ => None,
        };
        Sorted {
            category: Some(category.id),
            folder: category.folder.clone(),
            file_name,
            conflict: category.conflict_policy,
        }
    }

    /// `categories.list`: every category, in their order.
    pub(super) fn categories_list(&self) -> Result<Value, ErrorBody> {
        encode(CategoriesResult {
            categories: self.categories.rows().iter().map(category_said).collect(),
        })
    }

    /// An ending that another category names refuses the request: an ending belongs to one.
    fn endings_must_be_free(&self, extensions: &[String], except: Option<i64>) -> Result<(), ErrorBody> {
        for ending in extensions {
            if let Some(owner) = self.categories.other_owner_of(ending, except) {
                return Err(ErrorBody::conflict(format!(
                    "the ending {ending:?} belongs to the category {:?} already",
                    owner.name
                )));
            }
        }
        Ok(())
    }

    /// A folder a category is given: absolute, and there, as the engine reads a folder, in the
    /// form a record names it.
    async fn folder_of_a_category(&self, folder: &str) -> Result<String, ErrorBody> {
        let folder = absolute_folder("folder", folder)?;
        self.engine
            .check_folder(folder)
            .await
            .map_err(|failure| refusal(&failure))
    }

    /// `categories.create`: a category with a name no other has, after every category there
    /// is unless the request says where it stands.
    pub(super) async fn categories_create(
        &mut self,
        params: CreateCategoryParams,
    ) -> Result<Value, ErrorBody> {
        let extensions = params.extensions.unwrap_or_default();
        self.endings_must_be_free(&extensions, None)?;
        let folder = match params.folder.as_deref() {
            Some(folder) => Some(self.folder_of_a_category(folder).await?),
            None => None,
        };
        let sort_order = match params.sort_order {
            Some(order) => i64::from(order),
            None => {
                self.categories
                    .rows()
                    .iter()
                    .map(|row| row.sort_order)
                    .max()
                    .unwrap_or(0)
                    + 1
            }
        };
        let new = NewCategory {
            name: params.name,
            folder,
            extensions,
            mime_prefixes: params.mime_prefixes.unwrap_or_default(),
            name_rule: params.name_rule,
            conflict_policy: params.conflict_policy,
            is_builtin: false,
            sort_order,
        };
        let row = self
            .database
            .add_category(new)
            .await
            .map_err(|error| self.refusal_of_a_category("categories.create", error))?;
        let said = category_said(&row);
        self.categories.take(row);
        self.publish(Event::CategoryAdded(said.clone()));
        encode(said)
    }

    /// `categories.update`: what is to change of one category; `clear` takes the folder, the
    /// rule or the policy away. A built-in category can be given a folder, endings, kinds, a
    /// rule and a policy, and another name, like any other.
    pub(super) async fn categories_update(
        &mut self,
        params: UpdateCategoryParams,
    ) -> Result<Value, ErrorBody> {
        let id = number(params.id);
        if self.categories.row(id).is_none() {
            return Err(no_such_category(params.id));
        }
        if params.is_empty() {
            return self
                .categories
                .row(id)
                .map(category_said)
                .map_or_else(|| Err(no_such_category(params.id)), encode);
        }
        if let Some(extensions) = &params.extensions {
            self.endings_must_be_free(extensions, Some(id))?;
        }
        let folder = if params.clears(CategoryClear::Folder) {
            Some(None)
        } else {
            match params.folder.as_deref() {
                Some(folder) => Some(Some(self.folder_of_a_category(folder).await?)),
                None => None,
            }
        };
        let name_rule = if params.clears(CategoryClear::NameRule) {
            Some(None)
        } else {
            params.name_rule.clone().map(Some)
        };
        let conflict_policy = if params.clears(CategoryClear::ConflictPolicy) {
            Some(None)
        } else {
            params.conflict_policy.map(Some)
        };
        let patch = CategoryPatch {
            name: params.name,
            folder,
            extensions: params.extensions,
            mime_prefixes: params.mime_prefixes,
            name_rule,
            conflict_policy,
            sort_order: params.sort_order.map(i64::from),
        };
        let row = self
            .database
            .update_category(id, patch)
            .await
            .map_err(|error| self.refusal_of_a_category("categories.update", error))?
            .ok_or_else(|| no_such_category(params.id))?;
        let said = category_said(&row);
        self.categories.take(row);
        self.publish(Event::CategoryUpdated(said.clone()));
        encode(said)
    }

    /// `categories.delete`: the category goes, and its downloads are of none from then on,
    /// their folders as they are. One that came with the program stays (`conflict`).
    pub(super) async fn categories_delete(&mut self, params: IdParams) -> Result<Value, ErrorBody> {
        let id = number(params.id);
        let removed = self
            .database
            .remove_category(id)
            .await
            .map_err(|error| self.refusal_of_a_category("categories.delete", error))?
            .ok_or_else(|| no_such_category(params.id))?;
        self.categories.remove(id);
        self.publish(Event::CategoryRemoved(category_said(&removed)));
        encode(Nothing {})
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use ipc_protocol::fields_of_a_name_rule;

    use super::*;

    /// Whether a rule reads as one: the words hold every rule to its fields before it is saved.
    fn rule_reads(rule: &str) -> bool {
        fields_of_a_name_rule(rule).is_ok()
    }

    fn row(id: i64, name: &str, extensions: &[&str], kinds: &[&str]) -> CategoryRow {
        CategoryRow {
            id,
            name: name.to_owned(),
            folder: None,
            extensions: extensions.iter().map(|ending| (*ending).to_owned()).collect(),
            mime_prefixes: kinds.iter().map(|kind| (*kind).to_owned()).collect(),
            name_rule: None,
            conflict_policy: None,
            is_builtin: true,
            sort_order: id,
        }
    }

    fn built_in() -> Categories {
        Categories::from_record(
            (1..)
                .zip(BUILT_IN)
                .map(|(id, (name, extensions, kinds))| row(id, name, extensions, kinds))
                .collect(),
        )
    }

    #[test]
    fn the_six_built_in_categories_name_each_ending_once_and_their_kinds_read() {
        let categories = built_in();
        assert_eq!(categories.rows().len(), 6);
        let mut seen = HashMap::new();
        for category in categories.rows() {
            for ending in &category.extensions {
                assert_eq!(ending.to_lowercase(), *ending);
                assert!(!ending.contains('.'));
                assert_eq!(seen.insert(ending.clone(), category.id), None, "{ending}");
            }
            for kind in &category.mime_prefixes {
                assert!(kind.contains('/'), "{kind}");
            }
            assert!(category.name_rule.as_deref().is_none_or(rule_reads));
        }
        assert_eq!(categories.by_ending("mkv").unwrap().name, "Video");
        assert_eq!(categories.by_ending("gz").unwrap().name, "Archives");
        assert_eq!(categories.by_ending("MKV"), None);
        assert_eq!(categories.by_kind("video/webm").unwrap().name, "Video");
        assert_eq!(
            categories
                .by_kind("Application/PDF; charset=binary")
                .unwrap()
                .name,
            "Documents"
        );
        assert_eq!(categories.by_kind("application/pdfx"), None);
        assert_eq!(categories.by_kind("application/octet-stream"), None);
        assert_eq!(categories.by_kind(""), None);
    }

    #[test]
    fn the_ending_of_a_name_is_what_follows_its_last_dot() {
        assert_eq!(ending_of("film.MKV").as_deref(), Some("mkv"));
        assert_eq!(ending_of("backup.tar.gz").as_deref(), Some("gz"));
        assert_eq!(ending_of(".bashrc"), None);
        assert_eq!(ending_of("README"), None);
        assert_eq!(ending_of("name."), None);
        assert_eq!(ending_of("odd.end ing"), None);
        assert_eq!(stem_and_ending("backup.tar.gz"), ("backup.tar", "gz"));
        assert_eq!(stem_and_ending("README"), ("README", ""));
        assert_eq!(stem_and_ending(".bashrc"), (".bashrc", ""));
    }

    #[test]
    fn a_rule_makes_a_name_from_its_fields_and_what_cannot_be_a_name_makes_none() {
        let made = name_by_rule(
            "{date} {host} {stem} ({name}).{ext}",
            "report.pdf",
            "files.example",
            "2026-12-18",
        );
        assert_eq!(
            made.as_deref(),
            Some("2026-12-18 files.example report (report.pdf).pdf")
        );
        // A field the name has not got is nothing; a rule of nothing but such fields makes no
        // name, and the name is what it would have been.
        assert_eq!(
            name_by_rule("{stem}", "README", "h", "d").as_deref(),
            Some("README")
        );
        assert_eq!(name_by_rule("{ext}", "README", "h", "d"), None);
        assert_eq!(name_by_rule("..", "a.b", "h", "d"), None);
        // What the rules for a name do to every name: a separator of paths becomes nothing a
        // folder could be made of.
        assert_eq!(
            name_by_rule("{host}/{name}", "a.txt", "files.example", "d").as_deref(),
            Some("a.txt")
        );
        assert_eq!(
            name_by_rule("{date}_{name}", "a.txt", "h", "2026-12-18").as_deref(),
            Some("2026-12-18_a.txt")
        );
        // Text without fields is a name as it stands.
        assert_eq!(
            name_by_rule("fixed.bin", "a.txt", "h", "d").as_deref(),
            Some("fixed.bin")
        );
    }
}
