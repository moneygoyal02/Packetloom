//! The categories: what a download is sorted into when it is added, by the ending of its name
//! or the kind its server states, with the folder a file of the category goes into and the rule
//! for its name (docs/phase-6-plan.md, sections 4.6 and 4.7; docs/roadmap.md, D100). One row of
//! `categories` each; a download refers to its category, and a category that goes leaves its
//! downloads without one.
//!
//! The endings and the kinds are lists of short texts, kept as JSON in a column with a limit in
//! bytes; everything else is a text with a limit, a word of the vocabulary or a whole number.

use ipc_protocol::ConflictPolicy;
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::StorageError;

/// Everything that is recorded of a category.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CategoryRow {
    pub id: i64,
    pub name: String,
    /// The folder a file of the category goes into, absolute. `None`: the folder of the settings.
    pub folder: Option<String>,
    /// Endings of a name, in lowercase and without the dot.
    pub extensions: Vec<String>,
    /// Beginnings of the kind a server states, `video/` for one.
    pub mime_prefixes: Vec<String>,
    /// The rule for the name of a file, with its fields in braces. `None`: the name as it comes.
    pub name_rule: Option<String>,
    /// What to do about a file that is there already. `None`: what the settings say.
    pub conflict_policy: Option<ConflictPolicy>,
    /// One of the six the engine makes for itself.
    pub is_builtin: bool,
    pub sort_order: i64,
}

/// A category that is about to be recorded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewCategory {
    pub name: String,
    pub folder: Option<String>,
    pub extensions: Vec<String>,
    pub mime_prefixes: Vec<String>,
    pub name_rule: Option<String>,
    pub conflict_policy: Option<ConflictPolicy>,
    pub is_builtin: bool,
    pub sort_order: i64,
}

/// Changes to the record of one category: what is named is written, the rest stays.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CategoryPatch {
    pub name: Option<String>,
    /// `Some(None)` takes the folder away.
    pub folder: Option<Option<String>>,
    pub extensions: Option<Vec<String>>,
    pub mime_prefixes: Option<Vec<String>>,
    pub name_rule: Option<Option<String>>,
    pub conflict_policy: Option<Option<ConflictPolicy>>,
    pub sort_order: Option<i64>,
}

/// The limits in bytes of the columns that take text from outside, as the table has them.
pub const CATEGORY_TEXT_LIMITS: &[(&str, usize)] = &[
    ("name", 256),
    ("folder", 32768),
    ("extensions", 4096),
    ("mime_prefixes", 4096),
    ("name_rule", 255),
];

const COLUMNS: &str =
    "id, name, folder, extensions, mime_prefixes, name_rule, conflict_policy, is_builtin, sort_order";

fn limit_of(column: &'static str) -> usize {
    CATEGORY_TEXT_LIMITS
        .iter()
        .find(|(name, _)| *name == column)
        .map_or(usize::MAX, |(_, limit)| *limit)
}

fn check_text(column: &'static str, value: &str) -> Result<(), StorageError> {
    let limit = limit_of(column);
    if value.len() > limit {
        return Err(StorageError::TooLong {
            column,
            limit,
            length: value.len(),
        });
    }
    Ok(())
}

/// A list of short texts as the column holds it: JSON, held to the column's limit.
fn encoded(column: &'static str, list: &[String]) -> Result<String, StorageError> {
    let text = serde_json::to_string(list)?;
    check_text(column, &text)?;
    Ok(text)
}

fn decoded(column: &'static str, text: &str) -> Result<Vec<String>, StorageError> {
    serde_json::from_str(text).map_err(|_| StorageError::Unreadable {
        column,
        value: text.to_owned(),
    })
}

fn read_row(row: &Row<'_>) -> Result<CategoryRow, StorageError> {
    let extensions: String = row.get(3)?;
    let mime_prefixes: String = row.get(4)?;
    let conflict_policy: Option<String> = row.get(6)?;
    Ok(CategoryRow {
        id: row.get(0)?,
        name: row.get(1)?,
        folder: row.get(2)?,
        extensions: decoded("extensions", &extensions)?,
        mime_prefixes: decoded("mime_prefixes", &mime_prefixes)?,
        name_rule: row.get(5)?,
        conflict_policy: conflict_policy
            .map(|policy| {
                ConflictPolicy::ALL
                    .iter()
                    .copied()
                    .find(|candidate| candidate.as_str() == policy)
                    .ok_or_else(|| StorageError::Unreadable {
                        column: "conflict_policy",
                        value: policy.clone(),
                    })
            })
            .transpose()?,
        is_builtin: row.get::<_, i64>(7)? != 0,
        sort_order: row.get(8)?,
    })
}

fn mapped(row: &Row<'_>) -> rusqlite::Result<Result<CategoryRow, StorageError>> {
    Ok(read_row(row))
}

fn is_a_taken_name(error: &rusqlite::Error) -> bool {
    matches!(
        error,
        rusqlite::Error::SqliteFailure(failure, _)
            if failure.code == rusqlite::ErrorCode::ConstraintViolation
                && failure.extended_code == rusqlite::ffi::SQLITE_CONSTRAINT_UNIQUE
    )
}

/// The row of one category. `None` if there is no such category.
pub(crate) fn row(connection: &Connection, id: i64) -> Result<Option<CategoryRow>, StorageError> {
    connection
        .prepare_cached(&format!("SELECT {COLUMNS} FROM categories WHERE id = ?1"))?
        .query_row(params![id], mapped)
        .optional()?
        .transpose()
}

/// The row of a category that must be there.
pub(crate) fn must_exist(connection: &Connection, id: i64) -> Result<CategoryRow, StorageError> {
    row(connection, id)?.ok_or(StorageError::NoSuchCategory(id))
}

/// Every category, in their order and then in the order they were made.
pub(crate) fn list(connection: &Connection) -> Result<Vec<CategoryRow>, StorageError> {
    let mut statement = connection.prepare_cached(&format!(
        "SELECT {COLUMNS} FROM categories ORDER BY sort_order, id"
    ))?;
    let rows = statement.query_map([], mapped)?;
    let mut categories = Vec::new();
    for row in rows {
        categories.push(row??);
    }
    Ok(categories)
}

/// Records a category. A name that is there already refuses it.
pub(crate) fn add(connection: &mut Connection, new: &NewCategory) -> Result<CategoryRow, StorageError> {
    check_text("name", &new.name)?;
    if let Some(folder) = &new.folder {
        check_text("folder", folder)?;
    }
    if let Some(rule) = &new.name_rule {
        check_text("name_rule", rule)?;
    }
    let extensions = encoded("extensions", &new.extensions)?;
    let mime_prefixes = encoded("mime_prefixes", &new.mime_prefixes)?;
    let transaction = connection.transaction()?;
    let written = transaction
        .prepare_cached(
            "INSERT INTO categories (name, folder, extensions, mime_prefixes, name_rule, conflict_policy,
                                     is_builtin, sort_order)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        )?
        .execute(params![
            new.name,
            new.folder,
            extensions,
            mime_prefixes,
            new.name_rule,
            new.conflict_policy.map(ConflictPolicy::as_str),
            i64::from(new.is_builtin),
            new.sort_order,
        ]);
    if let Err(error) = written {
        if is_a_taken_name(&error) {
            return Err(StorageError::NameTaken {
                kind: "category",
                name: new.name.clone(),
            });
        }
        return Err(error.into());
    }
    let id = transaction.last_insert_rowid();
    let row = must_exist(&transaction, id)?;
    transaction.commit()?;
    Ok(row)
}

/// Writes `patch` to the record of one category. Returns the row as the write left it; `None`
/// for a number that names no category.
pub(crate) fn update(
    connection: &mut Connection,
    id: i64,
    patch: &CategoryPatch,
) -> Result<Option<CategoryRow>, StorageError> {
    let transaction = connection.transaction()?;
    let Some(before) = row(&transaction, id)? else {
        return Ok(None);
    };
    let after = CategoryRow {
        id,
        name: patch.name.clone().unwrap_or(before.name),
        folder: patch.folder.clone().unwrap_or(before.folder),
        extensions: patch.extensions.clone().unwrap_or(before.extensions),
        mime_prefixes: patch.mime_prefixes.clone().unwrap_or(before.mime_prefixes),
        name_rule: patch.name_rule.clone().unwrap_or(before.name_rule),
        conflict_policy: patch.conflict_policy.unwrap_or(before.conflict_policy),
        is_builtin: before.is_builtin,
        sort_order: patch.sort_order.unwrap_or(before.sort_order),
    };
    check_text("name", &after.name)?;
    if let Some(folder) = &after.folder {
        check_text("folder", folder)?;
    }
    if let Some(rule) = &after.name_rule {
        check_text("name_rule", rule)?;
    }
    let extensions = encoded("extensions", &after.extensions)?;
    let mime_prefixes = encoded("mime_prefixes", &after.mime_prefixes)?;
    let written = transaction
        .prepare_cached(
            "UPDATE categories SET name = ?2, folder = ?3, extensions = ?4, mime_prefixes = ?5,
                                   name_rule = ?6, conflict_policy = ?7, sort_order = ?8
             WHERE id = ?1",
        )?
        .execute(params![
            id,
            after.name,
            after.folder,
            extensions,
            mime_prefixes,
            after.name_rule,
            after.conflict_policy.map(ConflictPolicy::as_str),
            after.sort_order,
        ]);
    if let Err(error) = written {
        if is_a_taken_name(&error) {
            return Err(StorageError::NameTaken {
                kind: "category",
                name: after.name,
            });
        }
        return Err(error.into());
    }
    transaction.commit()?;
    Ok(Some(after))
}

/// Takes a category off the record. Its downloads are of no category from then on, by the
/// table's own doing. Returns the row as it was; `None` for a number that names no category.
/// One that came with the program is refused ([`StorageError::BuiltinCategory`]).
pub(crate) fn remove(connection: &mut Connection, id: i64) -> Result<Option<CategoryRow>, StorageError> {
    let transaction = connection.transaction()?;
    let Some(before) = row(&transaction, id)? else {
        return Ok(None);
    };
    if before.is_builtin {
        return Err(StorageError::BuiltinCategory(id));
    }
    transaction
        .prepare_cached("DELETE FROM categories WHERE id = ?1")?
        .execute(params![id])?;
    transaction.commit()?;
    Ok(Some(before))
}
