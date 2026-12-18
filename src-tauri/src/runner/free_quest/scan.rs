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
    pub(super) fn gesture(self, retry: bool) -> (f64, f64, f64, f64) {
        // Overlap the usable label area, not just the entire screen. A
        // second edge probe starts on another lane in case a marker ate it.
        let y = if retry { 0.59 } else { 0.41 };
        let x = if retry { 0.38 } else { 0.61 };
        match self {
            Self::Left => (0.33, y, 0.68, y),
            Self::Right => (0.68, y, 0.33, y),
            Self::Up => (x, 0.33, x, 0.58),
            Self::Down => (x, 0.58, x, 0.33),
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
    row: u16,
    horizontal: bool,
    vertical: bool,
    row_moved: bool,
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

    pub(super) fn retry(&self) -> bool {
        self.stuck
    }

    pub(super) fn status(&self) -> String {
        let row = if self.row == 0 {
            "定位左上角".to_owned()
        } else {
            format!("第 {} 行", self.row)
        };
        format!("{row}，累计拖动 {} 次", self.swipes)
    }

    pub(super) fn advance(&mut self, view: String) -> Result<Option<Drag>, String> {
        use Drag::*;
        if !similar(&view, &view) {
            return Err("地图画面指纹异常，无法判断移动".into());
        }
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
                            self.row = 1;
                            Right
                        }
                        Right | Left => {
                            if self.horizontal && !self.row_moved {
                                return Err("本行未确认横向移动，无法判断是否扫到对侧边界".into());
                            }
                            Down
                        }
                        Down => {
                            if !self.horizontal && !self.vertical {
                                return Err("四个方向均未确认地图移动，无法判断是否覆盖全图".into());
                            }
                            if self.vertical && self.row == 1 {
                                return Err("向上定位后无法向下移动，地图扫描未完成".into());
                            }
                            return Ok(None);
                        }
                        _ => unreachable!(),
                    };
                    self.direction = Some(dir);
                } else {
                    self.stuck = true;
                }
            } else {
                self.stuck = false;
                match last {
                    Right | Left => {
                        self.horizontal = true;
                        self.row_moved = self.row > 0;
                    }
                    Up | Down => self.vertical = true,
                    _ => unreachable!(),
                }
                if last == Down {
                    self.row += 1;
                    self.row_moved = false;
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
