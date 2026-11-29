//! Friend codes and requests, in SQLite.
//!
//! Every method takes `now` (Unix seconds) so tests control the clock.

use anyhow::Result;
use rand::Rng;
use rusqlite::{Connection, OptionalExtension, params};
use std::sync::Mutex;

pub const DAY: i64 = 86_400;
/// A rolled code isn't handed out again for this long.
pub const QUARANTINE: i64 = 90 * DAY;
/// Unanswered requests disappear after this long.
pub const REQUEST_TTL: i64 = 30 * DAY;
/// Lookups (adding by code) per user per hour.
pub const LOOKUPS_PER_HOUR: i64 = 20;
/// Wrong codes in a day before adding is locked for a day.
pub const MISSES_PER_DAY: i64 = 10;

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Request {
    pub id: i64,
    pub from: String,
    pub created_at: i64,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Add {
    /// Always what the sender sees, whether or not the code exists.
    Sent,
    /// Too many lookups or misses; try later.
    Limited,
}

pub struct Store {
    db: Mutex<Connection>,
}

impl Store {
    pub fn open(path: &str) -> Result<Self> {
        let db = Connection::open(path)?;
        db.execute_batch(
            "PRAGMA journal_mode = WAL;
             CREATE TABLE IF NOT EXISTS codes (
                 code TEXT PRIMARY KEY,
                 user TEXT NOT NULL,
                 retired_at INTEGER
             );
             CREATE UNIQUE INDEX IF NOT EXISTS codes_active ON codes(user) WHERE retired_at IS NULL;
             CREATE TABLE IF NOT EXISTS requests (
                 id INTEGER PRIMARY KEY,
                 from_user TEXT NOT NULL,
                 to_user TEXT NOT NULL,
                 created_at INTEGER NOT NULL,
                 UNIQUE(from_user, to_user)
             );
             CREATE TABLE IF NOT EXISTS blocks (
                 owner TEXT NOT NULL,
                 blocked TEXT NOT NULL,
                 PRIMARY KEY (owner, blocked)
             );
             CREATE TABLE IF NOT EXISTS attempts (
                 user TEXT NOT NULL,
                 at INTEGER NOT NULL,
                 miss INTEGER NOT NULL
             );
             CREATE INDEX IF NOT EXISTS attempts_user ON attempts(user, at);",
        )?;
        Ok(Self { db: Mutex::new(db) })
    }

    pub fn memory() -> Result<Self> {
        Self::open(":memory:")
    }

    /// The user's code, creating one on first use.
    pub fn code(&self, user: &str, now: i64) -> Result<String> {
        let db = self.db.lock().unwrap();
        if let Some(c) = active_code(&db, user)? {
            return Ok(c);
        }
        new_code(&db, user, now)
    }

    /// Retire the current code and issue a new one. The old one stops working now.
    pub fn roll(&self, user: &str, now: i64) -> Result<String> {
        let db = self.db.lock().unwrap();
        db.execute(
            "UPDATE codes SET retired_at = ?2 WHERE user = ?1 AND retired_at IS NULL",
            params![user, now],
        )?;
        new_code(&db, user, now)
    }

    /// Ask the owner of `code` to be friends. Reveals nothing about the owner.
    pub fn add(&self, from: &str, code: &str, now: i64) -> Result<Add> {
        let db = self.db.lock().unwrap();
        db.execute("DELETE FROM attempts WHERE at < ?1", params![now - DAY])?;
        let (hour, misses): (i64, i64) = db.query_row(
            "SELECT COUNT(*) FILTER (WHERE at >= ?2), COALESCE(SUM(miss), 0) FROM attempts WHERE user = ?1",
            params![from, now - 3600],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        if hour >= LOOKUPS_PER_HOUR || misses >= MISSES_PER_DAY {
            return Ok(Add::Limited);
        }
        let owner: Option<String> = db
            .query_row(
                "SELECT user FROM codes WHERE code = ?1 AND retired_at IS NULL",
                params![normalize(code)],
                |r| r.get(0),
            )
            .optional()?;
        db.execute(
            "INSERT INTO attempts (user, at, miss) VALUES (?1, ?2, ?3)",
            params![from, now, owner.is_none() as i64],
        )?;
        let Some(owner) = owner else {
            return Ok(Add::Sent);
        };
        if owner == from {
            return Ok(Add::Sent);
        }
        let blocked: bool = db.query_row(
            "SELECT EXISTS(SELECT 1 FROM blocks WHERE owner = ?1 AND blocked = ?2)",
            params![owner, from],
            |r| r.get(0),
        )?;
        if !blocked {
            db.execute(
                "INSERT INTO requests (from_user, to_user, created_at) VALUES (?1, ?2, ?3)
                 ON CONFLICT(from_user, to_user) DO UPDATE SET created_at = excluded.created_at",
                params![from, owner, now],
            )?;
        }
        Ok(Add::Sent)
    }

    /// Requests waiting for this user, newest first. Expired ones are dropped.
    pub fn incoming(&self, user: &str, now: i64) -> Result<Vec<Request>> {
        let db = self.db.lock().unwrap();
        db.execute(
            "DELETE FROM requests WHERE created_at < ?1",
            params![now - REQUEST_TTL],
        )?;
        let mut stmt = db.prepare(
            "SELECT id, from_user, created_at FROM requests WHERE to_user = ?1 ORDER BY created_at DESC",
        )?;
        let rows = stmt.query_map(params![user], |r| {
            Ok(Request {
                id: r.get(0)?,
                from: r.get(1)?,
                created_at: r.get(2)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Remove a request addressed to `user`; returns who sent it.
    pub fn take(&self, user: &str, id: i64) -> Result<Option<String>> {
        let db = self.db.lock().unwrap();
        Ok(db
            .query_row(
                "DELETE FROM requests WHERE id = ?1 AND to_user = ?2 RETURNING from_user",
                params![id, user],
                |r| r.get(0),
            )
            .optional()?)
    }

    /// Never hear from `blocked` again, even after they roll their code.
    pub fn block(&self, owner: &str, blocked: &str) -> Result<()> {
        let db = self.db.lock().unwrap();
        db.execute(
            "INSERT OR IGNORE INTO blocks (owner, blocked) VALUES (?1, ?2)",
            params![owner, blocked],
        )?;
        db.execute(
            "DELETE FROM requests WHERE to_user = ?1 AND from_user = ?2",
            params![owner, blocked],
        )?;
        Ok(())
    }
}

/// `534-3456`, `534 3456` and `5343456` are the same code.
pub fn normalize(code: &str) -> String {
    code.chars().filter(|c| c.is_ascii_digit()).collect()
}

fn active_code(db: &Connection, user: &str) -> Result<Option<String>> {
    Ok(db
        .query_row(
            "SELECT code FROM codes WHERE user = ?1 AND retired_at IS NULL",
            params![user],
            |r| r.get(0),
        )
        .optional()?)
}

/// A random 7-digit code (no leading zero) that's free: never used, or
/// retired longer ago than the quarantine.
fn new_code(db: &Connection, user: &str, now: i64) -> Result<String> {
    let mut rng = rand::rng();
    for _ in 0..50 {
        let code = rng.random_range(1_000_000..10_000_000).to_string();
        let taken: bool = db.query_row(
            "SELECT EXISTS(SELECT 1 FROM codes WHERE code = ?1 AND (retired_at IS NULL OR retired_at > ?2))",
            params![code, now - QUARANTINE],
            |r| r.get(0),
        )?;
        if !taken {
            db.execute("DELETE FROM codes WHERE code = ?1", params![code])?;
            db.execute(
                "INSERT INTO codes (code, user) VALUES (?1, ?2)",
                params![code, user],
            )?;
            return Ok(code);
        }
    }
    anyhow::bail!("couldn't find a free code")
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "@ana:pagr.test";
    const B: &str = "@ben:pagr.test";

    #[test]
    fn codes_are_seven_digits_and_stable() {
        let s = Store::memory().unwrap();
        let c = s.code(A, 0).unwrap();
        assert_eq!(c.len(), 7);
        assert!(!c.starts_with('0'));
        assert_eq!(s.code(A, 5).unwrap(), c);
    }

    #[test]
    fn add_request_accept() {
        let s = Store::memory().unwrap();
        let code = s.code(B, 0).unwrap();
        assert_eq!(
            s.add(A, &format!("{} {}", &code[..3], &code[3..]), 10)
                .unwrap(),
            Add::Sent
        );
        let reqs = s.incoming(B, 20).unwrap();
        assert_eq!(reqs.len(), 1);
        assert_eq!(reqs[0].from, A);
        assert_eq!(s.take(B, reqs[0].id).unwrap().as_deref(), Some(A));
        assert!(s.incoming(B, 30).unwrap().is_empty());
        // Someone else can't take your request.
        s.add(A, &code, 40).unwrap();
        let id = s.incoming(B, 41).unwrap()[0].id;
        assert_eq!(s.take(A, id).unwrap(), None);
    }

    #[test]
    fn wrong_codes_look_the_same_as_right_ones() {
        let s = Store::memory().unwrap();
        s.code(B, 0).unwrap();
        assert_eq!(s.add(A, "0000000", 1).unwrap(), Add::Sent);
        assert_eq!(s.add(A, &s.code(A, 1).unwrap(), 2).unwrap(), Add::Sent); // own code
        assert!(s.incoming(A, 3).unwrap().is_empty());
    }

    #[test]
    fn a_rolled_code_stops_working_and_is_quarantined() {
        let s = Store::memory().unwrap();
        let old = s.code(B, 0).unwrap();
        let new = s.roll(B, 100).unwrap();
        assert_ne!(old, new);
        s.add(A, &old, 200).unwrap();
        assert!(s.incoming(B, 201).unwrap().is_empty());
        // Nobody else gets the old code during quarantine.
        let db = s.db.lock().unwrap();
        let taken: bool = db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM codes WHERE code = ?1 AND retired_at > ?2)",
                params![old, 200 - QUARANTINE],
                |r| r.get(0),
            )
            .unwrap();
        assert!(taken);
    }

    #[test]
    fn twenty_lookups_an_hour() {
        let s = Store::memory().unwrap();
        let code = s.code(B, 0).unwrap();
        for i in 0..LOOKUPS_PER_HOUR {
            assert_eq!(s.add(A, &code, 1000 + i).unwrap(), Add::Sent);
        }
        assert_eq!(s.add(A, &code, 1100).unwrap(), Add::Limited);
        assert_eq!(s.add(A, &code, 1000 + 3601).unwrap(), Add::Sent);
    }

    #[test]
    fn repeated_misses_lock_for_a_day() {
        let s = Store::memory().unwrap();
        let code = s.code(B, 0).unwrap();
        for i in 0..MISSES_PER_DAY {
            s.add(A, "1111111", i * 400).unwrap();
        }
        let later = MISSES_PER_DAY * 400 + 10;
        assert_eq!(s.add(A, &code, later).unwrap(), Add::Limited);
        assert_eq!(s.add(A, &code, DAY + 4000).unwrap(), Add::Sent);
    }

    #[test]
    fn blocks_survive_a_roll_and_requests_expire() {
        let s = Store::memory().unwrap();
        let code = s.code(B, 0).unwrap();
        s.add(A, &code, 1).unwrap();
        s.block(B, A).unwrap();
        assert!(s.incoming(B, 2).unwrap().is_empty());
        let new = s.roll(B, 3).unwrap();
        s.add(A, &new, 4).unwrap();
        assert!(s.incoming(B, 5).unwrap().is_empty());

        let c = Store::memory().unwrap();
        let code = c.code(B, 0).unwrap();
        c.add(A, &code, 0).unwrap();
        assert_eq!(c.incoming(B, REQUEST_TTL - 1).unwrap().len(), 1);
        assert!(c.incoming(B, REQUEST_TTL + 1).unwrap().is_empty());
    }
}
