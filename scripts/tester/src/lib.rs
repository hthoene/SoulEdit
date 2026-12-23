//! Writes a line per tick to `ticks` in its folder: the time (µs since 1970), the number of the
//! tick, the length of the tick before (ns), and what the world's thread has used so far of a
//! processor and has waited for one (ns).

use std::fs::File;
use std::io::Write as _;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use soulshale_plugin::prelude::*;
use soulshale_plugin::{Concurrent, Owner, data_dir, error, raw, scheduler, server};

struct Probe;

impl ConcurrentPlugin for Probe {
    fn load(_: &mut Load<Self, Concurrent>) -> Result<Self> {
        Ok(Self)
    }

    fn enable(&self, _: &Ctx<'_>) -> Result<()> {
        let folder = data_dir()?;
        let file =
            std::fs::create_dir_all(&folder).and_then(|()| File::create(folder.join("ticks")));
        let file = match file {
            Ok(file) => Mutex::new(file),
            Err(e) => {
                error!("no file for the ticks: {e}");
                return Ok(());
            }
        };
        let world = raw::worlds::find("minecraft:overworld")?;
        scheduler::every(Owner::World(world), 0, 1, move |_| {
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default();
            let tick = server::stats()?.tick;
            let (mut place, mut before) = (0, 0);
            raw::server::tick_times(&mut |&ns| {
                if place == (tick + 99) % 100 {
                    before = ns;
                }
                place += 1;
            })?;
            let used = std::fs::read_to_string("/proc/thread-self/schedstat").unwrap_or_default();
            if let Ok(mut file) = file.lock() {
                // Without the line the measurement notices the missing tick.
                let _ = write!(file, "{} {tick} {before} {used}", now.as_micros());
            }
            Ok(())
        })?;
        Ok(())
    }
}

soulshale_plugin::export_plugin!(concurrent Probe);
