use rui::Store;
use std::{
    collections::BTreeMap,
    io,
    sync::{Arc, mpsc},
    time::Duration,
};

#[derive(PartialEq)]
pub(crate) struct Process {
    pub name: String,
    pub cpu: f32,
    pub rss: u64,
    since: u64,
}

impl Process {
    pub fn key(&self, pid: u32) -> String {
        format!("{pid}:{}", self.since)
    }
}

type Processes = BTreeMap<u32, Process>;

#[derive(Default)]
pub(crate) struct Sample {
    pub tick: u64,
    pub error: Option<String>,
    pub data: Arc<Processes>,
}

impl PartialEq for Sample {
    fn eq(&self, other: &Self) -> bool {
        self.tick == other.tick && self.error == other.error && Arc::ptr_eq(&self.data, &other.data)
    }
}

impl Sample {
    pub(crate) fn next(&self, result: io::Result<Processes>) -> Self {
        let tick = self.tick + 1;
        match result {
            Err(error) => Self {
                tick,
                error: Some(error.to_string()),
                data: self.data.clone(),
            },
            Ok(mut rows) => {
                // Never reuse a selection after an observed exit or a name change.
                for (&pid, row) in &mut rows {
                    row.since = self
                        .data
                        .get(&pid)
                        .filter(|p| p.name == row.name)
                        .map_or(tick, |p| p.since);
                }
                Self {
                    tick,
                    error: None,
                    data: Arc::new(rows),
                }
            }
        }
    }
}

pub(crate) fn demo(tick: u64) -> Processes {
    (1..=1000_u32)
        .map(|pid| {
            let phase = (pid as u64 * 37 + tick * 11) % 1000;
            (
                pid,
                Process {
                    name: format!(
                        "{} {pid:04}",
                        ["索引", "Worker", "预览", "Sync"][pid as usize % 4]
                    ),
                    cpu: phase as f32 / 10.,
                    rss: 2048 + 360 * phase,
                    since: 0,
                },
            )
        })
        .collect()
}

#[cfg(any(target_os = "linux", target_os = "macos", test))]
pub(crate) fn parse(text: &str) -> io::Result<Processes> {
    let invalid = || io::Error::new(io::ErrorKind::InvalidData, "无法解析进程数据");
    let mut rows = Processes::new();
    for mut line in text.lines().filter(|line| !line.trim().is_empty()) {
        let mut field = || {
            let (word, rest) = line
                .trim_start()
                .split_once(char::is_whitespace)
                .ok_or_else(invalid)?;
            line = rest;
            Ok::<_, io::Error>(word)
        };
        let pid = field()?.parse().map_err(|_| invalid())?;
        let cpu: f32 = field()?.parse().map_err(|_| invalid())?;
        let rss = field()?.parse().map_err(|_| invalid())?;
        let name = line.trim().to_owned();
        if name.is_empty()
            || !cpu.is_finite()
            || cpu < 0.
            || rows
                .insert(
                    pid,
                    Process {
                        name,
                        cpu,
                        rss,
                        since: 0,
                    },
                )
                .is_some()
        {
            return Err(invalid());
        }
    }
    if rows.is_empty() {
        return Err(invalid());
    }
    Ok(rows)
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn system_processes() -> io::Result<Processes> {
    let output = std::process::Command::new("/bin/ps")
        .env("LC_ALL", "C")
        .args(["-A", "-o", "pid=,pcpu=,rss=,ucomm="])
        .output()?;
    if !output.status.success() {
        return Err(io::Error::other(format!("ps: {}", output.status)));
    }
    parse(&String::from_utf8_lossy(&output.stdout))
}

pub(crate) struct Feed {
    pub latest: Store<Arc<Sample>>,
    // Last owner closing the channel wakes the worker without joining on the UI thread.
    pub(crate) _stop: mpsc::Sender<()>,
}

fn poll(
    stop: mpsc::Receiver<()>,
    latest: Store<Arc<Sample>>,
    mut read: impl FnMut(u64) -> io::Result<Processes>,
) {
    let mut sample = Arc::new(Sample::default());
    while let Err(mpsc::TryRecvError::Empty) = stop.try_recv() {
        let next = sample.next(read(sample.tick));
        if !matches!(stop.try_recv(), Err(mpsc::TryRecvError::Empty)) {
            break;
        }
        sample = Arc::new(next);
        latest.set(sample.clone());
        if !matches!(
            stop.recv_timeout(Duration::from_secs(1)),
            Err(mpsc::RecvTimeoutError::Timeout)
        ) {
            break;
        }
    }
}

pub(crate) fn start(system: bool) -> io::Result<Arc<Feed>> {
    let reader: fn(u64) -> io::Result<Processes> = if system {
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        {
            |_| system_processes()
        }
        #[cfg(not(any(target_os = "linux", target_os = "macos")))]
        {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "--system requires macOS or Linux",
            ));
        }
    } else {
        |tick| Ok(demo(tick))
    };
    let (tx, rx) = mpsc::channel();
    let latest = Store::default();
    let feed = Arc::new(Feed { latest, _stop: tx });
    let store = feed.latest.clone();
    std::thread::Builder::new()
        .name("samples".into())
        .spawn(move || poll(rx, store, reader))?;
    Ok(feed)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn invalid_snapshot_preserves_last_success_and_recycled_pids_do_not_reselect() {
        let first = Sample::default().next(parse("  5  8.4 256 Demo Helper\n7 12 888 Test"));
        assert_eq!(first.data[&5].name, "Demo Helper");
        for invalid in ["", "x 2 3 Test", "7 NaN 888 Test", "7 1 1 a\n7 2 3 b"] {
            let failed = first.next(parse(invalid));
            assert!(failed.error.is_some() && Arc::ptr_eq(&failed.data, &first.data));
        }
        let gone = first.next(parse("7 14 909 Test"));
        let back = gone.next(parse("5 3 34 Demo Helper\n7 1 5 Changed"));
        assert_eq!(first.data[&7].since, gone.data[&7].since);
        assert_ne!(first.data[&5].since, back.data[&5].since);
        assert_ne!(gone.data[&7].since, back.data[&7].since);
    }

    #[test]
    fn close_during_collection_discards_result() {
        let (tx, rx) = mpsc::channel();
        let latest = Store::default();
        let mut owner = Some(tx);
        poll(rx, latest.clone(), |tick| {
            drop(owner.take().unwrap());
            Ok(demo(tick))
        });
        assert!(owner.is_none());
        assert_eq!(latest.snapshot().tick, 0);
    }
}
