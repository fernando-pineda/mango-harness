use serde::{Deserialize, Serialize};

use crate::chat::{Attachment, ChiefActivity};
use crate::settings::Project;
use crate::{AgentId, GroupId, MessageId, ProjectId, UnixMs};

pub fn find_project<'a>(projects: &'a [Project], folder: &str) -> Option<&'a Project> {
    let wanted = folder.trim().trim_start_matches('#').trim_end_matches('/');
    let same = |name: &str| name.eq_ignore_ascii_case(wanted);
    let directory = |project: &Project| {
        let path = project.path.trim_end_matches('/');
        path.rsplit('/').next().is_some_and(same)
    };
    projects
        .iter()
        .find(|project| same(&project.id))
        .or_else(|| projects.iter().find(|project| directory(project)))
        .or_else(|| projects.iter().find(|project| same(&project.name)))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Planning,
    Running,
    Gate,
    Done,
    Failed,
}

pub const AGENT_SHAPES: [&str; 13] = [
    "tito", "brisa", "nori", "milo", "sora", "paco", "kira", "beto", "luma", "nico", "duna",
    "rolo", "vera",
];

pub const FOLD_SHAPES: [&str; 9] = [
    "slender", "pocket", "petal", "flower", "star", "heart", "cloud", "diamond", "shield",
];

// Exact BoardUI paper palette matching desktop and iOS avatar renderers.
pub const FOLD_PALETTE: [&str; 9] = [
    "#8fb3f5", // blue
    "#a3e0df", // teal
    "#b494f0", // violet
    "#f094d0", // pink
    "#f29191", // red
    "#f8c48d", // orange
    "#91dcf2", // cyan
    "#d4ed95", // lime
    "#a2e2bc", // green
];

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentAvatar {
    pub shape: String,
    pub color: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expression: Option<String>,
}

impl AgentAvatar {
    pub fn canonical_fold_shape(shape: &str) -> Option<&'static str> {
        match shape.trim().to_ascii_lowercase().as_str() {
            "slender" | "bean" => Some("slender"),
            "pocket" | "squircle" => Some("pocket"),
            "petal" | "pebble" => Some("petal"),
            "flower" => Some("flower"),
            "star" => Some("star"),
            "heart" => Some("heart"),
            "cloud" => Some("cloud"),
            "diamond" | "diamante" => Some("diamond"),
            "shield" | "escudo" => Some("shield"),
            _ => None,
        }
    }

    pub fn normalize_color(raw: &str) -> Option<String> {
        let trimmed = raw.trim();
        let bytes = trimmed.as_bytes();
        if bytes.len() == 7 && bytes[0] == b'#' && bytes[1..].iter().all(u8::is_ascii_hexdigit) {
            return Some(trimmed.to_ascii_lowercase());
        }
        let hex = match trimmed.to_ascii_lowercase().as_str() {
            "azul" | "blue" => FOLD_PALETTE[0],
            "menta" | "teal" => FOLD_PALETTE[1],
            "lavanda" | "violet" => FOLD_PALETTE[2],
            "rosa" | "pink" => FOLD_PALETTE[3],
            "coral" | "red" => FOLD_PALETTE[4],
            "durazno" | "orange" => FOLD_PALETTE[5],
            "celeste" | "cyan" => FOLD_PALETTE[6],
            "lima" | "lime" => FOLD_PALETTE[7],
            "salvia" | "green" => FOLD_PALETTE[8],
            _ => return None,
        };
        Some(hex.to_owned())
    }

    pub fn normalize_expression(raw: &str) -> Option<&'static str> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "neutral" => Some("neutral"),
            "happy" | "feliz" => Some("happy"),
            "angry" | "enojado" => Some("angry"),
            "thinking" | "dudoso" => Some("thinking"),
            "shook" | "sorprendido" => Some("shook"),
            "curious" | "curioso" => Some("curious"),
            "wink" | "guino" => Some("wink"),
            "sleepy" => Some("sleepy"),
            "sad" | "triste" => Some("sad"),
            "worried" | "preocupado" => Some("worried"),
            "skeptical" | "esceptico" | "sospecha" => Some("skeptical"),
            "focused" | "serio" => Some("focused"),
            "excited" => Some("excited"),
            "calm" | "calma" => Some("calm"),
            "shy" | "inclinado" => Some("shy"),
            "confused" | "confundido" => Some("confused"),
            _ => None,
        }
    }

    pub fn is_known_shape(shape: &str) -> bool {
        AGENT_SHAPES.contains(&shape) || FOLD_SHAPES.contains(&shape)
    }

    pub fn fold_avatar(&self) -> Option<crate::settings::Avatar> {
        let shape = Self::canonical_fold_shape(&self.shape)?;
        let expression = self
            .expression
            .as_deref()
            .map(str::trim)
            .filter(|e| !e.is_empty())
            .unwrap_or("neutral")
            .to_owned();
        Some(crate::settings::Avatar {
            expression,
            shape: shape.to_owned(),
            color: self.color.clone(),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LineKind {
    Context,
    Add,
    Del,
    Hunk,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffLine {
    pub kind: LineKind,
    pub old_no: Option<u32>,
    pub new_no: Option<u32>,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileDiff {
    pub path: String,
    pub additions: u32,
    pub deletions: u32,
    pub lines: Vec<DiffLine>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullRequest {
    pub number: u32,
    pub title: String,
    pub url: String,
    pub branch: String,
    pub base: String,
    pub additions: u32,
    pub deletions: u32,
    pub checks_passed: u32,
    pub checks_total: u32,
    pub mergeable: Option<bool>,
    pub updated_at: UnixMs,
    pub files: Vec<FileDiff>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub diff_omitted: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shot {
    pub label: String,
    pub caption: String,
    pub path: String,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VisualEvidence {
    pub title: String,
    pub summary: String,
    pub before: Option<Shot>,
    pub after: Shot,
    pub notes: Vec<String>,
    pub pr: Option<PullRequest>,
    #[serde(default)]
    pub files_changed: u32,
    #[serde(default)]
    pub checks_passed: u32,
    #[serde(default)]
    pub checks_total: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShotFile {
    pub file: String,
    pub label: String,
    pub caption: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GateFact {
    pub text: String,
    #[serde(default)]
    pub warn: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Gate {
    #[serde(default)]
    pub id: String,
    pub title: String,
    pub summary: String,
    #[serde(default)]
    pub facts: Vec<GateFact>,
    pub files: Vec<FileDiff>,
    pub requested_at: UnixMs,
    #[serde(default, skip_serializing_if = "is_false")]
    pub diff_omitted: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Inspector {
    Pr(PullRequest),
    Visual(Box<VisualEvidence>),
    Gate(Gate),
    Task { note: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentMessageSender {
    Owner,
    Chief,
    Agent,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemorySource {
    #[default]
    Bot,
    Owner,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BotMemory {
    pub id: String,
    pub text: String,
    pub source: MemorySource,
    #[serde(default)]
    pub category: crate::learning::Category,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_agent: Option<String>,
    pub created_at: UnixMs,
    pub updated_at: UnixMs,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BotWikiEntry {
    pub id: String,
    pub title: String,
    pub content: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_by: Option<String>,
    pub created_at: UnixMs,
    pub updated_at: UnixMs,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BotConfig {
    pub role: String,
    pub soul: String,
    pub instructions: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub rules: String,
    pub expression: String,
    pub notifications: bool,
    pub paused: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub pinned: bool,
    #[serde(default = "default_true")]
    pub self_learning: bool,
    #[serde(default = "default_true")]
    pub override_local_setup: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub memories: Vec<BotMemory>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub wiki: Vec<BotWikiEntry>,
}

impl Default for BotConfig {
    fn default() -> Self {
        Self {
            role: String::new(),
            soul: String::new(),
            instructions: String::new(),
            rules: String::new(),
            expression: "neutral".to_owned(),
            notifications: true,
            paused: false,
            pinned: false,
            self_learning: true,
            override_local_setup: true,
            memories: Vec::new(),
            wiki: Vec::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunStatus {
    #[default]
    Running,
    Done,
    Failed,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScheduledRunNotice {
    pub task_id: String,
    pub task_name: String,
    pub run_id: String,
    pub at: UnixMs,
    pub status: RunStatus,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AgentCompletionNotice {
    pub agent_id: AgentId,
    pub agent_name: String,
    pub folder: ProjectId,
    pub task: String,
    pub status: RunStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pr_number: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pr_url: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub summary: String,
    pub at: UnixMs,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SchedulePreset {
    #[default]
    Daily,
    Weekdays,
    Weekly,
    Monthly,
    Custom,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TaskSchedule {
    pub preset: SchedulePreset,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub days: Vec<u8>,
    pub hour: u8,
    pub minute: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interval_hours: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window_start_hour: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window_end_hour: Option<u8>,
    pub timezone: String,
}

impl Default for TaskSchedule {
    fn default() -> Self {
        Self {
            preset: SchedulePreset::Daily,
            days: vec![0, 1, 2, 3, 4],
            hour: 9,
            minute: 0,
            interval_hours: None,
            window_start_hour: None,
            window_end_hour: None,
            timezone: "America/Mexico_City".to_owned(),
        }
    }
}

impl TaskSchedule {
    pub fn resolve_timezone_offset_secs(timezone: &str) -> i32 {
        let tz = timezone.trim();
        match tz.to_ascii_lowercase().as_str() {
            "" | "cdmx" | "america/mexico_city" | "america/merida" | "cst" | "america/chicago" => {
                -6 * 3600
            }
            "utc" | "gmt" | "europe/london" => 0,
            "america/new_york" | "est" | "america/bogota" | "america/lima" => -5 * 3600,
            "america/los_angeles" | "pst" => -8 * 3600,
            "america/denver" | "mst" => -7 * 3600,
            "america/sao_paulo" | "america/argentina/buenos_aires" => -3 * 3600,
            "europe/madrid" | "europe/paris" | "europe/berlin" | "cet" => 3600,
            "asia/tokyo" => 9 * 3600,
            other => parse_utc_offset_secs(other).unwrap_or(-6 * 3600),
        }
    }

    pub fn days_in_month(year: i32, month: u32) -> u32 {
        match month {
            1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
            4 | 6 | 9 | 11 => 30,
            2 => {
                let leap = (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0);
                if leap { 29 } else { 28 }
            }
            _ => 30,
        }
    }

    pub fn normalized_monthly_days(&self) -> Vec<u8> {
        let mut days: Vec<u8> = self.days.iter().map(|&d| d.clamp(1, 31)).collect();
        days.sort_unstable();
        days.dedup();
        days
    }

    pub fn effective_monthly_days(&self, year: i32, month: u32, fallback_day: u32) -> Vec<u32> {
        let last = Self::days_in_month(year, month);
        let mut out: Vec<u32> = if self.days.is_empty() {
            vec![fallback_day.clamp(1, 31).min(last)]
        } else {
            self.days
                .iter()
                .map(|&d| u32::from(d).clamp(1, 31).min(last))
                .collect()
        };
        out.sort_unstable();
        out.dedup();
        out
    }

    pub fn local_day_number(at_ms: UnixMs, timezone: &str) -> i64 {
        let offset_ms = i64::from(Self::resolve_timezone_offset_secs(timezone)) * 1_000;
        at_ms.saturating_add(offset_ms).div_euclid(86_400_000)
    }

    /// Returns `(year, month, day, hour, minute, weekday)` where `month` is `1..=12`,
    /// `day` is `1..=31`, and `weekday` is `0=Mon..6=Sun`.
    pub fn local_parts(at_ms: UnixMs, timezone: &str) -> (i32, u32, u32, u8, u8, u8) {
        let offset_ms = i64::from(Self::resolve_timezone_offset_secs(timezone)) * 1_000;
        let local_ms = at_ms.saturating_add(offset_ms);
        let local_day = local_ms.div_euclid(86_400_000);
        let ms_of_day = local_ms.rem_euclid(86_400_000);
        let (year, month, day) = civil_from_days(local_day);
        let hour = (ms_of_day / 3_600_000) as u8;
        let minute = ((ms_of_day % 3_600_000) / 60_000) as u8;
        let weekday = (local_day + 3).rem_euclid(7) as u8;
        (year, month, day, hour, minute, weekday)
    }

    pub fn next_run_at(&self, after_ms: UnixMs) -> Option<UnixMs> {
        let offset_secs = Self::resolve_timezone_offset_secs(&self.timezone);
        let offset_ms = i64::from(offset_secs) * 1_000;
        let local_ms = after_ms.checked_add(offset_ms)?;
        let start_day = local_ms.div_euclid(86_400_000);
        let (start_year, start_month, start_dom) = civil_from_days(start_day);
        let hour = i64::from(self.hour.min(23));
        let minute = i64::from(self.minute.min(59));

        let ts_for_day = |day_num: i64, h: i64, m: i64| -> Option<UnixMs> {
            day_num
                .checked_mul(86_400_000)?
                .checked_add((h * 3_600 + m * 60) * 1_000)?
                .checked_sub(offset_ms)
        };

        if self.preset != SchedulePreset::Monthly
            && let Some(interval) = self.interval_hours.filter(|&h| h > 0)
        {
            let step = i64::from(interval.min(24));
            let start_h = i64::from(self.window_start_hour.unwrap_or(0).min(23));
            let end_h = i64::from(self.window_end_hour.unwrap_or(23).min(23));
            let allowed_days: Vec<u8> = if self.days.is_empty() {
                vec![0, 1, 2, 3, 4, 5, 6]
            } else {
                self.days.clone()
            };
            for day_offset in 0..=8 {
                let day_num = start_day + day_offset;
                let dow = (day_num + 3).rem_euclid(7) as u8;
                if !allowed_days.contains(&dow) {
                    continue;
                }
                let mut h = start_h;
                while h <= end_h {
                    if let Some(ts) = ts_for_day(day_num, h, minute)
                        && ts > after_ms
                    {
                        return Some(ts);
                    }
                    match h.checked_add(step) {
                        Some(next_h) if next_h <= 23 => h = next_h,
                        _ => break,
                    }
                }
            }
            return None;
        }

        match self.preset {
            SchedulePreset::Monthly => {
                let mut year = start_year;
                let mut month = start_month;
                for _ in 0..14 {
                    for dom in self.effective_monthly_days(year, month, start_dom) {
                        let day_num = days_from_civil(year, month, dom);
                        if let Some(ts) = ts_for_day(day_num, hour, minute)
                            && ts > after_ms
                        {
                            return Some(ts);
                        }
                    }
                    if month == 12 {
                        year += 1;
                        month = 1;
                    } else {
                        month += 1;
                    }
                }
                None
            }
            SchedulePreset::Daily
            | SchedulePreset::Weekdays
            | SchedulePreset::Weekly
            | SchedulePreset::Custom => {
                let allowed_days: Vec<u8> = match self.preset {
                    SchedulePreset::Daily => vec![0, 1, 2, 3, 4, 5, 6],
                    SchedulePreset::Weekdays => vec![0, 1, 2, 3, 4],
                    SchedulePreset::Weekly | SchedulePreset::Custom => {
                        if self.days.is_empty() {
                            vec![0]
                        } else {
                            self.days.clone()
                        }
                    }
                    SchedulePreset::Monthly => unreachable!(),
                };
                for day_offset in 0..=8 {
                    let day_num = start_day + day_offset;
                    let dow = (day_num + 3).rem_euclid(7) as u8;
                    if !allowed_days.contains(&dow) {
                        continue;
                    }
                    if let Some(ts) = ts_for_day(day_num, hour, minute)
                        && ts > after_ms
                    {
                        return Some(ts);
                    }
                }
                None
            }
        }
    }
}

fn parse_utc_offset_secs(raw: &str) -> Option<i32> {
    let stripped = raw
        .strip_prefix("utc")
        .or_else(|| raw.strip_prefix("gmt"))
        .unwrap_or(raw)
        .trim();
    if stripped.is_empty() {
        return Some(0);
    }
    let sign = if let Some(rest) = stripped.strip_prefix('+') {
        (1, rest)
    } else {
        let rest = stripped.strip_prefix('-')?;
        (-1, rest)
    };
    let (h, m) = match sign.1.split_once(':') {
        Some((hs, ms)) => (hs.parse::<i32>().ok()?, ms.parse::<i32>().ok()?),
        None => (sign.1.parse::<i32>().ok()?, 0),
    };
    if h < 0 || m < 0 || h > 14 || m >= 60 || (h == 14 && m > 0) {
        return None;
    }
    Some(sign.0 * (h * 3600 + m * 60))
}

fn days_from_civil(year: i32, month: u32, day: u32) -> i64 {
    let y = i64::from(year) - if month <= 2 { 1 } else { 0 };
    let era = y.div_euclid(400);
    let yoe = (y - era * 400) as u64;
    let m = u64::from(month);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + u64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe as i64 - 719_468
}

fn civil_from_days(z: i64) -> (i32, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = (y + if m <= 2 { 1 } else { 0 }) as i32;
    (year, m as u32, d as u32)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TaskTarget {
    Bot {
        bot_id: AgentId,
    },
    Group {
        group_id: GroupId,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        assignees: Vec<AgentId>,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TaskRun {
    pub id: String,
    pub started_at: UnixMs,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finished_at: Option<UnixMs>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u64>,
    pub status: RunStatus,
    pub excerpt: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message_id: Option<MessageId>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScheduledTask {
    pub id: String,
    pub name: String,
    pub prompt: String,
    pub target: TaskTarget,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_profile: Option<String>,
    #[serde(default)]
    pub schedule: TaskSchedule,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_true")]
    pub notify: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_run_at: Option<UnixMs>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_run_at: Option<UnixMs>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub runs: Vec<TaskRun>,
    #[serde(default)]
    pub created_at: UnixMs,
    #[serde(default)]
    pub updated_at: UnixMs,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BotInput {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<AgentId>,
    pub name: String,
    pub role: String,
    pub folder: ProjectId,
    pub provider: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    pub shape: String,
    pub color: String,
    pub expression: String,
    pub soul: String,
    pub instructions: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rules: Option<String>,
    #[serde(default = "default_true")]
    pub notifications: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paused: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pinned: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub self_learning: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub override_local_setup: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScheduledTaskInput {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub name: String,
    pub prompt: String,
    pub target: TaskTarget,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_profile: Option<String>,
    #[serde(default)]
    pub schedule: TaskSchedule,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_true")]
    pub notify: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentMessage {
    pub id: MessageId,
    pub sender: AgentMessageSender,
    pub text: String,
    pub at: UnixMs,
    #[serde(default)]
    pub attachments: Vec<Attachment>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scheduled_run: Option<ScheduledRunNotice>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_completion: Option<AgentCompletionNotice>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply_to: Option<MessageId>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum GroupSender {
    Owner,
    Chief,
    Agent {
        id: AgentId,
        name: String,
        folder: ProjectId,
        avatar: AgentAvatar,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroupMessage {
    pub id: MessageId,
    pub sender: GroupSender,
    pub text: String,
    pub at: UnixMs,
    #[serde(default)]
    pub attachments: Vec<Attachment>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scheduled_run: Option<ScheduledRunNotice>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply_to: Option<MessageId>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Group {
    pub id: GroupId,
    pub name: String,
    #[serde(default)]
    pub members: Vec<AgentId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chief: Option<AgentId>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub rules: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<ProjectId>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub is_bot_group: bool,
    #[serde(default = "default_true", skip_serializing_if = "is_true")]
    pub notifications: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub pinned: bool,
    pub created_at: UnixMs,
    pub updated_at: UnixMs,
    #[serde(default)]
    pub messages: Vec<GroupMessage>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub total_messages: u32,
    #[serde(default, skip_serializing_if = "is_false")]
    pub has_more_messages: bool,
}

impl Group {
    pub fn own_activity_at(&self) -> UnixMs {
        let mut msg_max = 0;
        for msg in &self.messages {
            if msg.at > msg_max {
                msg_max = msg.at;
            }
        }
        if msg_max > 0 {
            msg_max
        } else {
            self.updated_at.max(self.created_at).max(0)
        }
    }

    pub fn effective_total_messages(&self) -> usize {
        (self.total_messages as usize).max(self.messages.len())
    }

    pub fn prepend_history(&mut self, older: Vec<GroupMessage>, has_more: bool, total: u32) {
        if !older.is_empty() {
            let existing: std::collections::HashSet<&str> =
                self.messages.iter().map(|m| m.id.as_str()).collect();
            let mut prefix: Vec<GroupMessage> = older
                .into_iter()
                .filter(|m| !existing.contains(m.id.as_str()))
                .collect();
            if !prefix.is_empty() {
                prefix.append(&mut self.messages);
                self.messages = prefix;
            }
        }
        let next_total = (total as usize).max(self.messages.len());
        self.has_more_messages = has_more && next_total > self.messages.len();
        self.total_messages = if self.has_more_messages {
            next_total.min(u32::MAX as usize) as u32
        } else {
            0
        };
    }

    pub fn matches_member(&self, agent: &Agent) -> bool {
        self.matches_chief(agent)
            || self
                .members
                .iter()
                .any(|member| member_matches(agent, member))
    }

    pub fn matches_chief(&self, agent: &Agent) -> bool {
        self.chief
            .as_deref()
            .is_some_and(|member| member_matches(agent, member))
    }
}

fn member_matches(agent: &Agent, member: &str) -> bool {
    agent.id == member
        || agent.profile_id.as_deref() == Some(member)
        || agent.name.eq_ignore_ascii_case(member)
}

fn bot_in_group(group: &Group, agent: &Agent) -> bool {
    if !agent.is_bot() {
        return false;
    }
    if group.is_bot_group {
        group.matches_member(agent)
    } else {
        group.chief.as_deref() == Some(agent.id.as_str())
            || group.members.iter().any(|member| member == &agent.id)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlanStepStatus {
    #[default]
    Pending,
    InProgress,
    Completed,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PlanStep {
    pub title: String,
    pub status: PlanStepStatus,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Agent {
    pub id: AgentId,
    pub name: String,
    pub folder: ProjectId,
    pub provider: String,
    pub model: Option<String>,
    #[serde(default)]
    pub effort: Option<String>,
    pub task: String,
    pub status: Status,
    pub started_at: UnixMs,
    pub finished_at: Option<UnixMs>,
    pub progress: Option<u8>,
    pub output: String,
    #[serde(default)]
    pub answer: String,
    #[serde(default)]
    pub approved: bool,
    pub parent: Option<AgentId>,
    pub avatar: AgentAvatar,
    pub inspector: Option<Inspector>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<GroupId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activity: Option<ChiefActivity>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub plan: Vec<PlanStep>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub archived: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub recovered: bool,
    #[serde(default)]
    pub messages: Vec<AgentMessage>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub total_messages: u32,
    #[serde(default, skip_serializing_if = "is_false")]
    pub has_more_messages: bool,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub tool_count: u32,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub thinking_count: u32,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub activity_rev: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bot: Option<BotConfig>,
}

fn is_zero(value: &u32) -> bool {
    *value == 0
}

fn is_false(value: &bool) -> bool {
    !*value
}

fn merge_older_window<T: Clone>(
    existing: &[T],
    incoming: &mut Vec<T>,
    total_messages: &mut u32,
    has_more_messages: &mut bool,
    id_of: impl Fn(&T) -> &str,
) {
    if existing.is_empty() || incoming.is_empty() {
        return;
    }
    let incoming_ids: std::collections::HashSet<&str> = incoming.iter().map(&id_of).collect();
    let Some(first_overlap) = existing
        .iter()
        .position(|m| incoming_ids.contains(id_of(m)))
    else {
        return;
    };
    if first_overlap == 0 {
        return;
    }
    let mut merged: Vec<T> = existing[..first_overlap]
        .iter()
        .filter(|m| !incoming_ids.contains(id_of(m)))
        .cloned()
        .collect();
    if merged.is_empty() {
        return;
    }
    merged.append(incoming);
    *incoming = merged;
    let total = (*total_messages as usize).max(incoming.len());
    *has_more_messages = total > incoming.len();
    *total_messages = if *has_more_messages {
        total.min(u32::MAX as usize) as u32
    } else {
        0
    };
}

fn is_true(value: &bool) -> bool {
    *value
}

fn default_true() -> bool {
    true
}

impl Agent {
    pub fn own_activity_at(&self) -> UnixMs {
        let mut max_ts = self.started_at.max(0);
        if let Some(fin) = self.finished_at {
            max_ts = max_ts.max(fin);
        }
        for msg in &self.messages {
            if msg.at > max_ts {
                max_ts = msg.at;
            }
        }
        max_ts
    }

    pub fn effective_total_messages(&self) -> usize {
        (self.total_messages as usize).max(self.messages.len())
    }

    pub fn prepend_history(&mut self, older: Vec<AgentMessage>, has_more: bool, total: u32) {
        if !older.is_empty() {
            let existing: std::collections::HashSet<&str> =
                self.messages.iter().map(|m| m.id.as_str()).collect();
            let mut prefix: Vec<AgentMessage> = older
                .into_iter()
                .filter(|m| !existing.contains(m.id.as_str()))
                .collect();
            if !prefix.is_empty() {
                prefix.append(&mut self.messages);
                self.messages = prefix;
            }
        }
        let next_total = (total as usize).max(self.messages.len());
        self.has_more_messages = has_more && next_total > self.messages.len();
        self.total_messages = if self.has_more_messages {
            next_total.min(u32::MAX as usize) as u32
        } else {
            0
        };
    }

    pub fn gate_id(&self) -> Option<String> {
        match &self.inspector {
            Some(Inspector::Gate(gate)) => Some(gate.id.clone()),
            _ => None,
        }
    }

    pub fn is_active_in_panel(&self) -> bool {
        !self.archived || self.recovered
    }

    pub fn is_bot(&self) -> bool {
        self.bot.is_some()
    }

    pub fn is_bot_paused(&self) -> bool {
        self.bot.as_ref().is_some_and(|bot| bot.paused)
    }

    pub fn is_bot_pinned(&self) -> bool {
        self.bot.as_ref().is_some_and(|bot| bot.pinned)
    }

    pub fn bot_avatar(&self) -> crate::settings::Avatar {
        let expression = self
            .bot
            .as_ref()
            .map(|b| b.expression.as_str())
            .filter(|e| !e.is_empty())
            .unwrap_or("neutral");
        crate::settings::Avatar {
            expression: expression.to_owned(),
            shape: if self.avatar.shape.is_empty() {
                "flower".to_owned()
            } else {
                self.avatar.shape.clone()
            },
            color: if self.avatar.color.is_empty() {
                "#b494f0".to_owned()
            } else {
                self.avatar.color.clone()
            },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BotListItem {
    Bot { id: AgentId },
    Group { id: GroupId },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BotSidebarOrder {
    pub pinned_bots: Vec<AgentId>,
    pub pinned_items: Vec<BotListItem>,
    pub unpinned_items: Vec<BotListItem>,
    pub group_members: std::collections::HashMap<GroupId, Vec<AgentId>>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BotGroupRoles {
    pub is_supervisor: bool,
    pub assigned_tasks: Vec<String>,
    pub sole_assignee_tasks: Vec<String>,
    pub last_member_tasks: Vec<String>,
}

impl BotGroupRoles {
    pub fn has_any(&self) -> bool {
        self.is_supervisor || !self.assigned_tasks.is_empty() || !self.last_member_tasks.is_empty()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct State {
    pub agents: Vec<Agent>,
    #[serde(default)]
    pub groups: Vec<Group>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub scheduled_tasks: Vec<ScheduledTask>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pinned_bots_order: Vec<BotListItem>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unpinned_bots_order: Vec<BotListItem>,
}

impl State {
    pub fn top_level(&self) -> impl Iterator<Item = &Agent> {
        self.agents
            .iter()
            .filter(|a| a.parent.is_none() && !a.is_bot())
    }

    pub fn bots(&self) -> impl Iterator<Item = &Agent> {
        self.agents.iter().filter(|a| a.is_bot())
    }

    pub fn bot_groups(&self) -> impl Iterator<Item = &Group> {
        self.groups.iter().filter(|g| g.is_bot_group)
    }

    pub fn bot_belongs_to_group(&self, group: &Group, bot: &Agent) -> bool {
        group.is_bot_group && bot.is_bot() && group.matches_member(bot)
    }

    pub fn bot_belongs_to_any_group(&self, bot: &Agent) -> bool {
        bot.is_bot()
            && self
                .bot_groups()
                .any(|group| self.bot_belongs_to_group(group, bot))
    }

    pub fn loose_bots(&self) -> impl Iterator<Item = &Agent> {
        self.bots()
            .filter(|bot| !self.bot_belongs_to_any_group(bot))
    }

    pub fn group_member_bots<'a>(&'a self, group: &'a Group) -> Vec<&'a Agent> {
        let mut out: Vec<&'a Agent> = Vec::new();
        let mut push_ref = |member_ref: &str| {
            if let Some(bot) = self
                .bots()
                .find(|b| b.id == member_ref || b.name.eq_ignore_ascii_case(member_ref))
                && !out.iter().any(|seen| seen.id == bot.id)
            {
                out.push(bot);
            }
        };
        for member in &group.members {
            push_ref(member);
        }
        if let Some(chief) = group.chief.as_deref() {
            push_ref(chief);
        }
        out
    }

    pub fn group_working_bots<'a>(&'a self, group: &'a Group) -> Vec<&'a Agent> {
        let mut out: Vec<&'a Agent> = self
            .group_member_bots(group)
            .into_iter()
            .filter(|bot| {
                !bot.is_bot_paused() && matches!(bot.status, Status::Planning | Status::Running)
            })
            .collect();
        out.sort_by_key(|bot| !group.matches_chief(bot));
        out
    }

    fn descendant_activity_map(&self) -> std::collections::HashMap<&str, UnixMs> {
        let mut parent_by_id: std::collections::HashMap<&str, Option<&str>> =
            std::collections::HashMap::with_capacity(self.agents.len());
        let mut max_ts: std::collections::HashMap<&str, UnixMs> =
            std::collections::HashMap::with_capacity(self.agents.len());
        for agent in &self.agents {
            let id = agent.id.as_str();
            parent_by_id.insert(id, agent.parent.as_deref());
            let own = agent.own_activity_at();
            let entry = max_ts.entry(id).or_insert(0);
            if own > *entry {
                *entry = own;
            }
        }
        let max_depth = self.agents.len();
        for agent in &self.agents {
            let ts = agent.own_activity_at();
            if ts <= 0 {
                continue;
            }
            let mut cur = agent.parent.as_deref();
            for _ in 0..max_depth {
                let Some(parent_id) = cur else {
                    break;
                };
                let entry = max_ts.entry(parent_id).or_insert(0);
                if ts > *entry {
                    *entry = ts;
                }
                cur = parent_by_id.get(parent_id).copied().flatten();
            }
        }
        max_ts
    }

    fn group_activity_at_with_map(
        &self,
        group: &Group,
        activity_map: &std::collections::HashMap<&str, UnixMs>,
    ) -> UnixMs {
        let mut max_ts = group.own_activity_at();
        for member in self.group_member_bots(group) {
            let ts = activity_map
                .get(member.id.as_str())
                .copied()
                .unwrap_or_else(|| member.own_activity_at());
            if ts > max_ts {
                max_ts = ts;
            }
        }
        max_ts
    }

    pub fn bot_activity_at(&self, bot: &Agent) -> UnixMs {
        let activity_map = self.descendant_activity_map();
        activity_map
            .get(bot.id.as_str())
            .copied()
            .unwrap_or_else(|| bot.own_activity_at())
    }

    pub fn group_activity_at(&self, group: &Group) -> UnixMs {
        let activity_map = self.descendant_activity_map();
        self.group_activity_at_with_map(group, &activity_map)
    }

    pub fn bot_item_activity_at(&self, item: &BotListItem) -> UnixMs {
        match item {
            BotListItem::Bot { id } => self
                .bots()
                .find(|b| b.id == *id)
                .map(|b| self.bot_activity_at(b))
                .unwrap_or(0),
            BotListItem::Group { id } => self
                .bot_groups()
                .find(|g| g.id == *id)
                .map(|g| self.group_activity_at(g))
                .unwrap_or(0),
        }
    }

    pub fn ordered_pinned_bots(&self) -> Vec<&Agent> {
        let activity_map = self.descendant_activity_map();
        self.ordered_pinned_bots_with_map(&activity_map)
    }

    fn ordered_pinned_bots_with_map(
        &self,
        activity_map: &std::collections::HashMap<&str, UnixMs>,
    ) -> Vec<&Agent> {
        let mut saved_idx: std::collections::HashMap<&str, usize> =
            std::collections::HashMap::with_capacity(self.pinned_bots_order.len());
        for (idx, item) in self.pinned_bots_order.iter().enumerate() {
            if let BotListItem::Bot { id } = item {
                saved_idx.entry(id.as_str()).or_insert(idx);
            }
        }
        let mut entries: Vec<_> = self
            .bots()
            .filter(|b| b.is_bot_pinned())
            .map(|bot| {
                let ts = activity_map
                    .get(bot.id.as_str())
                    .copied()
                    .unwrap_or_else(|| bot.own_activity_at());
                let order_idx = saved_idx
                    .get(bot.id.as_str())
                    .copied()
                    .unwrap_or(usize::MAX);
                (
                    (
                        std::cmp::Reverse(ts),
                        order_idx,
                        bot.name.to_ascii_lowercase(),
                        bot.id.as_str(),
                    ),
                    bot,
                )
            })
            .collect();
        entries.sort_by(|a, b| a.0.cmp(&b.0));
        entries.into_iter().map(|(_, bot)| bot).collect()
    }

    pub fn ordered_group_member_bots<'a>(&'a self, group: &'a Group) -> Vec<&'a Agent> {
        let activity_map = self.descendant_activity_map();
        self.ordered_group_member_bots_with_map(group, &activity_map)
    }

    fn ordered_group_member_bots_with_map<'a>(
        &'a self,
        group: &'a Group,
        activity_map: &std::collections::HashMap<&str, UnixMs>,
    ) -> Vec<&'a Agent> {
        let mut entries: Vec<_> = self
            .group_member_bots(group)
            .into_iter()
            .enumerate()
            .map(|(member_idx, bot)| {
                let ts = activity_map
                    .get(bot.id.as_str())
                    .copied()
                    .unwrap_or_else(|| bot.own_activity_at());
                (
                    (
                        !group.matches_chief(bot),
                        std::cmp::Reverse(ts),
                        member_idx,
                        bot.name.to_ascii_lowercase(),
                        bot.id.as_str(),
                    ),
                    bot,
                )
            })
            .collect();
        entries.sort_by(|a, b| a.0.cmp(&b.0));
        entries.into_iter().map(|(_, bot)| bot).collect()
    }

    pub fn ordered_bot_items(&self, pinned: bool) -> Vec<BotListItem> {
        let activity_map = self.descendant_activity_map();
        self.ordered_bot_items_with_map(pinned, &activity_map)
    }

    fn ordered_bot_items_with_map(
        &self,
        pinned: bool,
        activity_map: &std::collections::HashMap<&str, UnixMs>,
    ) -> Vec<BotListItem> {
        let saved = if pinned {
            &self.pinned_bots_order
        } else {
            &self.unpinned_bots_order
        };
        let mut saved_idx: std::collections::HashMap<&BotListItem, usize> =
            std::collections::HashMap::with_capacity(saved.len());
        for (idx, item) in saved.iter().enumerate() {
            saved_idx.entry(item).or_insert(idx);
        }

        let bot_groups: Vec<&Group> = self.bot_groups().collect();
        let mut entries = Vec::new();

        for group in bot_groups.iter().copied().filter(|g| g.pinned == pinned) {
            let item = BotListItem::Group {
                id: group.id.clone(),
            };
            let ts = self.group_activity_at_with_map(group, activity_map);
            let order_idx = saved_idx.get(&item).copied().unwrap_or(usize::MAX);
            entries.push((
                (
                    std::cmp::Reverse(ts),
                    order_idx,
                    0,
                    group.name.to_ascii_lowercase(),
                    group.id.clone(),
                ),
                item,
            ));
        }

        for bot in self.bots().filter(|b| {
            b.is_bot_pinned() == pinned && !bot_groups.iter().any(|g| g.matches_member(b))
        }) {
            let item = BotListItem::Bot { id: bot.id.clone() };
            let ts = activity_map
                .get(bot.id.as_str())
                .copied()
                .unwrap_or_else(|| bot.own_activity_at());
            let order_idx = saved_idx.get(&item).copied().unwrap_or(usize::MAX);
            entries.push((
                (
                    std::cmp::Reverse(ts),
                    order_idx,
                    1,
                    bot.name.to_ascii_lowercase(),
                    bot.id.clone(),
                ),
                item,
            ));
        }

        entries.sort_by(|a, b| a.0.cmp(&b.0));
        entries.into_iter().map(|(_, item)| item).collect()
    }

    pub fn bot_sidebar_order(&self) -> BotSidebarOrder {
        let activity_map = self.descendant_activity_map();
        let pinned_bots = self
            .ordered_pinned_bots_with_map(&activity_map)
            .into_iter()
            .map(|b| b.id.clone())
            .collect();
        let pinned_items = self.ordered_bot_items_with_map(true, &activity_map);
        let unpinned_items = self.ordered_bot_items_with_map(false, &activity_map);
        let mut group_members = std::collections::HashMap::new();
        for group in self.bot_groups() {
            let members = self
                .ordered_group_member_bots_with_map(group, &activity_map)
                .into_iter()
                .map(|b| b.id.clone())
                .collect();
            group_members.insert(group.id.clone(), members);
        }
        BotSidebarOrder {
            pinned_bots,
            pinned_items,
            unpinned_items,
            group_members,
        }
    }

    pub fn task_applies_to_bot(&self, task: &ScheduledTask, bot: &Agent) -> bool {
        match &task.target {
            TaskTarget::Bot { bot_id } => {
                bot.id == *bot_id || bot.name.eq_ignore_ascii_case(bot_id)
            }
            TaskTarget::Group {
                group_id,
                assignees,
            } => {
                let Some(group) = self.bot_groups().find(|g| g.id == *group_id) else {
                    return false;
                };
                if !self.bot_belongs_to_group(group, bot) {
                    return false;
                }
                assignees.is_empty()
                    || assignees
                        .iter()
                        .any(|a| a == &bot.id || a.eq_ignore_ascii_case(&bot.name))
            }
        }
    }

    pub fn bot_group_roles(&self, group_id: &str, bot_id: &str) -> BotGroupRoles {
        let Some(group) = self.bot_groups().find(|g| g.id == group_id) else {
            return BotGroupRoles::default();
        };
        let Some(bot) = self
            .bots()
            .find(|b| b.id == bot_id || b.name.eq_ignore_ascii_case(bot_id))
        else {
            return BotGroupRoles::default();
        };
        if !self.bot_belongs_to_group(group, bot) {
            return BotGroupRoles::default();
        }
        let is_supervisor = group.matches_chief(bot);
        let members = self.group_member_bots(group);
        let is_last_member = members.len() == 1 && members[0].id == bot.id;
        let mut assigned_tasks = Vec::new();
        let mut sole_assignee_tasks = Vec::new();
        let mut last_member_tasks = Vec::new();
        for task in self.tasks_for_group(&group.id) {
            let TaskTarget::Group { assignees, .. } = &task.target else {
                continue;
            };
            let assigned = assignees
                .iter()
                .any(|a| a == &bot.id || a.eq_ignore_ascii_case(&bot.name));
            if assigned {
                assigned_tasks.push(task.name.clone());
                let other_assignees = assignees
                    .iter()
                    .any(|a| a != &bot.id && !a.eq_ignore_ascii_case(&bot.name));
                if !other_assignees && task.enabled {
                    sole_assignee_tasks.push(task.name.clone());
                }
            } else if is_last_member && task.enabled {
                last_member_tasks.push(task.name.clone());
            }
        }
        BotGroupRoles {
            is_supervisor,
            assigned_tasks,
            sole_assignee_tasks,
            last_member_tasks,
        }
    }

    pub fn tasks_for_bot<'a>(&'a self, bot_id: &'a str) -> impl Iterator<Item = &'a ScheduledTask> {
        self.scheduled_tasks
            .iter()
            .filter(move |t| matches!(&t.target, TaskTarget::Bot { bot_id: id } if id == bot_id))
    }

    pub fn tasks_for_group<'a>(
        &'a self,
        group_id: &'a str,
    ) -> impl Iterator<Item = &'a ScheduledTask> {
        self.scheduled_tasks.iter().filter(
            move |t| matches!(&t.target, TaskTarget::Group { group_id: id, .. } if id == group_id),
        )
    }

    pub fn next_task_for_bot(&self, bot_id: &str) -> Option<&ScheduledTask> {
        if let Some(bot) = self
            .bots()
            .find(|b| b.id == bot_id || b.name.eq_ignore_ascii_case(bot_id))
        {
            return self
                .scheduled_tasks
                .iter()
                .filter(|t| t.enabled && self.task_applies_to_bot(t, bot))
                .min_by_key(|t| t.next_run_at.unwrap_or(i64::MAX));
        }
        self.scheduled_tasks
            .iter()
            .filter(|t| {
                t.enabled && matches!(&t.target, TaskTarget::Bot { bot_id: id } if id == bot_id)
            })
            .min_by_key(|t| t.next_run_at.unwrap_or(i64::MAX))
    }

    pub fn next_task_for_group(&self, group_id: &str) -> Option<&ScheduledTask> {
        self.scheduled_tasks
            .iter()
            .filter(|t| {
                t.enabled
                    && matches!(&t.target, TaskTarget::Group { group_id: id, .. } if id == group_id)
            })
            .min_by_key(|t| t.next_run_at.unwrap_or(i64::MAX))
    }

    pub fn subagents<'a>(&'a self, parent: &'a str) -> impl Iterator<Item = &'a Agent> {
        self.agents
            .iter()
            .filter(move |a| a.parent.as_deref() == Some(parent))
    }

    pub fn member_agent(&self, member: &str) -> Option<&Agent> {
        self.agents
            .iter()
            .find(|agent| agent.id == member || agent.profile_id.as_deref() == Some(member))
            .or_else(|| {
                self.agents
                    .iter()
                    .filter(|agent| agent.name.eq_ignore_ascii_case(member))
                    .max_by_key(|agent| matches!(agent.status, Status::Planning | Status::Running))
            })
    }

    pub fn agent_in_group(&self, group: &Group, agent: &Agent) -> bool {
        if !group.is_bot_group {
            return false;
        }
        if agent.group.as_deref() == Some(group.id.as_str()) || bot_in_group(group, agent) {
            return true;
        }
        let mut parent = agent.parent.as_deref();
        let mut seen = 0usize;
        while let Some(id) = parent {
            seen += 1;
            if seen > self.agents.len() {
                return false;
            }
            let Some(above) = self.agents.iter().find(|item| item.id == id) else {
                return false;
            };
            if above.group.as_deref() == Some(group.id.as_str()) || bot_in_group(group, above) {
                return true;
            }
            parent = above.parent.as_deref();
        }
        false
    }

    pub fn group_agents<'a>(&'a self, group: &Group) -> Vec<&'a Agent> {
        self.agents
            .iter()
            .filter(|agent| self.agent_in_group(group, agent))
            .collect()
    }

    pub fn belongs_to_group(&self, agent: &Agent) -> bool {
        self.bot_groups()
            .any(|group| self.agent_in_group(group, agent))
    }

    pub fn agent_group(&self, agent: &Agent) -> Option<&Group> {
        if let Some(id) = &agent.group
            && let Some(group) = self.bot_groups().find(|group| &group.id == id)
        {
            return Some(group);
        }
        if agent.is_bot()
            && let Some(group) = self
                .bot_groups()
                .find(|group| bot_in_group(group, agent) && group.matches_chief(agent))
                .or_else(|| self.bot_groups().find(|group| bot_in_group(group, agent)))
        {
            return Some(group);
        }
        let mut parent = agent.parent.as_deref();
        let mut seen = 0usize;
        while let Some(id) = parent {
            seen += 1;
            if seen > self.agents.len() {
                return None;
            }
            let above = self.agents.iter().find(|item| item.id == id)?;
            if let Some(gid) = &above.group
                && let Some(group) = self.bot_groups().find(|group| &group.id == gid)
            {
                return Some(group);
            }
            if above.is_bot()
                && let Some(group) = self
                    .bot_groups()
                    .find(|group| bot_in_group(group, above) && group.matches_chief(above))
                    .or_else(|| self.bot_groups().find(|group| bot_in_group(group, above)))
            {
                return Some(group);
            }
            parent = above.parent.as_deref();
        }
        None
    }

    pub fn agent_is_group_chief(&self, agent: &Agent, group: &Group) -> bool {
        self.agent_in_group(group, agent) && group.matches_chief(agent)
    }

    pub fn group_chief_for(&self, group: &Group) -> Option<&Agent> {
        if !group.is_bot_group {
            return None;
        }
        let chief = group.chief.as_deref()?;
        self.agents
            .iter()
            .filter(|agent| {
                (agent.group.as_deref() == Some(group.id.as_str()) || bot_in_group(group, agent))
                    && member_matches(agent, chief)
            })
            .max_by_key(|agent| matches!(agent.status, Status::Planning | Status::Running))
    }

    pub fn compact_stored_diffs(&mut self) {
        for agent in &mut self.agents {
            if let Some(inspector) = &mut agent.inspector {
                match inspector {
                    Inspector::Pr(pr) => crate::history::compact_pr_for_storage(pr),
                    Inspector::Visual(visual) => {
                        if let Some(pr) = &mut visual.pr {
                            crate::history::compact_pr_for_storage(pr);
                        }
                    }
                    Inspector::Gate(gate) => crate::history::compact_gate_for_storage(gate),
                    Inspector::Task { .. } => {}
                }
            }
        }
    }

    pub fn apply(&mut self, event: &Event) {
        match event {
            Event::AgentUpserted(a) => match self.agents.iter_mut().find(|x| x.id == a.id) {
                Some(x) => {
                    let mut incoming = (**a).clone();
                    if incoming.has_more_messages {
                        merge_older_window(
                            &x.messages,
                            &mut incoming.messages,
                            &mut incoming.total_messages,
                            &mut incoming.has_more_messages,
                            |m| m.id.as_str(),
                        );
                    }
                    *x = incoming;
                }
                None => self.agents.push((**a).clone()),
            },
            Event::AgentProgress {
                id,
                status,
                progress,
                output,
            } => {
                if let Some(a) = self.agents.iter_mut().find(|a| &a.id == id) {
                    a.status = *status;
                    a.progress = *progress;
                    a.output = output.clone();
                    if matches!(status, Status::Done | Status::Failed) {
                        a.activity = None;
                    }
                }
            }
            Event::AgentActivity { id, activity } => {
                if let Some(a) = self.agents.iter_mut().find(|a| &a.id == id) {
                    a.activity = activity.clone();
                }
            }
            Event::AgentActivityUpdated {
                id,
                tool_count,
                thinking_count,
                activity_rev,
            } => {
                if let Some(a) = self.agents.iter_mut().find(|a| &a.id == id) {
                    a.tool_count = *tool_count;
                    a.thinking_count = *thinking_count;
                    a.activity_rev = *activity_rev;
                }
            }
            Event::AgentMessageUpserted { agent, message } => {
                if let Some(a) = self.agents.iter_mut().find(|a| &a.id == agent) {
                    match a.messages.iter_mut().rev().find(|m| m.id == message.id) {
                        Some(existing) => *existing = (**message).clone(),
                        None => {
                            a.messages.push((**message).clone());
                            if a.has_more_messages || a.total_messages > 0 {
                                a.total_messages = a
                                    .total_messages
                                    .saturating_add(1)
                                    .max(a.messages.len() as u32);
                            }
                        }
                    }
                }
            }
            Event::AgentTextAppended { agent, id, text } => {
                if let Some(a) = self.agents.iter_mut().find(|a| &a.id == agent)
                    && let Some(m) = a.messages.iter_mut().rev().find(|m| &m.id == id)
                {
                    m.text.push_str(text);
                }
            }
            Event::AgentRemoved { id } => {
                self.agents
                    .retain(|a| &a.id != id && a.parent.as_ref() != Some(id));
                let entry = BotListItem::Bot { id: id.clone() };
                self.pinned_bots_order.retain(|item| item != &entry);
                self.unpinned_bots_order.retain(|item| item != &entry);
            }
            Event::GroupUpserted(group) => {
                match self.groups.iter_mut().find(|g| g.id == group.id) {
                    Some(existing) => {
                        let mut incoming = (**group).clone();
                        if incoming.has_more_messages {
                            merge_older_window(
                                &existing.messages,
                                &mut incoming.messages,
                                &mut incoming.total_messages,
                                &mut incoming.has_more_messages,
                                |m| m.id.as_str(),
                            );
                        }
                        *existing = incoming;
                    }
                    None => self.groups.push((**group).clone()),
                }
            }
            Event::GroupRemoved { id } => {
                self.groups.retain(|g| &g.id != id);
                let entry = BotListItem::Group { id: id.clone() };
                self.pinned_bots_order.retain(|item| item != &entry);
                self.unpinned_bots_order.retain(|item| item != &entry);
            }
            Event::GroupMessageUpserted { group, message } => {
                if let Some(g) = self.groups.iter_mut().find(|g| &g.id == group) {
                    g.updated_at = g.updated_at.max(message.at);
                    match g.messages.iter_mut().rev().find(|m| m.id == message.id) {
                        Some(existing) => *existing = (**message).clone(),
                        None => {
                            g.messages.push((**message).clone());
                            if g.has_more_messages || g.total_messages > 0 {
                                g.total_messages = g
                                    .total_messages
                                    .saturating_add(1)
                                    .max(g.messages.len() as u32);
                            }
                        }
                    }
                }
            }
            Event::GroupTextAppended { group, id, text } => {
                if let Some(g) = self.groups.iter_mut().find(|g| &g.id == group)
                    && let Some(m) = g.messages.iter_mut().rev().find(|m| &m.id == id)
                {
                    m.text.push_str(text);
                }
            }
            Event::ScheduledTaskUpserted(task) => {
                match self.scheduled_tasks.iter_mut().find(|t| t.id == task.id) {
                    Some(existing) => *existing = (**task).clone(),
                    None => self.scheduled_tasks.push((**task).clone()),
                }
            }
            Event::ScheduledTaskRemoved { id } => {
                self.scheduled_tasks.retain(|t| &t.id != id);
            }
            Event::BotsOrderUpdated { pinned, items } => {
                if *pinned {
                    self.pinned_bots_order = items.clone();
                } else {
                    self.unpinned_bots_order = items.clone();
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GateRequest {
    pub agent: AgentId,
    pub title: String,
    pub summary: String,
    #[serde(default)]
    pub facts: Vec<GateFact>,
    #[serde(default)]
    pub paths: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvidenceRequest {
    pub agent: AgentId,
    pub title: String,
    pub summary: String,
    pub before: Option<ShotFile>,
    pub after: ShotFile,
    #[serde(default)]
    pub notes: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum Command {
    Dispatch {
        project: ProjectId,
        task: String,
        provider: Option<String>,
        #[serde(default)]
        model: Option<String>,
        #[serde(default)]
        effort: Option<String>,
        #[serde(default)]
        agent_profile: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        avatar: Option<Box<AgentAvatar>>,
        parent: Option<AgentId>,
    },
    SetEffort {
        agent: AgentId,
        effort: String,
    },
    SendMessage {
        agent: AgentId,
        text: String,
        #[serde(default)]
        attachments: Vec<Attachment>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reply_to: Option<MessageId>,
    },
    ApproveGate {
        agent: AgentId,
        #[serde(default)]
        gate: Option<String>,
    },
    RequestChanges {
        agent: AgentId,
        #[serde(default)]
        gate: Option<String>,
        note: String,
    },
    RequestChangesAudio {
        agent: AgentId,
        #[serde(default)]
        gate: Option<String>,
        mime: String,
        data_b64: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reply_to: Option<MessageId>,
    },
    Stop {
        agent: AgentId,
    },
    Resume {
        agent: AgentId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        text: Option<String>,
    },
    Dismiss {
        agent: AgentId,
    },
    Report {
        agent: AgentId,
        progress: Option<u8>,
        output: Option<String>,
    },
    OpenGate(Box<GateRequest>),
    AttachPr {
        agent: AgentId,
    },
    AttachEvidence(Box<EvidenceRequest>),
    UpsertGroup {
        #[serde(default)]
        id: Option<GroupId>,
        name: String,
        #[serde(default)]
        members: Vec<AgentId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        chief: Option<AgentId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rules: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        project: Option<ProjectId>,
        #[serde(default, skip_serializing_if = "is_false")]
        is_bot_group: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        notifications: Option<bool>,
    },
    RemoveGroup {
        id: GroupId,
    },
    SendGroupMessage {
        group: GroupId,
        text: String,
        #[serde(default)]
        attachments: Vec<Attachment>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reply_to: Option<MessageId>,
    },
    SendGroupAudio {
        group: GroupId,
        mime: String,
        data_b64: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reply_to: Option<MessageId>,
    },
    UpsertBot(Box<BotInput>),
    RemoveBot {
        id: AgentId,
    },
    SetBotPaused {
        id: AgentId,
        paused: bool,
    },
    SetBotNotifications {
        id: AgentId,
        notifications: bool,
    },
    SetBotPinned {
        id: AgentId,
        pinned: bool,
    },
    SetGroupPinned {
        id: GroupId,
        pinned: bool,
    },
    ReorderBots {
        pinned: bool,
        items: Vec<BotListItem>,
    },
    AssignBotToGroup {
        bot: AgentId,
        group: GroupId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        position: Option<usize>,
    },
    RemoveBotFromGroup {
        bot: AgentId,
        group: GroupId,
    },
    ReorderGroupMembers {
        group: GroupId,
        members: Vec<AgentId>,
    },
    SetBotProvider {
        id: AgentId,
        provider: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        model: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        effort: Option<String>,
    },
    UpsertBotMemory {
        bot: AgentId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        source: Option<MemorySource>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        category: Option<crate::learning::Category>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from_agent: Option<String>,
    },
    RemoveBotMemory {
        bot: AgentId,
        id: String,
    },
    UpsertBotWiki {
        bot: AgentId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        title: String,
        content: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        updated_by: Option<String>,
    },
    RemoveBotWiki {
        bot: AgentId,
        id: String,
    },
    SetBotRules {
        id: AgentId,
        rules: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        override_local_setup: Option<bool>,
    },
    SetBotSelfLearning {
        id: AgentId,
        enabled: bool,
    },
    SendBotHandoff {
        from_bot: AgentId,
        to_bot: AgentId,
        text: String,
    },
    UpsertScheduledTask(Box<ScheduledTaskInput>),
    RemoveScheduledTask {
        id: String,
    },
    SetScheduledTaskEnabled {
        id: String,
        enabled: bool,
    },
    RunScheduledTaskNow {
        id: String,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum Event {
    AgentUpserted(Box<Agent>),
    AgentProgress {
        id: AgentId,
        status: Status,
        progress: Option<u8>,
        output: String,
    },
    AgentActivity {
        id: AgentId,
        activity: Option<ChiefActivity>,
    },
    AgentActivityUpdated {
        id: AgentId,
        #[serde(default)]
        tool_count: u32,
        #[serde(default)]
        thinking_count: u32,
        #[serde(default)]
        activity_rev: u32,
    },
    AgentMessageUpserted {
        agent: AgentId,
        message: Box<AgentMessage>,
    },
    AgentTextAppended {
        agent: AgentId,
        id: MessageId,
        text: String,
    },
    AgentRemoved {
        id: AgentId,
    },
    GroupUpserted(Box<Group>),
    GroupRemoved {
        id: GroupId,
    },
    GroupMessageUpserted {
        group: GroupId,
        message: Box<GroupMessage>,
    },
    GroupTextAppended {
        group: GroupId,
        id: MessageId,
        text: String,
    },
    ScheduledTaskUpserted(Box<ScheduledTask>),
    ScheduledTaskRemoved {
        id: String,
    },
    BotsOrderUpdated {
        pinned: bool,
        items: Vec<BotListItem>,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    fn agent(id: &str, parent: Option<&str>) -> Event {
        Event::AgentUpserted(Box::new(Agent {
            id: id.to_owned(),
            name: id.to_owned(),
            folder: "shield".to_owned(),
            provider: "openai".to_owned(),
            model: None,
            effort: None,
            task: "RLS".to_owned(),
            status: Status::Planning,
            started_at: 1,
            finished_at: None,
            progress: None,
            output: String::new(),
            answer: String::new(),
            approved: false,
            parent: parent.map(str::to_owned),
            avatar: AgentAvatar {
                shape: "bean".to_owned(),
                color: "mint".to_owned(),
                expression: None,
            },
            inspector: None,
            profile_id: None,
            group: None,
            activity: None,
            plan: Vec::new(),
            archived: false,
            recovered: false,
            messages: Vec::new(),
            total_messages: 0,
            has_more_messages: false,
            tool_count: 0,
            thinking_count: 0,
            activity_rev: 0,
            bot: None,
        }))
    }

    #[test]
    fn a_group_and_agent_saved_before_the_group_chief_still_load() {
        let group = r#"{
            "id":"mango-harness",
            "name":"Mango Harness",
            "members":["builder","architect-1"],
            "created_at":1,
            "updated_at":2,
            "messages":[]
        }"#;
        let saved = serde_json::from_str::<Group>(group).unwrap();
        assert_eq!(saved.chief, None);
        assert_eq!(saved.project, None);
        assert_eq!(saved.members, ["builder", "architect-1"]);
        let mut value = serde_json::to_value(&saved).unwrap();
        assert!(value.get("chief").is_none());
        assert!(value.get("project").is_none());
        value["chief"] = "architect-1".into();
        value["project"] = "medstone".into();
        let with_chief = serde_json::from_value::<Group>(value).unwrap();
        assert_eq!(with_chief.chief.as_deref(), Some("architect-1"));
        assert_eq!(with_chief.project.as_deref(), Some("medstone"));
        let Event::AgentUpserted(mut agent) = agent("architect-1", None) else {
            unreachable!()
        };
        let saved = serde_json::to_value(&agent).unwrap();
        assert!(saved.get("group").is_none());
        let mut state = State::default();
        state.apply(&Event::GroupUpserted(Box::new(with_chief.clone())));
        state.apply(&Event::AgentUpserted(agent.clone()));
        assert!(!state.agent_in_group(&state.groups[0], &state.agents[0]));
        assert!(!state.belongs_to_group(&state.agents[0]));
        assert_eq!(state.agent_group(&state.agents[0]), None);
        assert_eq!(state.group_chief_for(&state.groups[0]), None);
        assert!(state.group_agents(&state.groups[0]).is_empty());

        // Legacy non-bot groups never capture deployed agents.
        agent.group = Some("mango-harness".into());
        state.apply(&Event::AgentUpserted(agent.clone()));
        assert!(!state.agent_in_group(&state.groups[0], &state.agents[0]));
        assert!(!state.belongs_to_group(&state.agents[0]));
        assert_eq!(state.agent_group(&state.agents[0]), None);
        assert_eq!(state.group_chief_for(&state.groups[0]), None);

        // Bot groups match their members and chief cleanly.
        let mut bot_group = with_chief;
        bot_group.is_bot_group = true;
        state.apply(&Event::GroupUpserted(Box::new(bot_group)));
        assert!(state.agent_in_group(&state.groups[0], &state.agents[0]));
        assert!(state.belongs_to_group(&state.agents[0]));
        assert_eq!(
            state.agent_group(&state.agents[0]).map(|g| g.id.as_str()),
            Some("mango-harness")
        );
        assert_eq!(
            state
                .group_chief_for(&state.groups[0])
                .map(|a| a.id.as_str()),
            Some("architect-1")
        );
        assert_eq!(state.group_agents(&state.groups[0]).len(), 1);
    }

    #[test]
    fn an_agent_stored_without_an_answer_still_loads() {
        let mut state = State::default();
        state.apply(&agent("nori", None));
        let mut stored = serde_json::to_value(&state).unwrap();
        let nori = stored["agents"][0].as_object_mut().unwrap();
        assert!(nori.remove("answer").is_some() && nori.remove("approved").is_some());
        assert_eq!(serde_json::from_value::<State>(stored).unwrap(), state);
    }

    #[test]
    fn an_agent_saved_with_a_field_that_is_gone_still_loads() {
        let Event::AgentUpserted(agent) = agent("nori", None) else {
            unreachable!()
        };
        let mut saved = serde_json::to_value(&agent).unwrap();
        saved["browser_active"] = true.into();
        assert_eq!(serde_json::from_value::<Agent>(saved).unwrap(), *agent);
    }

    #[test]
    fn a_decision_names_the_gate_the_owner_saw() {
        let mut state = State::default();
        state.apply(&agent("nori", None));
        let nori = &mut state.agents[0];
        assert_eq!(nori.gate_id(), None);
        nori.inspector = Some(Inspector::Gate(Gate {
            id: "g-1".to_owned(),
            title: "RLS".to_owned(),
            summary: String::new(),
            facts: vec![GateFact {
                text: "1 política permisiva eliminada".to_owned(),
                warn: true,
            }],
            files: Vec::new(),
            requested_at: 1,
            diff_omitted: false,
        }));
        assert_eq!(nori.gate_id().as_deref(), Some("g-1"));
    }

    #[test]
    fn an_approval_without_a_gate_id_reads_as_none() {
        let old = r#"{"type":"approve_gate","data":{"agent":"nori"}}"#;
        assert_eq!(
            serde_json::from_str::<Command>(old).unwrap(),
            Command::ApproveGate {
                agent: "nori".to_owned(),
                gate: None,
            }
        );
    }

    #[test]
    fn an_old_group_command_keeps_the_chief_omitted() {
        let old =
            r#"{"type":"upsert_group","data":{"name":"Mango Harness","members":["builder"]}}"#;
        let parsed = serde_json::from_str::<Command>(old).unwrap();
        assert_eq!(
            parsed,
            Command::UpsertGroup {
                id: None,
                name: "Mango Harness".to_owned(),
                members: vec!["builder".to_owned()],
                chief: None,
                rules: None,
                project: None,
                is_bot_group: false,
                notifications: None,
            }
        );
        let wire = serde_json::to_value(Command::UpsertGroup {
            id: None,
            name: "Mango Harness".to_owned(),
            members: vec!["builder".to_owned()],
            chief: Some("builder".to_owned()),
            rules: Some("Keep PRs small.".to_owned()),
            project: Some("medstone".to_owned()),
            is_bot_group: false,
            notifications: None,
        })
        .unwrap();
        assert_eq!(wire["data"]["chief"], "builder");
        assert_eq!(wire["data"]["rules"], "Keep PRs small.");
        assert_eq!(wire["data"]["project"], "medstone");
    }

    #[test]
    fn loose_recipe_agent_stays_outside_group_while_subagent_inherits() {
        let mut state = State::default();
        state.apply(&Event::GroupUpserted(Box::new(Group {
            id: "medstone-crew".to_owned(),
            name: "Medstone Crew".to_owned(),
            members: vec!["builder".to_owned(), "architect".to_owned()],
            chief: Some("architect".to_owned()),
            rules: String::new(),
            project: Some("medstone".to_owned()),
            is_bot_group: true,
            notifications: true,
            pinned: false,
            created_at: 1,
            updated_at: 2,
            messages: Vec::new(),
            total_messages: 0,
            has_more_messages: false,
        })));
        let Event::AgentUpserted(mut loose_builder) = agent("builder-loose", None) else {
            unreachable!()
        };
        loose_builder.profile_id = Some("builder".to_owned());
        state.apply(&Event::AgentUpserted(loose_builder));

        let Event::AgentUpserted(mut group_arch) = agent("arch-group", None) else {
            unreachable!()
        };
        group_arch.profile_id = Some("architect".to_owned());
        group_arch.group = Some("medstone-crew".to_owned());
        state.apply(&Event::AgentUpserted(group_arch));

        let Event::AgentUpserted(sub) = agent("sub-1", Some("arch-group")) else {
            unreachable!()
        };
        state.apply(&Event::AgentUpserted(sub));

        let group = &state.groups[0];
        let ids: Vec<_> = state
            .group_agents(group)
            .into_iter()
            .map(|a| a.id.as_str())
            .collect();
        assert_eq!(ids, ["arch-group", "sub-1"]);
        assert!(!state.belongs_to_group(&state.agents[0]));
        assert_eq!(
            state.agent_group(&state.agents[2]).map(|g| g.id.as_str()),
            Some("medstone-crew")
        );
        assert!(!state.agent_is_group_chief(&state.agents[0], group));
        assert!(state.agent_is_group_chief(&state.agents[1], group));
    }

    #[test]
    fn a_boxed_request_travels_as_a_flat_object() {
        let sent = Command::OpenGate(Box::new(GateRequest {
            agent: "nori".to_owned(),
            title: "RLS".to_owned(),
            summary: String::new(),
            facts: Vec::new(),
            paths: vec!["a.sql".to_owned()],
        }));
        let wire = serde_json::to_value(&sent).unwrap();
        assert_eq!(wire["type"], "open_gate");
        assert_eq!(wire["data"]["agent"], "nori");
        assert_eq!(wire["data"]["paths"][0], "a.sql");
        assert_eq!(serde_json::from_value::<Command>(wire).unwrap(), sent);
    }

    #[test]
    fn progress_changes_the_live_fields_and_keeps_the_rest() {
        let mut state = State::default();
        state.apply(&agent("nori", None));
        state.apply(&Event::AgentProgress {
            id: "nori".to_owned(),
            status: Status::Running,
            progress: Some(62),
            output: "62%".to_owned(),
        });
        let nori = &state.agents[0];
        assert_eq!(
            (nori.status, nori.progress, nori.output.as_str()),
            (Status::Running, Some(62), "62%")
        );
        assert_eq!(nori.task, "RLS");
    }

    #[test]
    fn removing_an_agent_removes_its_subagents() {
        let mut state = State::default();
        for event in [
            agent("milo", None),
            agent("duna", Some("milo")),
            agent("sora", None),
        ] {
            state.apply(&event);
        }
        assert_eq!(state.top_level().count(), 2);
        assert_eq!(state.subagents("milo").count(), 1);
        state.apply(&Event::AgentRemoved {
            id: "milo".to_owned(),
        });
        let left: Vec<_> = state.agents.iter().map(|a| a.id.as_str()).collect();
        assert_eq!(left, ["sora"]);
    }

    #[test]
    fn agent_saved_before_plan_still_loads_006_compat() {
        let Event::AgentUpserted(milo) = agent("milo", None) else {
            panic!();
        };
        let mut agent_json = serde_json::to_value(&milo).unwrap();
        agent_json.as_object_mut().unwrap().remove("plan");
        let restored: Agent = serde_json::from_value(agent_json).unwrap();
        assert!(restored.plan.is_empty());
        let minimal_step: PlanStep = serde_json::from_str(r#"{"title":"Check"}"#).unwrap();
        assert_eq!(minimal_step.status, PlanStepStatus::Pending);
    }

    #[test]
    fn bots_bot_groups_and_scheduled_tasks_preserve_006_compat_and_reduce() {
        let mut state = State::default();
        let mut bot = match agent("sol", None) {
            Event::AgentUpserted(a) => *a,
            _ => unreachable!(),
        };
        bot.bot = Some(BotConfig {
            role: "Growth analyst".into(),
            soul: "Direct and concise.".into(),
            instructions: String::new(),
            expression: "neutral".into(),
            notifications: true,
            paused: false,
            pinned: true,
            memories: vec![BotMemory {
                id: "mem-1".into(),
                text: "Sonata lives at sonata.bynougat.com.".into(),
                source: MemorySource::Bot,
                created_at: 100,
                updated_at: 100,
                ..BotMemory::default()
            }],
            ..BotConfig::default()
        });
        state.apply(&Event::AgentUpserted(Box::new(bot)));
        assert_eq!(state.bots().count(), 1);
        assert_eq!(state.top_level().count(), 0);

        let task = ScheduledTask {
            id: "task-1".into(),
            name: "Morning recap".into(),
            prompt: "Summarize yesterday.".into(),
            target: TaskTarget::Bot {
                bot_id: "sol".into(),
            },
            agent_profile: None,
            schedule: TaskSchedule {
                preset: SchedulePreset::Weekdays,
                days: vec![0, 1, 2, 3, 4],
                hour: 9,
                minute: 0,
                interval_hours: None,
                window_start_hour: None,
                window_end_hour: None,
                timezone: "America/Mexico_City".into(),
            },
            enabled: true,
            notify: true,
            next_run_at: Some(200),
            last_run_at: Some(100),
            runs: vec![TaskRun {
                id: "run-1".into(),
                started_at: 100,
                finished_at: Some(150),
                duration_ms: Some(50),
                status: RunStatus::Done,
                excerpt: "All green.".into(),
                message_id: Some("m1".into()),
            }],
            created_at: 50,
            updated_at: 150,
        };
        state.apply(&Event::ScheduledTaskUpserted(Box::new(task.clone())));
        assert_eq!(state.tasks_for_bot("sol").count(), 1);
        assert_eq!(
            state.next_task_for_bot("sol").map(|t| t.id.as_str()),
            Some("task-1")
        );

        let old_state_json = r#"{"agents":[],"groups":[]}"#;
        let parsed: State = serde_json::from_str(old_state_json).unwrap();
        assert!(parsed.scheduled_tasks.is_empty());

        let old_group_json = r#"{
            "id":"g1","name":"Legacy","members":[],"created_at":1,"updated_at":2,"messages":[]
        }"#;
        let parsed_group: Group = serde_json::from_str(old_group_json).unwrap();
        assert!(!parsed_group.is_bot_group);
        assert!(parsed_group.notifications);

        state.apply(&Event::ScheduledTaskRemoved {
            id: "task-1".into(),
        });
        assert!(state.scheduled_tasks.is_empty());
    }

    #[test]
    fn bot_ordering_nesting_next_task_and_group_roles_work() {
        let mut state = State::default();
        let make_bot = |id: &str, name: &str, pinned: bool| {
            let mut b = match agent(id, None) {
                Event::AgentUpserted(a) => *a,
                _ => unreachable!(),
            };
            b.name = name.into();
            b.bot = Some(BotConfig {
                pinned,
                ..BotConfig::default()
            });
            b
        };

        for b in [
            make_bot("bot-sol", "Sol", true),
            make_bot("bot-vera", "Vera", false),
            make_bot("bot-kira", "Kira", false),
            make_bot("bot-nova", "Nova", true),
        ] {
            state.apply(&Event::AgentUpserted(Box::new(b)));
        }

        state.apply(&Event::GroupUpserted(Box::new(Group {
            id: "grp-growth".into(),
            name: "Growth".into(),
            members: vec!["bot-sol".into(), "bot-vera".into()],
            chief: Some("bot-sol".into()),
            rules: String::new(),
            project: Some("sonata".into()),
            is_bot_group: true,
            notifications: true,
            pinned: true,
            created_at: 1,
            updated_at: 1,
            messages: Vec::new(),
            total_messages: 0,
            has_more_messages: false,
        })));
        state.apply(&Event::GroupUpserted(Box::new(Group {
            id: "grp-product".into(),
            name: "Product".into(),
            members: vec!["bot-vera".into()],
            chief: None,
            rules: String::new(),
            project: Some("sonata".into()),
            is_bot_group: true,
            notifications: true,
            pinned: false,
            created_at: 2,
            updated_at: 2,
            messages: Vec::new(),
            total_messages: 0,
            has_more_messages: false,
        })));

        // Grouped bots (Sol, Vera) are NOT loose; only Kira and Nova are loose.
        let loose_ids: Vec<&str> = state.loose_bots().map(|b| b.id.as_str()).collect();
        assert_eq!(loose_ids, ["bot-kira", "bot-nova"]);

        // Pinned top-level items: grp-growth + bot-nova (Sol is grouped, so NOT top-level!)
        assert_eq!(
            state.ordered_bot_items(true),
            vec![
                BotListItem::Group {
                    id: "grp-growth".into()
                },
                BotListItem::Bot {
                    id: "bot-nova".into()
                },
            ]
        );
        // Unpinned top-level items: grp-product + bot-kira
        assert_eq!(
            state.ordered_bot_items(false),
            vec![
                BotListItem::Group {
                    id: "grp-product".into()
                },
                BotListItem::Bot {
                    id: "bot-kira".into()
                },
            ]
        );

        // Reordering unpinned persists unpinned_bots_order without touching pinned.
        // Activity recency takes precedence (grp-product at t=2 > bot-kira at t=1),
        // while saved order acts as the deterministic tie-breaker when timestamps match.
        state.apply(&Event::BotsOrderUpdated {
            pinned: false,
            items: vec![
                BotListItem::Bot {
                    id: "bot-kira".into(),
                },
                BotListItem::Group {
                    id: "grp-product".into(),
                },
            ],
        });
        assert_eq!(
            state.unpinned_bots_order,
            vec![
                BotListItem::Bot {
                    id: "bot-kira".into()
                },
                BotListItem::Group {
                    id: "grp-product".into()
                },
            ]
        );
        assert_eq!(
            state.ordered_bot_items(false),
            vec![
                BotListItem::Group {
                    id: "grp-product".into()
                },
                BotListItem::Bot {
                    id: "bot-kira".into()
                },
            ]
        );
        // Once bot-kira matches grp-product's activity timestamp (t=2), saved order breaks the tie.
        state.apply(&Event::AgentMessageUpserted {
            agent: "bot-kira".into(),
            message: Box::new(AgentMessage {
                id: "m-kira-tie".into(),
                sender: AgentMessageSender::Owner,
                text: "hi".into(),
                at: 2,
                attachments: Vec::new(),
                error: None,
                scheduled_run: None,
                agent_completion: None,
                reply_to: None,
            }),
        });
        assert_eq!(
            state.ordered_bot_items(false),
            vec![
                BotListItem::Bot {
                    id: "bot-kira".into()
                },
                BotListItem::Group {
                    id: "grp-product".into()
                },
            ]
        );
        assert_eq!(
            state.ordered_bot_items(true),
            vec![
                BotListItem::Group {
                    id: "grp-growth".into()
                },
                BotListItem::Bot {
                    id: "bot-nova".into()
                },
            ]
        );

        // Next task considers bot tasks, group tasks with assignees, and group tasks for everyone
        let mk_task =
            |id: &str, name: &str, target: TaskTarget, next: i64, enabled: bool| ScheduledTask {
                id: id.into(),
                name: name.into(),
                prompt: "Run".into(),
                target,
                agent_profile: None,
                schedule: TaskSchedule::default(),
                enabled,
                notify: true,
                next_run_at: Some(next),
                last_run_at: None,
                runs: Vec::new(),
                created_at: 1,
                updated_at: 1,
            };
        state.apply(&Event::ScheduledTaskUpserted(Box::new(mk_task(
            "t-sol-direct",
            "Sol direct",
            TaskTarget::Bot {
                bot_id: "bot-sol".into(),
            },
            500,
            true,
        ))));
        state.apply(&Event::ScheduledTaskUpserted(Box::new(mk_task(
            "t-grp-sol",
            "Growth pulse",
            TaskTarget::Group {
                group_id: "grp-growth".into(),
                assignees: vec!["bot-sol".into()],
            },
            300,
            true,
        ))));
        state.apply(&Event::ScheduledTaskUpserted(Box::new(mk_task(
            "t-grp-all",
            "Growth standup",
            TaskTarget::Group {
                group_id: "grp-growth".into(),
                assignees: Vec::new(),
            },
            400,
            true,
        ))));
        state.apply(&Event::ScheduledTaskUpserted(Box::new(mk_task(
            "t-grp-disabled",
            "Paused early",
            TaskTarget::Bot {
                bot_id: "bot-kira".into(),
            },
            100,
            false,
        ))));

        // Sol gets earliest across direct (500), assigned group (300), and everyone group (400) -> 300
        assert_eq!(
            state.next_task_for_bot("bot-sol").map(|t| t.id.as_str()),
            Some("t-grp-sol")
        );
        // Vera is in Growth, not assigned to t-grp-sol, so gets everyone task t-grp-all (400)
        assert_eq!(
            state.next_task_for_bot("bot-vera").map(|t| t.id.as_str()),
            Some("t-grp-all")
        );
        // Kira only has a disabled task -> None
        assert_eq!(state.next_task_for_bot("bot-kira"), None);

        // Group roles: Sol is Supervisor + sole assignee of Growth pulse
        let sol_roles = state.bot_group_roles("grp-growth", "bot-sol");
        assert!(sol_roles.has_any());
        assert!(sol_roles.is_supervisor);
        assert_eq!(sol_roles.assigned_tasks, ["Growth pulse"]);
        assert_eq!(sol_roles.sole_assignee_tasks, ["Growth pulse"]);

        // Vera in Growth has no supervisor role and no explicit assignment -> no role
        let vera_growth_roles = state.bot_group_roles("grp-growth", "bot-vera");
        assert!(!vera_growth_roles.has_any());

        // Vera in Product with an enabled group-wide task is last member -> has role
        state.apply(&Event::ScheduledTaskUpserted(Box::new(mk_task(
            "t-prod-all",
            "Product weekly",
            TaskTarget::Group {
                group_id: "grp-product".into(),
                assignees: Vec::new(),
            },
            600,
            true,
        ))));
        let vera_prod_roles = state.bot_group_roles("grp-product", "bot-vera");
        assert!(vera_prod_roles.has_any());
        assert_eq!(vera_prod_roles.last_member_tasks, ["Product weekly"]);

        // Removing agent/group cleans order vectors
        state.apply(&Event::AgentRemoved {
            id: "bot-kira".into(),
        });
        assert!(!state.unpinned_bots_order.contains(&BotListItem::Bot {
            id: "bot-kira".into()
        }));
        state.apply(&Event::GroupRemoved {
            id: "grp-product".into(),
        });
        assert!(!state.unpinned_bots_order.contains(&BotListItem::Group {
            id: "grp-product".into()
        }));

        // Non-empty order JSON round-trip
        state.apply(&Event::BotsOrderUpdated {
            pinned: true,
            items: vec![
                BotListItem::Bot {
                    id: "bot-nova".into(),
                },
                BotListItem::Group {
                    id: "grp-growth".into(),
                },
            ],
        });
        let encoded = serde_json::to_string(&state).unwrap();
        let decoded: State = serde_json::from_str(&encoded).unwrap();
        assert_eq!(decoded.pinned_bots_order, state.pinned_bots_order);

        // 0.0.6 compat: old state without order fields loads cleanly and omits empty fields
        let old_json = r#"{"agents":[],"groups":[]}"#;
        let restored: State = serde_json::from_str(old_json).unwrap();
        assert!(restored.pinned_bots_order.is_empty());
        assert!(restored.unpinned_bots_order.is_empty());
        let val = serde_json::to_value(&restored).unwrap();
        assert!(val.get("pinned_bots_order").is_none());
        assert!(val.get("unpinned_bots_order").is_none());
    }

    #[test]
    fn bot_group_membership_and_supervisor_resolve_from_group_members() {
        let mut state = State::default();
        for (id, name, role) in [
            ("bot-nora", "Nora", "Supervisor"),
            ("bot-teo", "Teo", "Copy"),
            ("bot-pulso", "Pulso", "Analytics"),
            ("bot-enlace", "Enlace", "Distribution"),
            ("bot-outsider", "Outsider", "Other"),
        ] {
            let Event::AgentUpserted(mut bot) = agent(id, None) else {
                unreachable!()
            };
            bot.name = name.into();
            bot.group = None;
            bot.bot = Some(BotConfig {
                role: role.into(),
                ..BotConfig::default()
            });
            state.apply(&Event::AgentUpserted(bot));
        }

        let group = Group {
            id: "nougat-contenido".into(),
            name: "Nougat Contenido".into(),
            members: vec![
                "bot-nora".into(),
                "bot-teo".into(),
                "bot-pulso".into(),
                "bot-enlace".into(),
            ],
            chief: Some("bot-nora".into()),
            rules: "Coordinate weekly content.".into(),
            project: Some("nougat".into()),
            is_bot_group: true,
            notifications: true,
            pinned: false,
            created_at: 1,
            updated_at: 2,
            messages: Vec::new(),
            total_messages: 0,
            has_more_messages: false,
        };
        state.apply(&Event::GroupUpserted(Box::new(group)));

        let group = &state.groups[0];
        let nora = state.agents.iter().find(|a| a.id == "bot-nora").unwrap();
        let teo = state.agents.iter().find(|a| a.id == "bot-teo").unwrap();
        let outsider = state
            .agents
            .iter()
            .find(|a| a.id == "bot-outsider")
            .unwrap();

        assert!(state.agent_in_group(group, nora));
        assert!(state.agent_in_group(group, teo));
        assert!(!state.agent_in_group(group, outsider));
        assert!(state.belongs_to_group(nora));
        assert!(state.belongs_to_group(teo));
        assert!(!state.belongs_to_group(outsider));
        assert!(state.agent_is_group_chief(nora, group));
        assert!(!state.agent_is_group_chief(teo, group));
        assert!(!state.agent_is_group_chief(outsider, group));
        assert_eq!(
            state.group_chief_for(group).map(|a| a.id.as_str()),
            Some("bot-nora")
        );
        assert_eq!(
            state.agent_group(nora).map(|g| g.id.as_str()),
            Some("nougat-contenido")
        );
        assert_eq!(
            state.agent_group(teo).map(|g| g.id.as_str()),
            Some("nougat-contenido")
        );
        assert_eq!(state.agent_group(outsider), None);
        let member_ids: Vec<&str> = state
            .group_agents(group)
            .into_iter()
            .map(|a| a.id.as_str())
            .collect();
        assert_eq!(
            member_ids,
            ["bot-nora", "bot-teo", "bot-pulso", "bot-enlace"]
        );

        // A subagent whose parent is a bot in a bot group inherits membership.
        let Event::AgentUpserted(sub) = agent("nora-sub", Some("bot-nora")) else {
            unreachable!()
        };
        state.apply(&Event::AgentUpserted(sub));
        let group = &state.groups[0];
        let sub = state.agents.iter().find(|a| a.id == "nora-sub").unwrap();
        assert!(state.agent_in_group(group, sub));
        assert_eq!(
            state.agent_group(sub).map(|g| g.id.as_str()),
            Some("nougat-contenido")
        );

        // A bot listed only as group.chief (omitted from group.members) still resolves as chief.
        let chief_only = Group {
            id: "chief-only".into(),
            name: "Chief Only".into(),
            members: vec!["bot-teo".into()],
            chief: Some("bot-nora".into()),
            rules: String::new(),
            project: None,
            is_bot_group: true,
            notifications: true,
            pinned: false,
            created_at: 1,
            updated_at: 2,
            messages: Vec::new(),
            total_messages: 0,
            has_more_messages: false,
        };
        state.apply(&Event::GroupUpserted(Box::new(chief_only)));
        let chief_only = state.groups.iter().find(|g| g.id == "chief-only").unwrap();
        let nora = state.agents.iter().find(|a| a.id == "bot-nora").unwrap();
        assert!(state.agent_in_group(chief_only, nora));
        assert!(state.agent_is_group_chief(nora, chief_only));
        assert_eq!(
            state.group_chief_for(chief_only).map(|a| a.id.as_str()),
            Some("bot-nora")
        );
    }

    #[test]
    fn legacy_agent_json_with_tool_calls_loads_cleanly_and_drops_them() {
        let mut state = State::default();
        state.apply(&agent("milo", None));
        let mut val = serde_json::to_value(&state.agents[0]).unwrap();
        val["tool_calls"] = serde_json::json!([
            {
                "id": "tc-1",
                "kind": "reading",
                "title": "read_file",
                "target": "drawer.rs",
                "targets": ["drawer.rs"],
                "status": "running",
                "started_at": 100
            }
        ]);
        let parsed: Agent = serde_json::from_value(val).unwrap();
        assert_eq!(parsed.id, "milo");
        let reencoded = serde_json::to_value(&parsed).unwrap();
        assert!(reencoded.get("tool_calls").is_none());
    }

    #[test]
    fn bounded_agent_upsert_preserves_previously_loaded_older_messages() {
        let mk = |i: usize| AgentMessage {
            id: format!("m{i}"),
            sender: AgentMessageSender::Agent,
            text: format!("msg {i}"),
            at: i as i64,
            attachments: Vec::new(),
            error: None,
            scheduled_run: None,
            agent_completion: None,
            reply_to: None,
        };
        let mut state = State::default();
        let Event::AgentUpserted(mut initial) = agent("sol", None) else {
            unreachable!()
        };
        initial.messages = (0..10).map(mk).collect();
        initial.has_more_messages = false;
        initial.total_messages = 0;
        state.apply(&Event::AgentUpserted(initial));

        let Event::AgentUpserted(mut bounded) = agent("sol", None) else {
            unreachable!()
        };
        bounded.messages = (6..12).map(mk).collect();
        bounded.has_more_messages = true;
        bounded.total_messages = 12;
        state.apply(&Event::AgentUpserted(bounded));

        let sol = &state.agents[0];
        let ids: Vec<&str> = sol.messages.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, (0..12).map(|i| format!("m{i}")).collect::<Vec<_>>());
        assert!(!sol.has_more_messages);
        assert_eq!(sol.total_messages, 0);
    }

    #[test]
    fn group_working_bots_includes_chief_only_and_sorts_chief_first() {
        let mut state = State::default();
        for (id, name, status) in [
            ("bot-vera", "Vera", Status::Running),
            ("bot-sol", "Sol", Status::Planning),
            ("bot-mateo", "Mateo", Status::Done),
        ] {
            let Event::AgentUpserted(mut a) = agent(id, None) else {
                unreachable!()
            };
            a.name = name.into();
            a.status = status;
            a.bot = Some(BotConfig::default());
            state.apply(&Event::AgentUpserted(a));
        }
        let group = Group {
            id: "g-1".into(),
            name: "Growth".into(),
            members: vec!["bot-vera".into(), "bot-mateo".into()],
            chief: Some("bot-sol".into()),
            rules: String::new(),
            project: None,
            is_bot_group: true,
            notifications: true,
            pinned: false,
            created_at: 1,
            updated_at: 2,
            messages: Vec::new(),
            total_messages: 0,
            has_more_messages: false,
        };
        state.apply(&Event::GroupUpserted(Box::new(group)));
        let group = &state.groups[0];
        let working: Vec<&str> = state
            .group_working_bots(group)
            .into_iter()
            .map(|b| b.id.as_str())
            .collect();
        assert_eq!(working, ["bot-sol", "bot-vera"]);
    }

    #[test]
    fn agent_avatar_and_dispatch_command_keep_legacy_wire_compatibility() {
        let legacy_avatar: AgentAvatar =
            serde_json::from_str(r#"{"shape":"nori","color":"menta"}"#).unwrap();
        assert_eq!(legacy_avatar.expression, None);
        assert!(legacy_avatar.fold_avatar().is_none());
        let encoded = serde_json::to_string(&legacy_avatar).unwrap();
        assert!(!encoded.contains("expression"), "{encoded}");

        let task_avatar: AgentAvatar = serde_json::from_str(
            r##"{"shape":"shield","color":"#a3e0df","expression":"focused"}"##,
        )
        .unwrap();
        let fold = task_avatar.fold_avatar().unwrap();
        assert_eq!(fold.shape, "shield");
        assert_eq!(fold.color, "#a3e0df");
        assert_eq!(fold.expression, "focused");
        assert!(AgentAvatar::is_known_shape("shield"));
        assert!(AgentAvatar::is_known_shape("nori"));
        assert!(!AgentAvatar::is_known_shape("bean"));

        let legacy_dispatch: Command = serde_json::from_str(
            r#"{"type":"dispatch","data":{"project":"shield","task":"Fix RLS","provider":null,"parent":null}}"#,
        )
        .unwrap();
        assert_eq!(
            legacy_dispatch,
            Command::Dispatch {
                project: "shield".into(),
                task: "Fix RLS".into(),
                provider: None,
                model: None,
                effort: None,
                agent_profile: None,
                name: None,
                avatar: None,
                parent: None,
            }
        );
    }

    #[test]
    fn agent_completion_notice_is_optional_and_round_trips() {
        let old = serde_json::json!({
            "id": "am-old",
            "sender": "chief",
            "text": "hello",
            "at": 100
        });
        let decoded: AgentMessage = serde_json::from_value(old).unwrap();
        assert_eq!(decoded.agent_completion, None);

        let with_notice = AgentMessage {
            id: "ac-1".into(),
            sender: AgentMessageSender::Chief,
            text: String::new(),
            at: 200,
            attachments: Vec::new(),
            error: None,
            scheduled_run: None,
            agent_completion: Some(AgentCompletionNotice {
                agent_id: "nori-1".into(),
                agent_name: "Nori".into(),
                folder: "shield".into(),
                task: "Fix auth".into(),
                status: RunStatus::Done,
                duration_ms: Some(12_000),
                pr_number: Some(42),
                pr_url: Some("https://github.com/org/repo/pull/42".into()),
                summary: "Auth fixed.".into(),
                at: 200,
            }),
            reply_to: None,
        };
        let encoded = serde_json::to_value(&with_notice).unwrap();
        let round: AgentMessage = serde_json::from_value(encoded).unwrap();
        assert_eq!(round, with_notice);
    }

    #[test]
    fn reply_to_is_backward_compatible_and_preserved_by_reducers() {
        let old_am: AgentMessage = serde_json::from_value(serde_json::json!({
            "id": "am-1",
            "sender": "owner",
            "text": "hi",
            "at": 1
        }))
        .unwrap();
        assert_eq!(old_am.reply_to, None);
        let old_am_json = serde_json::to_value(&old_am).unwrap();
        assert!(old_am_json.get("reply_to").is_none());

        let old_gm: GroupMessage = serde_json::from_value(serde_json::json!({
            "id": "gm-1",
            "sender": { "kind": "owner" },
            "text": "hi",
            "at": 1
        }))
        .unwrap();
        assert_eq!(old_gm.reply_to, None);
        let old_gm_json = serde_json::to_value(&old_gm).unwrap();
        assert!(old_gm_json.get("reply_to").is_none());

        let with_reply_am = AgentMessage {
            reply_to: Some("am-0".into()),
            ..old_am.clone()
        };
        let round_am: AgentMessage =
            serde_json::from_value(serde_json::to_value(&with_reply_am).unwrap()).unwrap();
        assert_eq!(round_am.reply_to.as_deref(), Some("am-0"));

        let with_reply_gm = GroupMessage {
            reply_to: Some("gm-0".into()),
            ..old_gm.clone()
        };
        let round_gm: GroupMessage =
            serde_json::from_value(serde_json::to_value(&with_reply_gm).unwrap()).unwrap();
        assert_eq!(round_gm.reply_to.as_deref(), Some("gm-0"));

        let send_old: Command = serde_json::from_value(serde_json::json!({
            "type": "send_message",
            "data": { "agent": "bot-sol", "text": "hi" }
        }))
        .unwrap();
        assert_eq!(
            send_old,
            Command::SendMessage {
                agent: "bot-sol".into(),
                text: "hi".into(),
                attachments: Vec::new(),
                reply_to: None,
            }
        );
        assert!(
            serde_json::to_value(&send_old).unwrap()["data"]
                .get("reply_to")
                .is_none()
        );

        let send_reply = Command::SendMessage {
            agent: "bot-sol".into(),
            text: "hi".into(),
            attachments: Vec::new(),
            reply_to: Some("am-1".into()),
        };
        let send_reply_json = serde_json::to_value(&send_reply).unwrap();
        assert_eq!(send_reply_json["data"]["reply_to"], "am-1");
        assert_eq!(
            serde_json::from_value::<Command>(send_reply_json).unwrap(),
            send_reply
        );

        let voice_old: Command = serde_json::from_value(serde_json::json!({
            "type": "request_changes_audio",
            "data": { "agent": "bot-sol", "mime": "audio/wav", "data_b64": "" }
        }))
        .unwrap();
        assert_eq!(
            voice_old,
            Command::RequestChangesAudio {
                agent: "bot-sol".into(),
                gate: None,
                mime: "audio/wav".into(),
                data_b64: String::new(),
                reply_to: None,
            }
        );
        let voice_reply = Command::RequestChangesAudio {
            agent: "bot-sol".into(),
            gate: None,
            mime: "audio/wav".into(),
            data_b64: String::new(),
            reply_to: Some("am-1".into()),
        };
        assert_eq!(
            serde_json::from_value::<Command>(serde_json::to_value(&voice_reply).unwrap()).unwrap(),
            voice_reply
        );

        let gsend_old: Command = serde_json::from_value(serde_json::json!({
            "type": "send_group_message",
            "data": { "group": "grp-1", "text": "hi" }
        }))
        .unwrap();
        assert_eq!(
            gsend_old,
            Command::SendGroupMessage {
                group: "grp-1".into(),
                text: "hi".into(),
                attachments: Vec::new(),
                reply_to: None,
            }
        );
        assert!(
            serde_json::to_value(&gsend_old).unwrap()["data"]
                .get("reply_to")
                .is_none()
        );

        let gsend_reply = Command::SendGroupMessage {
            group: "grp-1".into(),
            text: "hi".into(),
            attachments: Vec::new(),
            reply_to: Some("gm-1".into()),
        };
        assert_eq!(
            serde_json::from_value::<Command>(serde_json::to_value(&gsend_reply).unwrap()).unwrap(),
            gsend_reply
        );

        let gvoice_old: Command = serde_json::from_value(serde_json::json!({
            "type": "send_group_audio",
            "data": { "group": "grp-1", "mime": "audio/wav", "data_b64": "" }
        }))
        .unwrap();
        assert_eq!(
            gvoice_old,
            Command::SendGroupAudio {
                group: "grp-1".into(),
                mime: "audio/wav".into(),
                data_b64: String::new(),
                reply_to: None,
            }
        );
        let gvoice_reply = Command::SendGroupAudio {
            group: "grp-1".into(),
            mime: "audio/wav".into(),
            data_b64: String::new(),
            reply_to: Some("gm-1".into()),
        };
        assert_eq!(
            serde_json::from_value::<Command>(serde_json::to_value(&gvoice_reply).unwrap())
                .unwrap(),
            gvoice_reply
        );

        let mut state = State::default();
        state.apply(&agent("sol", None));
        state.apply(&Event::AgentMessageUpserted {
            agent: "sol".into(),
            message: Box::new(with_reply_am),
        });
        assert_eq!(
            state.agents[0].messages[0].reply_to.as_deref(),
            Some("am-0")
        );

        state.apply(&Event::GroupUpserted(Box::new(Group {
            id: "grp-1".into(),
            name: "Ops".into(),
            members: vec!["sol".into()],
            chief: None,
            rules: String::new(),
            project: None,
            is_bot_group: true,
            notifications: true,
            pinned: false,
            created_at: 1,
            updated_at: 1,
            messages: Vec::new(),
            total_messages: 0,
            has_more_messages: false,
        })));
        state.apply(&Event::GroupMessageUpserted {
            group: "grp-1".into(),
            message: Box::new(with_reply_gm),
        });
        assert_eq!(
            state.groups[0].messages[0].reply_to.as_deref(),
            Some("gm-0")
        );
    }

    #[test]
    fn auto_sort_bots_and_groups_by_activity_parity_vectors() {
        let mk_bot = |id: &str, name: &str, pinned: bool, started: i64, finished: Option<i64>| {
            let Event::AgentUpserted(mut a) = agent(id, None) else {
                unreachable!()
            };
            a.name = name.into();
            a.status = Status::Done;
            a.started_at = started;
            a.finished_at = finished;
            a.bot = Some(BotConfig {
                pinned,
                ..BotConfig::default()
            });
            *a
        };
        let mk_msg = |id: &str, at: i64, text: &str| AgentMessage {
            id: id.into(),
            sender: AgentMessageSender::Agent,
            text: text.into(),
            at,
            attachments: Vec::new(),
            error: None,
            scheduled_run: None,
            agent_completion: None,
            reply_to: None,
        };
        let mk_gmsg = |id: &str, at: i64, text: &str| GroupMessage {
            id: id.into(),
            sender: GroupSender::Owner,
            text: text.into(),
            at,
            attachments: Vec::new(),
            error: None,
            scheduled_run: None,
            reply_to: None,
        };
        let mk_group = |id: &str,
                        name: &str,
                        pinned: bool,
                        members: &[&str],
                        chief: Option<&str>,
                        created_at: i64,
                        updated_at: i64| Group {
            id: id.into(),
            name: name.into(),
            members: members.iter().map(|s| (*s).into()).collect(),
            chief: chief.map(str::to_owned),
            rules: String::new(),
            project: None,
            is_bot_group: true,
            notifications: true,
            pinned,
            created_at,
            updated_at,
            messages: Vec::new(),
            total_messages: 0,
            has_more_messages: false,
        };

        // 1. Pinned vs unpinned isolation + recency descending + member/chief/child bubbling
        let mut state = State::default();
        let mut pin_old = mk_bot("pin-old", "Alpha", true, 100, None);
        pin_old.messages.push(mk_msg("m1", 100, "old"));
        let mut pin_new = mk_bot("pin-new", "Beta", true, 50, Some(300));
        pin_new.messages.push(mk_msg("m2", 250, "mid"));
        let mut loose_mid = mk_bot("loose-mid", "Mid", false, 500, None);
        loose_mid.messages.push(mk_msg("m3", 500, "mid"));
        let loose_zero = mk_bot("loose-zero", "Zero", false, 0, None);
        let loose_neg = mk_bot("loose-neg", "Neg", false, -50, Some(-10));
        let mut member_active = mk_bot("member-active", "Active", false, 10, None);
        member_active.messages.push(mk_msg("m4", 900, "dm"));
        let chief_omitted = mk_bot("chief-omitted", "Supervisor", false, 10, Some(950));
        let mut child_agent = match agent("child-1", Some("pin-old")) {
            Event::AgentUpserted(a) => *a,
            _ => unreachable!(),
        };
        child_agent.started_at = 400;
        let mut grandchild = match agent("grandchild-1", Some("child-1")) {
            Event::AgentUpserted(a) => *a,
            _ => unreachable!(),
        };
        grandchild.started_at = 450;

        for a in [
            pin_old,
            pin_new,
            loose_mid,
            loose_zero,
            loose_neg,
            member_active,
            chief_omitted,
            child_agent,
            grandchild,
        ] {
            state.apply(&Event::AgentUpserted(Box::new(a)));
        }

        // Group with messages ignores later updated_at metadata bump (e.g. SetGroupPinned/rename)
        let mut grp_pinned = mk_group("grp-pin", "Pinned Team", true, &[], None, 10, 9999);
        grp_pinned.messages.push(mk_gmsg("gm1", 200, "hello"));
        // Group with no messages bubbles from member-active (900)
        let grp_member = mk_group(
            "grp-member",
            "Member Team",
            false,
            &["member-active"],
            None,
            10,
            100,
        );
        // Group with omitted chief bubbles from chief-omitted (950)
        let grp_chief = mk_group(
            "grp-chief",
            "Chief Team",
            false,
            &["member-active"],
            Some("chief-omitted"),
            10,
            100,
        );
        // Empty group falls back to updated_at/created_at (600)
        let grp_empty = mk_group("grp-empty", "Empty Team", false, &[], None, 600, 0);

        for g in [grp_pinned, grp_member, grp_chief, grp_empty] {
            state.apply(&Event::GroupUpserted(Box::new(g)));
        }

        // Pinned: pin-old (450 via grandchild) > pin-new (300 via finished_at) > grp-pin (200 msg, ignoring updated_at=9999)
        assert_eq!(
            state.ordered_bot_items(true),
            vec![
                BotListItem::Bot {
                    id: "pin-old".into()
                },
                BotListItem::Bot {
                    id: "pin-new".into()
                },
                BotListItem::Group {
                    id: "grp-pin".into()
                },
            ]
        );
        // Top pinned bots helper mirrors exact same order
        assert_eq!(
            state
                .ordered_pinned_bots()
                .into_iter()
                .map(|b| b.id.as_str())
                .collect::<Vec<_>>(),
            vec!["pin-old", "pin-new"]
        );

        // Unpinned: grp-chief (950 omitted chief) > grp-member (900 multi-group member) > grp-empty (600 created_at) > loose-mid (500) > loose-neg (0) > loose-zero (0)
        assert_eq!(
            state.ordered_bot_items(false),
            vec![
                BotListItem::Group {
                    id: "grp-chief".into()
                },
                BotListItem::Group {
                    id: "grp-member".into()
                },
                BotListItem::Group {
                    id: "grp-empty".into()
                },
                BotListItem::Bot {
                    id: "loose-mid".into()
                },
                BotListItem::Bot {
                    id: "loose-neg".into()
                },
                BotListItem::Bot {
                    id: "loose-zero".into()
                },
            ]
        );

        // 2. Streaming text append does NOT mutate timestamps or reorder; new message DOES bubble up;
        //    older history-window message does NOT pull down.
        let before = state.ordered_bot_items(false);
        state.apply(&Event::AgentTextAppended {
            agent: "loose-mid".into(),
            id: "m3".into(),
            text: " streaming token".into(),
        });
        state.apply(&Event::GroupTextAppended {
            group: "grp-pin".into(),
            id: "gm1".into(),
            text: " delta".into(),
        });
        assert_eq!(state.ordered_bot_items(false), before);

        state.apply(&Event::AgentMessageUpserted {
            agent: "loose-mid".into(),
            message: Box::new(mk_msg("m-older", 50, "history")),
        });
        assert_eq!(state.ordered_bot_items(false), before);

        state.apply(&Event::AgentMessageUpserted {
            agent: "loose-mid".into(),
            message: Box::new(mk_msg("m-new", 2000, "fresh")),
        });
        assert_eq!(
            state.ordered_bot_items(false)[0],
            BotListItem::Bot {
                id: "loose-mid".into()
            }
        );

        // 3. Deterministic tie-breakers: saved_order -> kind (Group < Bot) -> ascii_lower(name) -> id
        let mut ties = State::default();
        for (id, name) in [
            ("bot-b", "Helper"),
            ("bot-a", "Helper"),
            ("bot-z", "zeta"),
            ("bot-alpha", "Alpha"),
            ("bot-saved", "Zzz"),
        ] {
            ties.apply(&Event::AgentUpserted(Box::new(mk_bot(
                id, name, false, 100, None,
            ))));
        }
        ties.apply(&Event::GroupUpserted(Box::new(mk_group(
            "grp-z",
            "Zeta Group",
            false,
            &[],
            None,
            100,
            100,
        ))));
        ties.apply(&Event::BotsOrderUpdated {
            pinned: false,
            items: vec![BotListItem::Bot {
                id: "bot-saved".into(),
            }],
        });
        assert_eq!(
            ties.ordered_bot_items(false),
            vec![
                BotListItem::Bot {
                    id: "bot-saved".into()
                },
                BotListItem::Group { id: "grp-z".into() },
                BotListItem::Bot {
                    id: "bot-alpha".into()
                },
                BotListItem::Bot { id: "bot-a".into() },
                BotListItem::Bot { id: "bot-b".into() },
                BotListItem::Bot { id: "bot-z".into() },
            ]
        );

        // 4. Nested group members: supervisor first, then activity DESC, then member_idx, then name/id
        let mut nested = State::default();
        for (id, name, ts) in [
            ("b-chief", "Chief", 10),
            ("b-old", "Old", 50),
            ("b-tie-1", "TieSecond", 200),
            ("b-tie-2", "TieFirst", 200),
            ("b-hot", "Hot", 500),
        ] {
            nested.apply(&Event::AgentUpserted(Box::new(mk_bot(
                id, name, false, ts, None,
            ))));
        }
        nested.apply(&Event::GroupUpserted(Box::new(mk_group(
            "g-team",
            "Team",
            false,
            &["b-old", "b-tie-1", "b-tie-2", "b-hot"],
            Some("b-chief"),
            10,
            10,
        ))));
        let team = &nested.groups[0];
        assert_eq!(
            nested
                .ordered_group_member_bots(team)
                .into_iter()
                .map(|b| b.id.as_str())
                .collect::<Vec<_>>(),
            vec!["b-chief", "b-hot", "b-tie-1", "b-tie-2", "b-old"]
        );

        // 5. Extreme timestamps & parent cycle guard never overflow or hang
        let mut extreme = State::default();
        let mut cyc_a = mk_bot("cyc-a", "A", false, i64::MAX, None);
        cyc_a.parent = Some("cyc-b".into());
        let mut cyc_b = mk_bot("cyc-b", "B", false, i64::MIN, None);
        cyc_b.parent = Some("cyc-a".into());
        extreme.apply(&Event::AgentUpserted(Box::new(cyc_a)));
        extreme.apply(&Event::AgentUpserted(Box::new(cyc_b)));
        assert_eq!(
            extreme.ordered_bot_items(false),
            vec![
                BotListItem::Bot { id: "cyc-a".into() },
                BotListItem::Bot { id: "cyc-b".into() },
            ]
        );
    }
}
