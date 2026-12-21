//! Model-scoped NeoBuds Plus driver (EDF200165), based on captured requests and replies.
//! No I/O here: the Android shell owns the RFCOMM socket.

use std::any::Any;
use serde_json::{json, Value};
use crate::driver::{Brand, BudsDriver, Effect};
use crate::model::{Common, Level};
use super::wire::{self, Direction, Frame, StreamDecoder};

const BATTERY: u8 = 0xf2;
const GET_NOISE: u8 = 0xcc;
const SET_NOISE: u8 = 0xc1;
const SLOT: u8 = 0x1f;
const POLL_MS: u64 = 10_000;
const READ_GAP_MS: u64 = 100;
const WRITE_TIMEOUT_MS: u64 = 3_000;
const INIT_TIMEOUT_MS: u64 = 8_000;

// These are QuickBuds' existing UI keys, plus a separate Wind Reduction mode.
// In particular, Wind is not an independent switch on this model.
const MODES: [(&str, u8); 6] = [
    ("ANC-Deep", 1), ("ANC-Medium", 2), ("ANC-Light", 3),
    ("Transparency", 4), ("WindReduction", 5), ("Off", 6),
];

pub fn matches_name(name: &str) -> bool {
    let name = name.trim();
    name.eq_ignore_ascii_case("EDIFIER NeoBuds Plus") || name.eq_ignore_ascii_case("NeoBuds Plus")
}

fn mode_name(value: u8) -> Option<&'static str> {
    MODES.iter().find(|(_, n)| *n == value).map(|(s, _)| *s)
}

fn request(command: u8, payload: &[u8]) -> Effect {
    let bytes = wire::encode(&Frame { direction: Direction::Request, command, payload: payload.to_vec() })
        .expect("fixed short Edifier request");
    Effect::Send(bytes)
}

#[derive(Default)]
pub struct Driver {
    stream: StreamDecoder,
    state: Common,
    linked: bool,
    pending_until: Option<u64>,
    poll_at: Option<u64>,
    read_noise_at: Option<u64>,
    init_until: Option<u64>,
}

impl Driver {
    pub fn new() -> Self { Self::default() }

    fn accept(&mut self, frame: Frame) -> bool {
        if frame.direction != Direction::Response { return false; }
        match frame.command {
            BATTERY if frame.payload.len() == 6 && frame.payload[0] == 3 => {
                // Independent L/R percent values match the capture and app display.
                // Zero, out-of-range, case, and charging semantics remain unverified.
                let level = |n: u8| (1..=100).contains(&n).then_some(Level { value: n, max: 100, charging: false });
                self.state.battery = [level(frame.payload[1]), level(frame.payload[2]), None];
                true
            }
            GET_NOISE | SET_NOISE if frame.payload.len() >= 2 && frame.payload[0] == SLOT => {
                let value = frame.payload[1];
                if frame.payload.len() != 2 && !(value == 4 && frame.payload.len() == 3) { return false; }
                let Some(mode) = mode_name(value) else { return false; };
                self.state.noise = Some(mode.into());
                if self.state.noise_pending.as_deref() == Some(mode) {
                    self.state.noise_pending = None;
                    self.pending_until = None;
                }
                true
            }
            _ => false,
        }
    }
}

impl BudsDriver for Driver {
    fn brand(&self) -> Brand { Brand::Edifier }

    fn connected(&mut self, now: u64, name: String) -> Vec<Effect> {
        *self = Self::new();
        self.state.name = name;
        // The service UUID is shared by other Edifier models. Never send these
        // commands to an unidentified or different model.
        if !matches_name(&self.state.name) { return vec![Effect::State, Effect::Silent]; }
        self.linked = true;
        self.state.model_id = Some("EDF200165".into());
        self.state.noise_modes = MODES.iter().map(|(s, _)| (*s).into()).collect();
        self.init_until = Some(now + INIT_TIMEOUT_MS);
        self.poll_at = Some(now + POLL_MS);
        self.read_noise_at = Some(now + READ_GAP_MS);
        vec![Effect::State, request(BATTERY, &[])]
    }

    fn on_bytes(&mut self, _now: u64, _unix: u32, data: &[u8]) -> Vec<Effect> {
        if !self.linked { return Vec::new(); }
        let mut accepted = false;
        for frame in self.stream.push(data) {
            accepted |= self.accept(frame);
        }
        let mut out = Vec::new();
        if self.state.noise.is_some() && !self.state.connected {
            self.state.connected = true;
            self.state.features.insert("anc");
            self.init_until = None;
            out.push(Effect::Ready);
        }
        if accepted { out.push(Effect::State); }
        out
    }

    fn command(&mut self, now: u64, cmd: &Value) -> Option<Vec<Effect>> {
        if cmd["c"].as_str()? != "anc" { return None; }
        let key = cmd["mode"].as_str()?;
        let (_, value) = MODES.iter().find(|(s, _)| *s == key)?;
        if !self.linked || !self.state.connected || self.pending_until.is_some() {
            return Some(Vec::new());
        }
        if self.state.noise.as_deref() == Some(key) { return Some(Vec::new()); }
        self.state.noise_pending = Some(key.into());
        self.pending_until = Some(now + WRITE_TIMEOUT_MS);
        Some(vec![Effect::State, request(SET_NOISE, &[SLOT, *value])])
    }

    fn tick(&mut self, now: u64) -> Vec<Effect> {
        if !self.linked { return Vec::new(); }
        let mut out = Vec::new();
        if self.init_until.is_some_and(|t| now >= t) {
            self.init_until = None;
            self.linked = false;
            self.poll_at = None;
            self.read_noise_at = None;
            return vec![Effect::Silent];
        }
        if self.pending_until.is_some_and(|t| now >= t) {
            // Clear optimistic display and query actual mode, never repeat a write blindly.
            self.state.noise_pending = None;
            self.pending_until = None;
            out.push(Effect::State);
            self.read_noise_at = Some(now);
        }
        if self.read_noise_at.is_some_and(|t| now >= t) {
            self.read_noise_at = None;
            out.push(request(GET_NOISE, &[]));
        }
        if self.poll_at.is_some_and(|t| now >= t) {
            self.poll_at = Some(now + POLL_MS);
            self.read_noise_at = Some(now + READ_GAP_MS);
            out.push(request(BATTERY, &[]));
        }
        out
    }

    fn disconnected(&mut self, _now: u64) -> Vec<Effect> {
        *self = Self::new();
        vec![Effect::State]
    }

    fn next_wake(&self) -> Option<u64> {
        [self.pending_until, self.poll_at, self.read_noise_at, self.init_until].into_iter().flatten().min()
    }

    fn common(&self) -> Common { self.state.clone() }

    fn app_state(&self) -> Value {
        let c = self.common();
        json!({
            "brand": "edifier",
            "status": if c.connected { 2 } else { 0 },
            "battery": c.battery.map(|b| b.map_or(-1, |l| i32::from(l.value))),
            "charging": [false, false, false],
            "anc": c.noise,
            "ancPending": c.noise_pending,
            "noiseModes": c.noise_modes,
            "lowLatency": c.low_latency,
            "features": c.features,
            "model": c.model_id,
        })
    }

    fn as_any_mut(&mut self) -> &mut dyn Any { self }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::driver::unhex;

    fn sends(effects: Vec<Effect>) -> Vec<Vec<u8>> {
        effects.into_iter().filter_map(|e| if let Effect::Send(v) = e { Some(v) } else { None }).collect()
    }

    #[test]
    fn model_guard_and_init() {
        let mut d = Driver::new();
        assert!(sends(d.connected(0, "EDIFIER Other".into())).is_empty());
        assert_eq!(sends(d.connected(0, "EDIFIER NeoBuds Plus".into())), vec![unhex("aa ec f2 00 00 88")]);
        assert_eq!(sends(d.tick(100)), vec![unhex("aa ec cc 00 00 62")]);
        assert!(sends(d.command(100, &json!({"c":"anc","mode":"Off"})).unwrap()).is_empty());
        let ready = d.on_bytes(200, 0, &unhex("bb ec cc 00 02 ba a3 d2"));
        assert!(ready.iter().any(|e| matches!(e, Effect::Ready)));
        assert_eq!(d.common().noise.as_deref(), Some("Off"));
    }

    #[test]
    fn captured_battery_response_updates_separate_buds() {
        let mut d = Driver::new();
        d.connected(0, "NeoBuds Plus".into());
        let bytes = unhex("bb ec f2 00 06 a6 c1 c7 a5 a6 b4 cc");
        d.on_bytes(20, 0, &bytes[..5]);
        assert_eq!(d.common().battery, [None, None, None]);
        d.on_bytes(21, 0, &bytes[5..]);
        assert_eq!(d.app_state()["battery"], json!([100, 98, -1]));
        let bad = unhex("bb ec f2 00 06 a6 c1 fa a5 a6 b4 00");
        d.on_bytes(22, 0, &bad);
        assert_eq!(d.app_state()["battery"], json!([100, 98, -1]));
    }

    #[test]
    fn all_six_captured_settings_and_reads() {
        let mut d = Driver::new();
        d.connected(0, "NeoBuds Plus".into());
        d.on_bytes(1, 0, &unhex("bb ec cc 00 02 ba a3 d2"));
        let fixtures = [
            ("ANC-Deep", "aa ec c1 00 02 ba a4 b7", "bb ec cc 00 02 ba a4 d3", "bb ec c1 00 02 ba a4 c8"),
            ("ANC-Medium", "aa ec c1 00 02 ba a7 ba", "bb ec cc 00 02 ba a7 d6", "bb ec c1 00 02 ba a7 cb"),
            ("ANC-Light", "aa ec c1 00 02 ba a6 b9", "bb ec cc 00 02 ba a6 d5", "bb ec c1 00 02 ba a6 ca"),
            ("Transparency", "aa ec c1 00 02 ba a1 b4", "bb ec cc 00 03 ba a1 a3 74", "bb ec c1 00 03 ba a1 a3 69"),
            ("WindReduction", "aa ec c1 00 02 ba a0 b3", "bb ec cc 00 02 ba a0 cf", "bb ec c1 00 02 ba a0 c4"),
            ("Off", "aa ec c1 00 02 ba a3 b6", "bb ec cc 00 02 ba a3 d2", "bb ec c1 00 02 ba a3 c7"),
        ];
        for (key, tx, readback, ack) in fixtures {
            assert_eq!(sends(d.command(10, &json!({"c":"anc","mode":key})).unwrap()), vec![unhex(tx)]);
            assert_eq!(d.common().noise_pending.as_deref(), Some(key));
            d.on_bytes(11, 0, &unhex(readback));
            d.on_bytes(12, 0, &unhex(ack));
            assert_eq!(d.common().noise.as_deref(), Some(key));
            assert!(d.common().noise_pending.is_none());
        }
    }

    #[test]
    fn unanswered_write_reverts_and_reads_without_resending() {
        let mut d = Driver::new();
        d.connected(0, "NeoBuds Plus".into());
        d.tick(100);
        d.on_bytes(200, 0, &unhex("bb ec cc 00 02 ba a3 d2"));
        d.command(201, &json!({"c":"anc","mode":"ANC-Deep"}));
        assert_eq!(sends(d.tick(3201)), vec![unhex("aa ec cc 00 00 62")]);
        assert_eq!(d.common().noise.as_deref(), Some("Off"));
        assert!(d.common().noise_pending.is_none());
        d.disconnected(3300);
        assert!(d.next_wake().is_none());
    }
}
