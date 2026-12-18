//! A single scrcpy snapshot. No tap coordinates or decisions survive the run.
use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct QuestFrame {
    pub frame_id: u64,
    #[serde(flatten)]
    pub page: QuestPage,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub(crate) enum QuestPage {
    Unknown {
        reason: String,
    },
    Reward {
        y: f64,
    },
    Map {
        chapter: String,
        view: String,
        nodes: Vec<MapNode>,
    },
    Detail {
        chapter: String,
        place: String,
        view: String,
        top: bool,
        bottom: bool,
        rows: Vec<FreeRow>,
    },
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct MapNode {
    pub name: String,
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub(crate) struct FreeRow {
    pub name: String,
    pub y: f64,
    /// 0–2 blue arrows before first clear, 3 only with the claimed reward and blue infinity.
    pub progress: u8,
}
