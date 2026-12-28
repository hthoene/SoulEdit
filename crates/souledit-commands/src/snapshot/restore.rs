//! `/restore`: brings the selection back out of a snapshot.

use std::sync::Arc;

use souledit_core::engine::Summary;
use souledit_core::snapshot::{Choice, ChunkError, Findings, RestoreOrder, Unpacked, Zone};
use souledit_core::snapshot::restore;
use soulkit::arguments;
use soulkit::command::{Optional, Switch};
use soulkit::message::{Message, Tone};

use super::{LATEST, RESTORE, SnapshotName, is_absence, not_granted, passed_over, shown, told};
use crate::edit::{finished, grouped};
use crate::limits::Limit;
use crate::{Command, Outcome, SoulEdit, Tell};

arguments! {
    struct Input for SoulEdit {
        biomes: bool = Switch('b'),
        entities: bool = Switch('e'),
        snapshot: Option<String> = Optional(SnapshotName),
    }
}

pub const COMMAND: Command = Command::with(&["restore"], RESTORE, |given, call| {
        let input = Input::read(given)?;
        let search = call.snapshots()?;
        let region = call.region()?;
        let tables = {
            let context = call.context()?;
            souledit_core::common::tables::Tables {
                states: Arc::clone(&context.states),
                biomes: Arc::clone(&context.biomes),
                entity_types: Arc::clone(&context.entity_types),
                placeable: Arc::clone(&context.placeable),
            }
        };
        let chosen = input.snapshot.or_else(|| call.session.with(|session| session.snapshot.clone()));
        let choice = match chosen {
            Some(name) if !name.eq_ignore_ascii_case(LATEST) => Choice::Named(name),
            _ => Choice::Latest,
        };
        let settings = &call.settings.snapshots;
        let zone = call.zone();
        let hint = not_granted(&search);
        let restoring = restore(RestoreOrder {
            search,
            choice,
            zone: call.zone_of_names(),
            shape: Arc::clone(&region.shape),
            biomes: input.biomes,
            entities: input.entities.then(|| call.limits().get(Limit::Entities)),
            tables,
            upgraders: call.state.schematics.upgraders(
                call.host,
                &call.settings.schematics,
                settings.load_older,
            ),
            unpacked: Unpacked::new(
                call.state.unpacking.next(),
                u64::from(settings.max_unpacked_mb) << 20,
            ),
        });
        let mut outcome = call.edit(region, restoring.operation)?;
        if let Outcome::Edit(edit) = &mut outcome {
            edit.entities = restoring.entities;
            let (outside, is_recorded) = (edit.outside, edit.recording.is_some());
            edit.tell = Some(Tell::new(move |summary| {
                let findings = restoring.report.take();
                let mut lines = about(&findings, summary, (outside, is_recorded), &zone);
                if findings.error.as_ref().is_some_and(is_absence) {
                    lines.extend(hint);
                }
                lines
            }));
        }
        Ok(outcome)
    })
.text("snapshot.restore")
.takes(Input::PARAMS);

/// What is told when it is over.
fn about(
    findings: &Findings,
    summary: &Summary,
    (outside, is_recorded): (bool, bool),
    zone: &Zone,
) -> Vec<Message> {
    if let Some(error) = &findings.error {
        return vec![told(error)];
    }
    let mut lines = finished(summary, outside, is_recorded);
    if let Some(snapshot) = &findings.snapshot {
        let time = shown(snapshot.time, zone);
        let from = Message::new("snapshot.restore.from").arg(snapshot.name.as_str());
        lines.push(from.arg(time));
    }
    lines.extend(passed_over(&findings.passed_over));
    let mut tell = |what: Message| lines.push(what.tone(Tone::Error));
    for (error, text) in [
        (ChunkError::Missing, "snapshot.restore.missing"),
        (ChunkError::Damaged, "snapshot.restore.damaged"),
        (ChunkError::Doubled, "snapshot.restore.doubled"),
        (ChunkError::Unnamed, "snapshot.restore.unnamed"),
        (ChunkError::NotUpgraded, "snapshot.restore.not-upgraded"),
        (ChunkError::Denied, "snapshot.restore.upgrade-denied"),
        (ChunkError::TooOld, "snapshot.restore.too-old"),
        (ChunkError::NoSpace, "snapshot.restore.no-space"),
        (ChunkError::Unloaded, "snapshot.restore.unloaded"),
        (ChunkError::Gone, "snapshot.restore.gone"),
        (ChunkError::Busy, "snapshot.restore.busy"),
    ] {
        if let Some(chunks) = findings.left.get(&error) {
            tell(Message::new(text).arg(grouped(chunks.len() as u64)));
        }
    }
    if let Some(chunks) = findings.left.get(&ChunkError::Refused) {
        let refused = Message::new("snapshot.restore.refused").arg(grouped(chunks.len() as u64));
        tell(refused.arg(findings.said.clone().unwrap_or_default()));
    }
    if !findings.unknown.is_empty() {
        let names: Vec<_> = findings.unknown.iter().map(String::as_str).collect();
        tell(Message::new("snapshot.restore.unknown").arg(names.join(", ")));
    }
    if !findings.lost.is_empty() {
        let count = grouped(findings.lost.len() as u64);
        tell(Message::new("snapshot.restore.lost-data").arg(count));
    }
    if !findings.ancient.is_empty() {
        let count = grouped(findings.ancient.len() as u64);
        tell(Message::new("snapshot.restore.ancient-data").arg(count));
    }
    if let Some(most) = findings.too_many_entities {
        tell(Message::new("snapshot.restore.many-entities").arg(grouped(most)));
    }
    if findings.lost_entities > 0 {
        let count = grouped(findings.lost_entities);
        tell(Message::new("snapshot.restore.lost-entities").arg(count));
    }
    if findings.ancient_entities > 0 {
        let count = grouped(findings.ancient_entities);
        tell(Message::new("snapshot.restore.ancient-entities").arg(count));
    }
    if !findings.without_biomes.is_empty() {
        let count = grouped(findings.without_biomes.len() as u64);
        tell(Message::new("snapshot.restore.without-biomes").arg(count));
    }
    if findings.is_newer {
        tell(Message::new("snapshot.restore.newer"));
    }
    if findings.is_unjoined {
        lines.push(Message::new("snapshot.restore.unjoined"));
    }
    lines
}
