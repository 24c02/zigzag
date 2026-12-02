//! Bluetooth LE client for the Brother PP1 ("Skitch").
//!
//! The machine must be paired with the computer first: long-press the
//! Bluetooth button on the machine until it beeps, then connect. (It's a
//! Bluetooth LE device: on a Mac it never shows in the Bluetooth settings,
//! and pairs when an app connects.) An unpaired machine accepts the
//! connection but returns empty replies.
//!
//! Upload sequence (same as Artspira, per Respira): delete the current pattern,
//! announce size + checksum, stream 500-byte chunks without waiting for replies,
//! send the layout (position/frame), then a random 16-byte pattern UUID.

use super::protocol::{self, Layout, MachineInfo, Progress, Status, cmd};
use crate::formats::pen::PenData;
use anyhow::{Context, Result, anyhow, bail};
use btleplug::api::{
    Central, Characteristic, Manager as _, Peripheral as _, ScanFilter, WriteType,
};
use btleplug::platform::{Manager, Peripheral};
use super::session::NoAnswer;
use std::future::Future;
use std::time::Duration;
use tokio::time::{Instant, sleep, timeout, timeout_at};
use uuid::Uuid;

/// How long connecting can take besides looking for the machine: starting
/// Bluetooth (a person may have to allow it), connecting and its first
/// reply. The system itself never gives up on a connection (on a Mac).
const CONNECT_FOR: Duration = Duration::from_secs(28);

/// How long the machine has to answer once it's connected. (It answers in
/// well under a second.)
const REPLY_FOR: Duration = Duration::from_secs(10);

/// How long letting go of it can take.
const CLOSE_FOR: Duration = Duration::from_secs(3);

/// What `f` comes to, or [`NoAnswer`] (to `what`) once it's `until`.
async fn by<T, E: Into<anyhow::Error>>(
    until: Instant,
    what: &'static str,
    f: impl Future<Output = Result<T, E>>,
) -> Result<T> {
    match timeout_at(until, f).await {
        Ok(r) => r.map_err(Into::into).context(what),
        Err(_) => Err(anyhow::Error::new(NoAnswer).context(what)),
    }
}

pub struct Skitch {
    periph: Peripheral,
    write: Characteristic,
    read: Characteristic,
}

const NOT_PAIRED: &str = "The machine didn't answer. It's probably not paired: hold the Bluetooth \
button on the Skitch until it beeps, then try again straight away.";

impl Skitch {
    /// Scan for a Skitch and connect. `name` filters by advertised name (substring).
    pub async fn connect(scan_for: Duration, name: Option<&str>) -> Result<Skitch> {
        let skitch = Self::connect_unchecked(scan_for, name).await?;
        // Validate: an unpaired machine replies with nothing. (It has as
        // long to as it always does, however long connecting took.)
        let until = Instant::now() + REPLY_FOR;
        if let Err(e) = by(until, "waiting for the Skitch", skitch.state()).await {
            let _ = timeout(CLOSE_FOR, skitch.disconnect()).await;
            return Err(e.context(NOT_PAIRED));
        }
        Ok(skitch)
    }

    /// [`Skitch::connect`] without checking it answers (a [`Session`] does).
    ///
    /// [`Session`]: super::session::Session
    pub async fn connect_unchecked(scan_for: Duration, name: Option<&str>) -> Result<Skitch> {
        let until = Instant::now() + scan_for + CONNECT_FOR;
        Self::connect_by(until, scan_for, name).await
    }

    /// [`Skitch::connect_unchecked`], done or given up on by `until`.
    async fn connect_by(until: Instant, scan_for: Duration, name: Option<&str>) -> Result<Skitch> {
        let service = Uuid::parse_str(protocol::SERVICE_UUID)?;
        let manager = by(until, "starting Bluetooth", Manager::new()).await?;
        let adapter = by(until, "starting Bluetooth", manager.adapters())
            .await?
            .into_iter()
            .next()
            .ok_or_else(|| anyhow!("no Bluetooth adapter found"))?;
        let filter = ScanFilter {
            services: vec![service],
        };
        by(until, "looking for the Skitch", adapter.start_scan(filter)).await?;

        let deadline = (Instant::now() + scan_for).min(until);
        let found: Result<Peripheral> = async {
            loop {
                let mut found = None;
                let peripherals =
                    by(until, "looking for the Skitch", adapter.peripherals()).await?;
                for p in peripherals {
                    let Some(props) =
                        by(until, "looking for the Skitch", p.properties()).await?
                    else {
                        continue;
                    };
                    let has_service = props.services.contains(&service);
                    let name_ok = match (name, &props.local_name) {
                        (Some(want), Some(n)) => n.to_lowercase().contains(&want.to_lowercase()),
                        (Some(_), None) => false,
                        (None, _) => true,
                    };
                    if has_service && name_ok {
                        found = Some(p);
                        break;
                    }
                }
                if let Some(p) = found {
                    return Ok(p);
                }
                if Instant::now() >= deadline {
                    return Err(anyhow::Error::new(super::session::NotFound).context(
                        "no Skitch found. Is it on, in range, and not connected to the Artspira app?",
                    ));
                }
                sleep(Duration::from_millis(300)).await;
            }
        }
        .await;
        let _ = timeout(CLOSE_FOR, adapter.stop_scan()).await;
        let periph = found?;

        let r = Self::open(until, &periph).await;
        if r.is_err() {
            // (Let go of it: the system would go on trying, and the
            // machine talks to one app at a time.)
            let _ = timeout(CLOSE_FOR, periph.disconnect()).await;
        }
        r
    }

    /// Connect to the machine that was found.
    async fn open(until: Instant, periph: &Peripheral) -> Result<Skitch> {
        by(until, "connecting to the Skitch", periph.connect()).await?;
        by(until, "asking the Skitch what it does", periph.discover_services()).await?;
        let find = |id: &str| -> Result<Characteristic> {
            let id = Uuid::parse_str(id)?;
            periph
                .characteristics()
                .into_iter()
                .find(|c| c.uuid == id)
                .ok_or_else(|| anyhow!("characteristic {id} missing; is this a Brother PP1?"))
        };
        Ok(Skitch {
            write: find(protocol::WRITE_CHAR_UUID)?,
            read: find(protocol::READ_CHAR_UUID)?,
            periph: periph.clone(),
        })
    }

    /// The raw reply to a command (empty from an unpaired machine).
    async fn raw(&self, command: u16, payload: &[u8]) -> Result<Vec<u8>> {
        self.periph
            .write(
                &self.write,
                &protocol::frame(command, payload),
                WriteType::WithResponse,
            )
            .await?;
        sleep(Duration::from_millis(50)).await;
        Ok(self.periph.read(&self.read).await?)
    }

    /// Read the reply characteristic again, without writing.
    async fn reread(&self) -> Result<Vec<u8>> {
        Ok(self.periph.read(&self.read).await?)
    }

    pub async fn disconnect(&self) -> Result<()> {
        self.periph.disconnect().await?;
        Ok(())
    }

    /// Send a command and read its reply.
    pub async fn request(&self, command: u16, payload: &[u8]) -> Result<Vec<u8>> {
        self.periph
            .write(
                &self.write,
                &protocol::frame(command, payload),
                WriteType::WithResponse,
            )
            .await?;
        sleep(Duration::from_millis(50)).await;
        let resp = self.periph.read(&self.read).await?;
        if resp.len() < 3 {
            bail!(NOT_PAIRED);
        }
        Ok(resp)
    }

    /// A command whose reply we don't need: a short one is fine (the
    /// delete and the layout can answer with less than a status byte), as
    /// in [`super::session::Session`].
    async fn tell(&self, command: u16, payload: &[u8]) -> Result<()> {
        self.raw(command, payload).await?;
        Ok(())
    }

    async fn send(&self, command: u16, payload: &[u8]) -> Result<()> {
        self.periph
            .write(
                &self.write,
                &protocol::frame(command, payload),
                WriteType::WithResponse,
            )
            .await?;
        sleep(Duration::from_millis(10)).await;
        Ok(())
    }

    pub async fn info(&self) -> Result<MachineInfo> {
        let r = self.request(cmd::MACHINE_INFO, &[]).await?;
        protocol::parse_machine_info(&r)
            .ok_or_else(|| anyhow!("short MACHINE_INFO reply ({} bytes)", r.len()))
    }

    /// Current status and error code.
    pub async fn state(&self) -> Result<(Status, u8)> {
        let r = self.request(cmd::MACHINE_STATE, &[]).await?;
        Ok((
            Status::from_byte(r[2]),
            r.get(4).copied().unwrap_or(protocol::NO_ERROR),
        ))
    }

    pub async fn progress(&self) -> Result<Progress> {
        let r = self.request(cmd::PATTERN_SEWING_INFO, &[]).await?;
        protocol::parse_progress(&r).ok_or_else(|| anyhow!("short progress reply"))
    }

    /// Upload a pattern, centered in the hoop. Returns the pattern UUID.
    pub async fn upload(
        &self,
        pen: &PenData,
        mut on_progress: impl FnMut(f32),
    ) -> Result<[u8; 16]> {
        self.tell(cmd::EMB_SEWING_DATA_DELETE, &[]).await?;
        let r = self
            .request(cmd::SEND_DATA_INFO, &protocol::data_info(&pen.bytes))
            .await?;
        if r[2] != 0 {
            bail!(
                "machine rejected the pattern size/checksum (status 0x{:02x})",
                r[2]
            );
        }
        let chunks = protocol::data_chunks(&pen.bytes);
        let total = chunks.len();
        for (i, chunk) in chunks.iter().enumerate() {
            self.send(cmd::SEND_DATA, chunk).await?;
            on_progress((i + 1) as f32 / total as f32);
        }
        sleep(Duration::from_millis(500)).await;

        let layout = Layout::centered(pen.bounds);
        self.tell(cmd::LAYOUT_SEND, &layout.payload()).await?;

        let uuid = *Uuid::new_v4().as_bytes();
        let r = self.request(cmd::EMB_UUID_SEND, &uuid).await?;
        if r[2] != 0 {
            bail!("machine rejected the pattern (status 0x{:02x})", r[2]);
        }
        Ok(uuid)
    }

    /// Trace the design outline with the hoop so you can check placement.
    pub async fn mask_trace(&self) -> Result<()> {
        self.tell(cmd::MACHINE_SETTING_INFO, &[]).await?;
        self.tell(cmd::MASK_TRACE, &[0x00]).await
    }

    /// The machine's settings reply (after its command id).
    pub async fn settings(&self) -> Result<Vec<u8>> {
        let r = self.request(cmd::MACHINE_SETTING_INFO, &[]).await?;
        Ok(r[2..].to_vec())
    }

    pub async fn start_sewing(&self) -> Result<()> {
        self.tell(cmd::START_SEWING, &[]).await
    }
}

/// A Skitch over Bluetooth as a blocking [`Transport`], for a worker thread.
pub struct BleLink {
    rt: tokio::runtime::Runtime,
    skitch: Skitch,
    /// When connecting has to be done by, until its first reply.
    opening: Option<Instant>,
    /// It didn't answer in time: it's as good as gone. (What it says next
    /// could be the answer to something before.)
    silent: bool,
}

impl BleLink {
    /// Scan for a Skitch (up to `scan_for`) and connect to it.
    pub fn connect(scan_for: Duration) -> Result<BleLink> {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .context("starting Bluetooth")?;
        let until = Instant::now() + scan_for + CONNECT_FOR;
        let skitch = rt.block_on(Skitch::connect_by(until, scan_for, None))?;
        Ok(BleLink {
            rt,
            skitch,
            // (Its first reply has as long as any, however much of the
            // time connecting took: connected with a moment to spare, it
            // would be given up on at once.)
            opening: Some(until.max(Instant::now() + REPLY_FOR)),
            silent: false,
        })
    }
}

/// Wait for `f`, a reply of the machine's, as long as it has (see
/// `BleLink`'s fields).
fn reply<T>(
    rt: &tokio::runtime::Runtime,
    opening: &mut Option<Instant>,
    silent: &mut bool,
    f: impl Future<Output = Result<T>>,
) -> Result<T> {
    const WHAT: &str = "waiting for the Skitch";
    if *silent {
        return Err(anyhow::Error::new(NoAnswer).context(WHAT));
    }
    let until = opening.unwrap_or_else(|| Instant::now() + REPLY_FOR);
    let r = rt.block_on(by(until, WHAT, f));
    match &r {
        Ok(_) => *opening = None,
        Err(e) => *silent = e.downcast_ref::<NoAnswer>().is_some(),
    }
    r
}

impl super::session::Transport for BleLink {
    fn request(&mut self, command: u16, payload: &[u8]) -> Result<Vec<u8>> {
        let f = self.skitch.raw(command, payload);
        reply(&self.rt, &mut self.opening, &mut self.silent, f)
    }

    fn send(&mut self, command: u16, payload: &[u8]) -> Result<()> {
        let f = self.skitch.send(command, payload);
        reply(&self.rt, &mut self.opening, &mut self.silent, f)
    }

    fn read(&mut self) -> Result<Vec<u8>> {
        let f = self.skitch.reread();
        reply(&self.rt, &mut self.opening, &mut self.silent, f)
    }

    fn connected(&mut self) -> bool {
        let f = self.skitch.periph.is_connected();
        !self.silent && self.rt.block_on(async { matches!(timeout(CLOSE_FOR, f).await, Ok(Ok(true))) })
    }

    fn close(&mut self) {
        let f = self.skitch.disconnect();
        let _ = self.rt.block_on(async { timeout(CLOSE_FOR, f).await });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A machine (or the system's Bluetooth) that never answers is given
    /// up on, and from then on isn't waited for again.
    #[test]
    fn what_never_answers_is_given_up_on() {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        let never = || std::future::pending::<Result<u8>>();
        let soon = || Some(Instant::now() + Duration::from_millis(50));
        let (mut opening, mut silent) = (soon(), false);
        // It answers: connected, and each reply has its own time.
        let r = reply(&rt, &mut opening, &mut silent, async { Ok(7) });
        assert_eq!((r.unwrap(), opening, silent), (7, None, false));
        // An error of its own isn't silence.
        let r = reply(&rt, &mut opening, &mut silent, async { Err::<u8, _>(anyhow!("no")) });
        assert!(r.unwrap_err().downcast_ref::<NoAnswer>().is_none() && !silent);
        // Nothing, by the time connecting has.
        let mut opening = soon();
        let started = std::time::Instant::now();
        let e = reply(&rt, &mut opening, &mut silent, never()).unwrap_err();
        assert!(e.downcast_ref::<NoAnswer>().is_some() && silent, "{e:#}");
        // (Not waited for, whatever the time it'd have now.)
        let mut opening = None;
        assert!(reply(&rt, &mut opening, &mut silent, never()).is_err());
        assert!(started.elapsed() < Duration::from_secs(5), "{:?}", started.elapsed());
    }
}
