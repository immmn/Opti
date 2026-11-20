//! Підставний стан тесту швидкості для знімків (`OPTI_SCREENSHOT_NET`, див. `netpage::Sample`).

use crate::speedtest;
use opti_core::net::speedtest as stats;
use serde::Deserialize;

#[derive(Deserialize)]
pub struct SampleTest {
    /// "idle", "confirm", "running" або "done".
    state: String,
    #[serde(default)]
    pub metered: bool,
    #[serde(default)]
    down_mbps: f64,
    #[serde(default)]
    up_mbps: f64,
    /// Пінг (медіана, p95, втрати %) у спокої, під завантаженням і під віддачею.
    #[serde(default)]
    idle: Option<(u32, u32, u32)>,
    #[serde(default)]
    down: Option<(u32, u32, u32)>,
    #[serde(default)]
    up: Option<(u32, u32, u32)>,
    #[serde(default)]
    traffic: u64,
}

impl SampleTest {
    pub fn state(&self) -> speedtest::State {
        let ping = |v: Option<(u32, u32, u32)>| v.map(|(median, p95, loss)| stats::PingStats { median, p95, loss });
        match self.state.as_str() {
            "confirm" => speedtest::State::Confirm,
            "running" => speedtest::State::Running {
                phase: stats::Phase::Down,
                elapsed_ms: 4000,
                mbps: self.down_mbps,
                ping: self.down.map(|d| d.0),
            },
            "done" => {
                let (idle, down, up) = (ping(self.idle), ping(self.down), ping(self.up));
                let loaded = [down, up].into_iter().flatten().map(|s| s.median).max();
                let rise = idle.zip(loaded).map(|(i, l)| l.saturating_sub(i.median));
                speedtest::State::Done(stats::Report {
                    down_mbps: self.down_mbps,
                    up_mbps: self.up_mbps,
                    idle,
                    down,
                    up,
                    rise,
                    grade: rise.map(stats::grade),
                    traffic: self.traffic,
                })
            }
            _ => speedtest::State::Idle,
        }
    }
}
