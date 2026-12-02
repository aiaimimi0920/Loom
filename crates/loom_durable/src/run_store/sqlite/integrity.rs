//! Opening a store validates indexed runs, their events and foreign keys before recovery.
use super::{
    sqlite_error, validated_stored_event_fields, validated_stored_run, RunStoreError,
    RunStoreResult,
};
use rusqlite::{Connection, Transaction, TransactionBehavior};
use std::collections::HashSet;

pub(in crate::run_store) struct OpenIntegrityScan<'db> {
    snapshot: Transaction<'db>,
    run_ids: HashSet<String>,
}

impl<'db> OpenIntegrityScan<'db> {
    pub(in crate::run_store) fn begin(connection: &'db mut Connection) -> RunStoreResult<Self> {
        // A WAL writer may commit a run and its first event between the two scans.
        // Deferred pins their shared view on first read without acquiring a write lock.
        let snapshot = connection
            .transaction_with_behavior(TransactionBehavior::Deferred)
            .map_err(sqlite_error)?;
        quick_check(&snapshot)?;
        let run_ids = validate_runs(&snapshot)?;
        Ok(Self { snapshot, run_ids })
    }

    pub(in crate::run_store) fn finish(self) -> RunStoreResult<()> {
        validate_events(&self.snapshot, &self.run_ids)?;
        let mut violations = 0_u64;
        self.snapshot
            .pragma_query(None, "foreign_key_check", |_| {
                violations += 1;
                Ok(())
            })
            .map_err(sqlite_error)?;
        if violations != 0 {
            return Err(RunStoreError::Integrity(format!(
                "SQLite foreign key check reported {violations} violation(s)"
            )));
        }
        self.snapshot.commit().map_err(sqlite_error)
    }
}

fn quick_check(connection: &Connection) -> RunStoreResult<()> {
    let mut results = Vec::new();
    connection
        .pragma_query(None, "quick_check", |row| {
            results.push(row.get::<_, String>(0)?);
            Ok(())
        })
        .map_err(sqlite_error)?;
    if results.len() != 1 || results[0] != "ok" {
        return Err(RunStoreError::Integrity(format!(
            "PRAGMA quick_check returned {}",
            results.join("; ")
        )));
    }
    Ok(())
}

fn validate_runs(connection: &Connection) -> RunStoreResult<HashSet<String>> {
    let mut ids = HashSet::new();
    let mut statement = connection
        .prepare("SELECT run_id, status, run_json FROM runs ORDER BY run_id")
        .map_err(sqlite_error)?;
    let rows = statement
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })
        .map_err(sqlite_error)?;
    for row in rows {
        let (id, status, json) = row.map_err(sqlite_error)?;
        validated_stored_run(&id, &status, &json)?;
        if let Some(duplicate) = ids.replace(id) {
            return Err(RunStoreError::Integrity(format!(
                "duplicate indexed run id `{duplicate}`"
            )));
        }
    }
    Ok(ids)
}

fn validate_events(connection: &Connection, run_ids: &HashSet<String>) -> RunStoreResult<()> {
    let mut statement = connection
        .prepare("SELECT sequence, run_id, kind, fields_json FROM run_events ORDER BY sequence")
        .map_err(sqlite_error)?;
    let rows = statement
        .query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
            ))
        })
        .map_err(sqlite_error)?;
    for row in rows {
        let (sequence, id, kind, json) = row.map_err(sqlite_error)?;
        if !run_ids.contains(&id) {
            return Err(RunStoreError::Integrity(format!(
                "run event sequence `{sequence}` references missing run `{id}`"
            )));
        }
        validated_stored_event_fields(sequence, &id, &kind, &json)?;
    }
    Ok(())
}
