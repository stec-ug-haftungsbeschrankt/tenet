pub mod database;
pub mod dbapplication;
pub mod dbpasskey;
pub mod dbrole;
pub mod dbsession;
pub mod dbstorage;
pub mod dbtenant;
pub mod dbtoken;
pub mod dbtotp;
pub mod dbuser;

use crate::TenetError;

/// Turns "no row matched" of an `UPDATE`/`DELETE` into [`TenetError::NotFoundError`].
pub(crate) fn require_affected(rows: usize) -> Result<(), TenetError> {
    match rows {
        0 => Err(TenetError::NotFoundError),
        _ => Ok(()),
    }
}
