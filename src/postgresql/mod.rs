pub mod database;
pub mod dbapplication;
pub mod dbrole;
pub mod dbstorage;
pub mod dbtenant;
pub mod dbuser;

use crate::TenetError;

/// Turns "no row matched" of an `UPDATE`/`DELETE` into [`TenetError::NotFoundError`].
pub(crate) fn require_affected(rows: usize) -> Result<(), TenetError> {
    match rows {
        0 => Err(TenetError::NotFoundError),
        _ => Ok(()),
    }
}

/// Turns "no row found" of a lookup into [`TenetError::NotFoundError`].
pub(crate) fn require_found<T>(result: Result<T, TenetError>) -> Result<T, TenetError> {
    result.map_err(|error| match error {
        TenetError::DatabaseError(diesel::result::Error::NotFound) => TenetError::NotFoundError,
        other => other,
    })
}
