//! Readers the app has seen, and manual links between records of one reader.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::db::{Result, Store, StoreError};

pub type ReaderId = i64;

/// A stored reader record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reader {
    pub id: ReaderId,
    pub device_id: Option<String>,
    pub mac: Option<String>,
    pub model: Option<String>,
    pub name: Option<String>,
    pub last_address: Option<String>,
    pub last_seen: Option<SystemTime>,
    /// The record that stands for the group this record is linked into, or
    /// `None` when this record stands for itself.
    pub same_as: Option<ReaderId>,
}

/// What the app learned about a reader when it saw it. `None` fields keep the
/// stored value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sighting {
    pub device_id: Option<String>,
    pub mac: Option<String>,
    pub model: Option<String>,
    pub name: Option<String>,
    pub address: Option<String>,
    pub seen_at: SystemTime,
}

impl Store {
    /// Stores a sighting and returns the record it belongs to. A record is
    /// matched by device id, then by MAC among records without a device id, so
    /// two different device ids never share a record. Otherwise a new record
    /// is created.
    pub fn record_sighting(&mut self, sighting: &Sighting) -> Result<ReaderId> {
        let device_id = clean(sighting.device_id.as_deref());
        let mac = sighting.mac.as_deref().and_then(normalize_mac);
        let tx = self.conn.transaction()?;
        let mut found = None;
        if let Some(device_id) = &device_id {
            found = tx
                .query_row(
                    "SELECT id FROM readers WHERE device_id = ?1",
                    [device_id],
                    |row| row.get(0),
                )
                .optional()?;
        }
        if found.is_none()
            && let Some(mac) = &mac
        {
            found = tx
                .query_row(
                    "SELECT id FROM readers WHERE mac = ?1 AND device_id IS NULL
                     ORDER BY id LIMIT 1",
                    [mac],
                    |row| row.get(0),
                )
                .optional()?;
        }
        let seen = to_millis(sighting.seen_at);
        let model = clean(sighting.model.as_deref());
        let name = clean(sighting.name.as_deref());
        let address = clean(sighting.address.as_deref());
        let id = match found {
            Some(id) => {
                tx.execute(
                    "UPDATE readers SET
                        device_id = COALESCE(?2, device_id),
                        mac = COALESCE(?3, mac),
                        model = COALESCE(?4, model),
                        name = COALESCE(?5, name),
                        last_address = COALESCE(?6, last_address),
                        last_seen = MAX(COALESCE(last_seen, ?7), ?7)
                     WHERE id = ?1",
                    params![id, device_id, mac, model, name, address, seen],
                )?;
                id
            }
            None => {
                tx.execute(
                    "INSERT INTO readers (device_id, mac, model, name, last_address, last_seen)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![device_id, mac, model, name, address, seen],
                )?;
                tx.last_insert_rowid()
            }
        };
        tx.commit()?;
        Ok(id)
    }

    pub fn reader(&self, id: ReaderId) -> Result<Option<Reader>> {
        Ok(self
            .conn
            .query_row(
                &format!("SELECT {COLUMNS} FROM readers WHERE id = ?1"),
                [id],
                from_row,
            )
            .optional()?)
    }

    /// All records, most recently seen first.
    pub fn readers(&self) -> Result<Vec<Reader>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {COLUMNS} FROM readers ORDER BY last_seen IS NULL, last_seen DESC, id"
        ))?;
        let rows = stmt.query_map([], from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Ids of every record linked as the same reader as `id`, `id` included,
    /// in ascending order.
    pub fn same_reader(&self, id: ReaderId) -> Result<Vec<ReaderId>> {
        let root = root_of(&self.conn, id)?;
        let mut stmt = self
            .conn
            .prepare("SELECT id FROM readers WHERE id = ?1 OR same_as = ?1 ORDER BY id")?;
        let ids = stmt
            .query_map([root], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(ids)
    }

    /// Links the records `a` and `b`, and everything already linked to either,
    /// as one reader. The lowest id of the two groups stands for the group.
    pub fn link_same_reader(&mut self, a: ReaderId, b: ReaderId) -> Result<()> {
        let tx = self.conn.transaction()?;
        let (ra, rb) = (root_of(&tx, a)?, root_of(&tx, b)?);
        if ra != rb {
            let (keep, merged) = (ra.min(rb), ra.max(rb));
            tx.execute(
                "UPDATE readers SET same_as = ?1 WHERE id = ?2 OR same_as = ?2",
                [keep, merged],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Takes `id` out of its group, undoing [`Store::link_same_reader`] for
    /// it. When `id` stood for the group, the lowest remaining id takes over.
    pub fn unlink_same_reader(&mut self, id: ReaderId) -> Result<()> {
        let tx = self.conn.transaction()?;
        let root = root_of(&tx, id)?;
        if root != id {
            tx.execute("UPDATE readers SET same_as = NULL WHERE id = ?1", [id])?;
        } else {
            let next: Option<ReaderId> = tx
                .query_row(
                    "SELECT MIN(id) FROM readers WHERE same_as = ?1",
                    [id],
                    |row| row.get(0),
                )
                .optional()?
                .flatten();
            if let Some(next) = next {
                tx.execute("UPDATE readers SET same_as = NULL WHERE id = ?1", [next])?;
                tx.execute(
                    "UPDATE readers SET same_as = ?1 WHERE same_as = ?2",
                    [next, id],
                )?;
            }
        }
        tx.commit()?;
        Ok(())
    }
}

const COLUMNS: &str = "id, device_id, mac, model, name, last_address, last_seen, same_as";

fn from_row(row: &Row<'_>) -> rusqlite::Result<Reader> {
    Ok(Reader {
        id: row.get(0)?,
        device_id: row.get(1)?,
        mac: row.get(2)?,
        model: row.get(3)?,
        name: row.get(4)?,
        last_address: row.get(5)?,
        last_seen: row.get::<_, Option<i64>>(6)?.map(from_millis),
        same_as: row.get(7)?,
    })
}

/// The record that stands for the group of `id`. Groups are one level deep.
fn root_of(conn: &Connection, id: ReaderId) -> Result<ReaderId> {
    let same_as: Option<Option<ReaderId>> = conn
        .query_row("SELECT same_as FROM readers WHERE id = ?1", [id], |row| {
            row.get(0)
        })
        .optional()?;
    match same_as {
        None => Err(StoreError::UnknownReader(id)),
        Some(root) => Ok(root.unwrap_or(id)),
    }
}

fn clean(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

/// `aa-bb-cc-dd-ee-ff` and `AA:BB:CC:DD:EE:FF` store the same way.
fn normalize_mac(mac: &str) -> Option<String> {
    clean(Some(mac)).map(|mac| mac.to_ascii_uppercase().replace('-', ":"))
}

fn to_millis(time: SystemTime) -> i64 {
    time.duration_since(UNIX_EPOCH).map_or(0, |elapsed| {
        i64::try_from(elapsed.as_millis()).unwrap_or(i64::MAX)
    })
}

fn from_millis(millis: i64) -> SystemTime {
    UNIX_EPOCH + Duration::from_millis(millis.max(0).unsigned_abs())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("studio.sqlite3")).unwrap();
        (dir, store)
    }

    fn at(secs: u64) -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(secs)
    }

    fn sighting(device_id: Option<&str>, mac: Option<&str>, secs: u64) -> Sighting {
        Sighting {
            device_id: device_id.map(str::to_owned),
            mac: mac.map(str::to_owned),
            model: None,
            name: None,
            address: None,
            seen_at: at(secs),
        }
    }

    fn new_reader(store: &mut Store, device_id: &str) -> ReaderId {
        store
            .record_sighting(&sighting(Some(device_id), None, 1))
            .unwrap()
    }

    #[test]
    fn a_sighting_stores_every_field() {
        let (_dir, mut store) = store();
        let id = store
            .record_sighting(&Sighting {
                device_id: Some("dev-1".into()),
                mac: Some("aa-bb-cc-dd-ee-ff".into()),
                model: Some("X4".into()),
                name: Some("Desk reader".into()),
                address: Some("192.168.1.20".into()),
                seen_at: at(1_700_000_000),
            })
            .unwrap();
        assert_eq!(
            store.reader(id).unwrap(),
            Some(Reader {
                id,
                device_id: Some("dev-1".into()),
                mac: Some("AA:BB:CC:DD:EE:FF".into()),
                model: Some("X4".into()),
                name: Some("Desk reader".into()),
                last_address: Some("192.168.1.20".into()),
                last_seen: Some(at(1_700_000_000)),
                same_as: None,
            })
        );
    }

    #[test]
    fn records_survive_reopening() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("studio.sqlite3");
        let mut store = Store::open(&path).unwrap();
        let id = new_reader(&mut store, "dev-1");
        drop(store);
        let store = Store::open(&path).unwrap();
        assert_eq!(
            store.reader(id).unwrap().unwrap().device_id.as_deref(),
            Some("dev-1")
        );
    }

    #[test]
    fn a_later_sighting_updates_the_same_record() {
        let (_dir, mut store) = store();
        let mut first = sighting(Some("dev-1"), None, 10);
        first.name = Some("Old name".into());
        first.address = Some("10.0.0.2".into());
        let id = store.record_sighting(&first).unwrap();

        let mut second = sighting(Some("dev-1"), Some("AA:BB:CC:DD:EE:FF"), 20);
        second.address = Some("10.0.0.9".into());
        assert_eq!(store.record_sighting(&second).unwrap(), id);

        let reader = store.reader(id).unwrap().unwrap();
        assert_eq!(reader.name.as_deref(), Some("Old name"));
        assert_eq!(reader.mac.as_deref(), Some("AA:BB:CC:DD:EE:FF"));
        assert_eq!(reader.last_address.as_deref(), Some("10.0.0.9"));
        assert_eq!(reader.last_seen, Some(at(20)));
        assert_eq!(store.readers().unwrap().len(), 1);
    }

    #[test]
    fn an_older_sighting_does_not_move_last_seen_back() {
        let (_dir, mut store) = store();
        let id = store
            .record_sighting(&sighting(Some("dev-1"), None, 20))
            .unwrap();
        store
            .record_sighting(&sighting(Some("dev-1"), None, 10))
            .unwrap();
        assert_eq!(store.reader(id).unwrap().unwrap().last_seen, Some(at(20)));
    }

    #[test]
    fn mac_matches_only_records_without_a_device_id() {
        let (_dir, mut store) = store();
        let usb = store
            .record_sighting(&sighting(None, Some("aa:bb:cc:dd:ee:ff"), 1))
            .unwrap();
        let wifi = store
            .record_sighting(&sighting(Some("dev-1"), Some("AA-BB-CC-DD-EE-FF"), 2))
            .unwrap();
        assert_eq!(usb, wifi);
        assert_eq!(
            store.reader(usb).unwrap().unwrap().device_id.as_deref(),
            Some("dev-1")
        );

        let other = store
            .record_sighting(&sighting(Some("dev-2"), Some("AA:BB:CC:DD:EE:FF"), 3))
            .unwrap();
        assert_ne!(other, usb);
    }

    #[test]
    fn blank_values_count_as_missing() {
        let (_dir, mut store) = store();
        let a = store
            .record_sighting(&sighting(Some("  "), Some(""), 1))
            .unwrap();
        let b = store.record_sighting(&sighting(Some(""), None, 2)).unwrap();
        assert_ne!(a, b);
        let reader = store.reader(a).unwrap().unwrap();
        assert_eq!(reader.device_id, None);
        assert_eq!(reader.mac, None);
    }

    #[test]
    fn readers_list_most_recently_seen_first() {
        let (_dir, mut store) = store();
        let old = store
            .record_sighting(&sighting(Some("old"), None, 10))
            .unwrap();
        let new = store
            .record_sighting(&sighting(Some("new"), None, 20))
            .unwrap();
        let ids: Vec<_> = store.readers().unwrap().iter().map(|r| r.id).collect();
        assert_eq!(ids, [new, old]);
    }

    #[test]
    fn link_and_unlink_two_records() {
        let (_dir, mut store) = store();
        let a = new_reader(&mut store, "a");
        let b = new_reader(&mut store, "b");

        store.link_same_reader(b, a).unwrap();
        assert_eq!(store.same_reader(a).unwrap(), [a, b]);
        assert_eq!(store.same_reader(b).unwrap(), [a, b]);
        assert_eq!(store.reader(b).unwrap().unwrap().same_as, Some(a));
        assert_eq!(store.reader(a).unwrap().unwrap().same_as, None);

        store.unlink_same_reader(b).unwrap();
        assert_eq!(store.same_reader(a).unwrap(), [a]);
        assert_eq!(store.same_reader(b).unwrap(), [b]);
        assert_eq!(store.reader(b).unwrap().unwrap().same_as, None);
    }

    #[test]
    fn linking_twice_changes_nothing() {
        let (_dir, mut store) = store();
        let a = new_reader(&mut store, "a");
        let b = new_reader(&mut store, "b");
        store.link_same_reader(a, b).unwrap();
        store.link_same_reader(b, a).unwrap();
        store.link_same_reader(a, a).unwrap();
        assert_eq!(store.same_reader(a).unwrap(), [a, b]);
    }

    #[test]
    fn linking_groups_merges_them() {
        let (_dir, mut store) = store();
        let a = new_reader(&mut store, "a");
        let b = new_reader(&mut store, "b");
        let c = new_reader(&mut store, "c");
        let d = new_reader(&mut store, "d");
        store.link_same_reader(a, b).unwrap();
        store.link_same_reader(c, d).unwrap();
        store.link_same_reader(d, b).unwrap();
        assert_eq!(store.same_reader(c).unwrap(), [a, b, c, d]);
        for id in [b, c, d] {
            assert_eq!(store.reader(id).unwrap().unwrap().same_as, Some(a));
        }
    }

    #[test]
    fn unlinking_the_group_record_hands_the_group_on() {
        let (_dir, mut store) = store();
        let a = new_reader(&mut store, "a");
        let b = new_reader(&mut store, "b");
        let c = new_reader(&mut store, "c");
        store.link_same_reader(a, b).unwrap();
        store.link_same_reader(a, c).unwrap();

        store.unlink_same_reader(a).unwrap();
        assert_eq!(store.same_reader(a).unwrap(), [a]);
        assert_eq!(store.same_reader(c).unwrap(), [b, c]);
        assert_eq!(store.reader(b).unwrap().unwrap().same_as, None);
        assert_eq!(store.reader(c).unwrap().unwrap().same_as, Some(b));
    }

    #[test]
    fn unlinking_a_lone_record_changes_nothing() {
        let (_dir, mut store) = store();
        let a = new_reader(&mut store, "a");
        store.unlink_same_reader(a).unwrap();
        assert_eq!(store.same_reader(a).unwrap(), [a]);
    }

    #[test]
    fn unknown_ids_are_reported() {
        let (_dir, mut store) = store();
        let a = new_reader(&mut store, "a");
        assert!(matches!(
            store.link_same_reader(a, 999),
            Err(StoreError::UnknownReader(999))
        ));
        assert!(matches!(
            store.unlink_same_reader(999),
            Err(StoreError::UnknownReader(999))
        ));
        assert!(matches!(
            store.same_reader(999),
            Err(StoreError::UnknownReader(999))
        ));
        assert_eq!(store.reader(999).unwrap(), None);
    }
}
