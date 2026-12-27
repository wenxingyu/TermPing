//! Bounded local delivery metadata. Never store task content, paths, or transport errors.
use notify_channels::Delivery;
use notify_types::{now_ms, Notification};
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use std::{io, path::Path, time::Duration};

const DAY_MS: u64 = 86_400_000;

fn connect(root: &Path) -> io::Result<Connection> {
    crate::private::ensure(root)?;
    let db = Connection::open(root.join("history.sqlite3")).map_err(io::Error::other)?;
    db.busy_timeout(Duration::from_millis(200))
        .map_err(io::Error::other)?;
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS deliveries(
        id INTEGER PRIMARY KEY, at INTEGER NOT NULL, metadata TEXT NOT NULL)",
    )
    .map_err(io::Error::other)?;
    Ok(db)
}

pub(crate) fn record(root: &Path, note: &Notification, report: &Delivery) -> io::Result<()> {
    if report.skipped || report.results.is_empty() {
        return Ok(());
    }
    let results: Vec<_> = report
        .results
        .iter()
        .map(|r| {
            json!({
                "channel": r.channel, "ok": r.ok, "stage": r.stage
            })
        })
        .collect();
    let metadata = json!({
        "source":note.source, "kind":note.kind, "origin":note.origin,
        "test": note.origin == notify_types::Origin::Cli && note.session_id == "desktop-test",
        "duration":note.task.duration_ms, "results": results
    });
    let mut db = connect(root)?;
    let tx = db.transaction().map_err(io::Error::other)?;
    let now = now_ms();
    tx.execute(
        "INSERT INTO deliveries(at,metadata) VALUES(?1,?2)",
        params![now as i64, metadata.to_string()],
    )
    .map_err(io::Error::other)?;
    tx.execute(
        "DELETE FROM deliveries WHERE at < ?1 OR id <= (SELECT max(id) FROM deliveries) - 500",
        [now.saturating_sub(DAY_MS) as i64],
    )
    .map_err(io::Error::other)?;
    tx.commit().map_err(io::Error::other)
}

pub fn recent(root: &Path) -> io::Result<Vec<Value>> {
    let db = connect(root)?;
    let mut statement = db
        .prepare("SELECT id,at,metadata FROM deliveries WHERE at >= ?1 ORDER BY id DESC LIMIT 500")
        .map_err(io::Error::other)?;
    let rows = statement
        .query_map([now_ms().saturating_sub(DAY_MS) as i64], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, String>(2)?,
            ))
        })
        .map_err(io::Error::other)?;
    rows.map(|row| {
        let (id, at, data) = row.map_err(io::Error::other)?;
        let mut item: Value = serde_json::from_str(&data)?;
        if !item.is_object() {
            return Err(io::Error::other("Invalid delivery metadata"));
        }
        item["at"] = json!(at);
        item["id"] = json!(id);
        Ok(item)
    })
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use notify_channels::{Outcome, Stage};

    #[test]
    fn history_omits_content_skips_and_old_rows() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("daemon");
        let job = crate::test_job("codex", "private prompt".into());
        let note = notify_core::Session::default().apply(&job.event).unwrap();
        record(&root, &note, &Delivery::skip("disabled")).unwrap();
        assert!(recent(&root).unwrap().is_empty());
        let db = connect(&root).unwrap();
        db.execute("INSERT INTO deliveries(at,metadata) VALUES(0,'{}')", [])
            .unwrap();
        let report = Delivery {
            skipped: false,
            reason: None,
            summary: Some(json!("private summary")),
            results: vec![Outcome {
                channel: "telegram",
                ok: false,
                error: Some("private URL".into()),
                stage: Stage::Rejected,
                message_id: None,
                destinations: vec![],
            }],
        };
        record(&root, &note, &report).unwrap();
        let rows = recent(&root).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["results"][0]["stage"], "rejected");
        assert!(!rows[0].to_string().contains("private"));
    }
}
