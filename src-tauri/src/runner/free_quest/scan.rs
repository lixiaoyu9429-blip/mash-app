//! Compare views only to detect settling and scroll boundaries. Visits are
//! keyed by names in the pinned chapter, never by a camera-dependent hash.
use crate::screen::QuestPage;

pub(super) fn similar(a: &str, b: &str) -> bool {
    if a.len() != 128 || b.len() != 128 {
        return false;
    }
    let mut differences = 0;
    for (x, y) in a.chars().zip(b.chars()) {
        let (Some(x), Some(y)) = (x.to_digit(16), y.to_digit(16)) else {
            return false;
        };
        differences += (x ^ y).count_ones();
    }
    differences <= 24
}

pub(super) fn stable(a: &QuestPage, b: &QuestPage) -> bool {
    use QuestPage::*;
    match (a, b) {
        (Reward { y }, Reward { y: other }) => (y - other).abs() < 0.01,
        (
            Map {
                chapter,
                view,
                nodes,
            },
            Map {
                chapter: next,
                view: after,
                nodes: found,
            },
        ) => {
            chapter == next
                && similar(view, after)
                && nodes.len() == found.len()
                && nodes.iter().zip(found).all(|(x, y)| {
                    x.name == y.name && (x.x - y.x).abs() < 0.01 && (x.y - y.y).abs() < 0.01
                })
        }
        (
            Detail {
                chapter,
                place,
                view,
                top,
                bottom,
                rows,
            },
            Detail {
                chapter: next,
                place: name,
                view: after,
                top: t,
                bottom: b,
                rows: found,
            },
        ) => {
            chapter == next
                && place == name
                && top == t
                && bottom == b
                && similar(view, after)
                && rows.len() == found.len()
                && rows.iter().zip(found).all(|(x, y)| {
                    x.name == y.name && x.progress == y.progress && (x.y - y.y).abs() < 0.01
                })
        }
        _ => false,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Drag {
    Left,
    Up,
    Right,
    Down,
    ListTop,
    ListNext,
}

impl Drag {
    // Directions denote camera motion. Keep gestures inside the active pane.
    pub(super) fn gesture(self) -> (f64, f64, f64, f64) {
        match self {
            Self::Left => (0.26, 0.46, 0.72, 0.46),
            Self::Right => (0.72, 0.46, 0.26, 0.46),
            Self::Up => (0.55, 0.29, 0.55, 0.66),
            Self::Down => (0.55, 0.66, 0.55, 0.29),
            Self::ListTop => (0.73, 0.30, 0.73, 0.65),
            Self::ListNext => (0.73, 0.65, 0.73, 0.30),
        }
    }
}

#[derive(Default)]
pub(super) struct Sweep {
    previous: Option<(String, Drag)>,
    direction: Option<Drag>,
    going_right: bool,
    stuck: bool,
    swipes: u16,
}

impl Sweep {
    // Opening/closing a node can recenter the map. Restart coverage from the
    // new camera position without losing the run-wide swipe budget.
    pub(super) fn recentered(&mut self) {
        *self = Self {
            swipes: self.swipes,
            ..Self::default()
        };
    }

    pub(super) fn advance(&mut self, view: String) -> Result<Option<Drag>, String> {
        use Drag::*;
        let mut dir = self.direction.unwrap_or(Left);
        if let Some((before, last)) = self.previous.take() {
            if similar(&before, &view) {
                // One missed drag alone does not establish an edge.
                if self.stuck {
                    self.stuck = false;
                    dir = match last {
                        Left if self.direction.is_none() => Up,
                        Up => {
                            self.going_right = true;
                            Right
                        }
                        Right | Left => Down,
                        Down => return Ok(None),
                        _ => unreachable!(),
                    };
                    self.direction = Some(dir);
                } else {
                    self.stuck = true;
                }
            } else {
                self.stuck = false;
                if last == Down {
                    self.going_right = !self.going_right;
                    dir = if self.going_right { Right } else { Left };
                    self.direction = Some(dir);
                }
            }
        }
        if self.swipes >= 192 {
            return Err("地图拖动达到安全上限，未确认扫描结束".into());
        }
        self.swipes += 1;
        self.previous = Some((view, dir));
        Ok(Some(dir))
    }
}

#[derive(Default)]
pub(super) struct ListScan {
    started: bool,
    previous: Option<String>,
    swipes: u8,
}

impl ListScan {
    pub(super) fn start(&mut self, top: bool) -> bool {
        self.started |= top;
        self.started
    }

    pub(super) fn scroll(&mut self, view: String) -> Result<Drag, String> {
        if self.swipes >= 16
            || self
                .previous
                .as_ref()
                .is_some_and(|last| similar(last, &view))
        {
            return Err("地点列表滚动后没有进展或已达到上限".into());
        }
        self.swipes += 1;
        self.previous = Some(view);
        Ok(if self.started {
            Drag::ListNext
        } else {
            Drag::ListTop
        })
    }
}
