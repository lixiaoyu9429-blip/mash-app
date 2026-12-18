//! Per-run navigation. Only the engine issues input; this module is replayable.
use super::scan::{stable, Drag, ListScan, Sweep};
use crate::screen::{FreeRow, MapNode, QuestFrame, QuestPage, Screen};
use std::collections::{BTreeSet, HashSet};
use std::time::{Duration, Instant};

const RETURN_TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Debug, PartialEq)]
pub(super) enum Step {
    Delegate,
    Inspect,
    Wait,
    Open(String, f64, f64),
    Enter(String, f64),
    Scroll(Drag),
    Close,
    CheckStart(String),
    Reward(f64),
    EndRepeat,
    Settled(String, Resume),
    Finish,
    Verified(String),
    NoAp,
}

// One-shot continuation of the just-verified frame pair. Never keep a
// coordinate on the plan or carry it over to another polling iteration.
#[derive(Debug, PartialEq)]
pub(super) enum Resume {
    Recheck,
    Reenter(FreeRow),
    Close,
    Verified(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    // Ordinary CN battle: watch for a non-repeat settlement exit only.
    Plain,
    Map,
    CheckingStart,
    Opening,
    List,
    Closing,
    Departing,
    InQuest,
    Returning,
}

#[derive(Default)]
struct Exit {
    saw_loot: bool,
    reward: bool,
    repeat_closed: bool,
    started: Option<Instant>,
    last_issue: Option<String>,
}

pub(super) struct Plan {
    ordinary: bool,
    limit: Option<usize>,
    target: Option<(String, String)>,
    phase: Phase,
    chapter: Option<String>,
    place: String,
    visited: HashSet<String>,
    recheck: HashSet<String>,
    // Survey stores label identities only, never off-screen tap coordinates.
    survey: Option<BTreeSet<String>>,
    attempted: HashSet<(String, String, u8)>,
    confirmed: std::collections::HashMap<(String, String), u8>,
    pending: Option<(String, u8)>,
    previous: Option<QuestPage>,
    last_id: u64,
    waiting: u32,
    exit: Exit,
    list: ListScan,
    sweep: Sweep,
    battle_seen: bool,
}

impl Plan {
    pub(super) fn new(ordinary: bool) -> Self {
        Self {
            ordinary,
            limit: None,
            target: None,
            phase: if ordinary { Phase::Plain } else { Phase::Map },
            chapter: None,
            place: String::new(),
            visited: HashSet::new(),
            recheck: HashSet::new(),
            survey: None,
            attempted: HashSet::new(),
            confirmed: Default::default(),
            pending: None,
            previous: None,
            last_id: 0,
            waiting: 0,
            exit: Exit::default(),
            list: ListScan::default(),
            sweep: Sweep::default(),
            battle_seen: false,
        }
    }

    pub(super) fn survey() -> Self {
        Self {
            survey: Some(BTreeSet::new()),
            ..Self::new(false)
        }
    }

    pub(super) fn scan_status(&self) -> String {
        match &self.survey {
            Some(labels) => format!(
                "{}，已发现 {} 个带数字标记的地点",
                self.sweep.status(),
                labels.len()
            ),
            None => self.sweep.status(),
        }
    }

    pub(super) fn finish_message(&self) -> String {
        let status = self.scan_status();
        if let Some(labels) = &self.survey {
            let names = labels.iter().cloned().collect::<Vec<_>>().join("、");
            let detail = if names.is_empty() {
                "未发现数字标记"
            } else {
                &names
            };
            format!("地图扫描结束，{status}。{detail}。未打开地点或核实关卡类型")
        } else {
            format!("本轮地图扫描结束，{status}，未再发现可确认的首通目标")
        }
    }

    pub(super) fn retry_drag(&self) -> bool {
        self.sweep.retry()
    }

    pub(super) fn with_limit(mut self, limit: Option<usize>) -> Self {
        self.limit = limit;
        self
    }

    // Count only quests that this run has actually finished, never completed
    // rows merely seen on the map. Retain the final target until map verification.
    fn record_progress(&mut self, name: &str, progress: u8) {
        self.confirmed
            .insert((self.place.clone(), name.to_owned()), progress);
        if progress == 3 {
            // A clear can unlock a new card at a previously checked place.
            // Keep the attempt ledger and confirmed progress across passes.
            self.recheck.clone_from(&self.visited);
            self.sweep.recentered();
            let count = self.confirmed.values().filter(|p| **p == 3).count();
            if self.limit.is_none_or(|max| count < max) {
                self.target = None;
            }
        }
    }

    // A single quest can require several independent battles. Keep the
    // original place and row pinned even when the card order changes.
    fn cleared_target(&self) -> Option<&str> {
        let key = self.target.as_ref()?;
        (self.confirmed.get(key) == Some(&3)).then_some(key.1.as_str())
    }

    fn transition(&mut self, phase: Phase) {
        self.phase = phase;
        self.waiting = 0;
        self.previous = None;
    }

    // Full-frame OCR can take seconds per poll. Bound the entire return,
    // including the reward prompt, and reject late results before any tap.
    fn check_return_time(&self) -> Result<(), String> {
        if self.phase == Phase::Returning
            && self
                .exit
                .started
                .is_some_and(|t| t.elapsed() >= RETURN_TIMEOUT)
        {
            let reason = self
                .exit
                .last_issue
                .as_deref()
                .unwrap_or("未确认稳定的地图或列表");
            return Err(format!(
                "战后回图等待超过 {} 秒（{}），{reason}",
                RETURN_TIMEOUT.as_secs(),
                self.place
            ));
        }
        Ok(())
    }

    pub(super) fn return_issue(&self) -> Option<&str> {
        if self.phase == Phase::Returning && !self.ordinary && self.waiting == 4 {
            self.exit.last_issue.as_deref()
        } else {
            None
        }
    }

    fn wait(&mut self, reason: &str) -> Result<Step, String> {
        self.waiting += 1;
        let limit = match self.phase {
            Phase::Departing => 36,
            // Loot fades out before the first-clear prompt animates in.
            // A candidate on the last poll gets one more frame to agree.
            // Do not reset the counter on changing candidates.
            Phase::Returning => 36 + u32::from(self.previous.is_some()),
            _ => 12,
        };
        if self.waiting >= limit {
            let location = if self.place.is_empty() {
                String::new()
            } else {
                format!("（{}）", self.place)
            };
            return Err(format!("{:?} 等待超时，{reason}{location}", self.phase));
        }
        Ok(Step::Wait)
    }

    pub(super) fn route(&mut self, screen: Screen) -> Result<Step, String> {
        use Phase::*;
        use Screen::*;
        self.check_return_time()?;
        if screen != Unknown {
            self.previous = None;
        }
        if self.ordinary {
            // A regular repeat prompt is still owned by the standard handler.
            match screen {
                BattleResultLoot | BattleResultFriendRequest => {
                    if self.phase != Returning {
                        self.exit = Exit::default();
                        self.transition(Returning);
                    }
                    self.exit.saw_loot = true;
                }
                Unknown if self.phase == Returning => return Ok(Step::Inspect),
                Unknown => {}
                _ => self.transition(Plain),
            }
            return Ok(Step::Delegate);
        }
        match (self.phase, screen) {
            (Map | CheckingStart | Opening | Closing | List | Returning, Unknown) => {
                Ok(Step::Inspect)
            }
            (Departing, Unknown) => self.wait("未进入助战页"),
            (Departing, SupportSelect) => {
                self.transition(InQuest);
                Ok(Step::Delegate)
            }
            (Departing | InQuest, APRecovery) => Ok(Step::NoAp),
            (
                InQuest,
                SupportSelect | TeamConfirm | TeamChange | OwnedGrandCePopup | ServantSelect,
            ) if !self.battle_seen => Ok(Step::Delegate),
            (InQuest, Battle | Attack) => {
                self.battle_seen = true;
                Ok(Step::Delegate)
            }
            (InQuest, Unknown) => Ok(Step::Delegate),
            (InQuest, BattleResultBond | BattleResultExp) if self.battle_seen => Ok(Step::Delegate),
            (InQuest, BattleResultLoot) if self.battle_seen => {
                self.exit.started = Some(Instant::now());
                self.exit.saw_loot = true;
                self.transition(Returning);
                Ok(Step::Delegate)
            }
            (Returning, BattleResultLoot | BattleResultFriendRequest) if !self.exit.reward => {
                Ok(Step::Delegate)
            }
            (Returning, BattleResultContinue) if !self.exit.reward => {
                if self.exit.repeat_closed {
                    self.wait("结束连续出击后画面未切换")
                } else {
                    self.exit.repeat_closed = true;
                    Ok(Step::EndRepeat)
                }
            }
            _ => Err(format!(
                "自由本 {:?} 阶段出现非预期画面 {screen:?}",
                self.phase
            )),
        }
    }

    pub(super) fn observe(&mut self, frame: QuestFrame) -> Result<Step, String> {
        use QuestPage::*;
        self.check_return_time()?;
        if frame.frame_id <= self.last_id {
            self.previous = None;
            return self.wait("视频帧未更新");
        }
        self.last_id = frame.frame_id;
        if let Unknown { reason } = frame.page {
            if self.phase == Phase::Returning {
                self.exit.last_issue = Some(reason.clone());
            }
            self.previous = None;
            return self.wait(&reason);
        }
        if !self
            .previous
            .as_ref()
            .is_some_and(|p| stable(p, &frame.page))
        {
            self.previous = Some(frame.page);
            return self.wait("等待两帧一致的识别结果");
        }
        self.previous = None;
        if self.survey.is_some() && !matches!(frame.page, Map { .. }) {
            return Err("仅扫描地图需要从章节大地图启动，请先关闭地点列表或弹窗".into());
        }
        if let Reward { y } = frame.page {
            if self.phase != Phase::Returning || !self.exit.saw_loot || !(0.85..0.98).contains(&y) {
                return Err("非结算阶段或异常奖励按钮".into());
            }
            if self.exit.reward {
                return self.wait("奖励页未退出，不再点击");
            }
            self.exit.reward = true;
            self.waiting = 0;
            return Ok(Step::Reward(y));
        }
        if self.ordinary {
            // Match the ordinary battle's one settlement, never start a map scan.
            return Ok(Step::Settled(
                "已确认返回地图，结束当前任务".into(),
                Resume::Recheck,
            ));
        }
        let chapter = match &frame.page {
            Map { chapter, .. } | Detail { chapter, .. } => chapter,
            _ => unreachable!(),
        };
        if chapter.is_empty() {
            return Err("章节标题为空，禁止跨章节操作".into());
        }
        let starting = self.chapter.is_none() && self.phase == Phase::Map;
        let expected = self.chapter.get_or_insert_with(|| chapter.clone());
        if expected != chapter {
            return Err(format!(
                "章节标题改变，期望「{expected}」，实际「{chapter}」，禁止跨章节操作"
            ));
        }
        match frame.page {
            Map { view, nodes, .. } => self.map(view, nodes),
            Detail {
                place,
                view,
                top,
                bottom,
                rows,
                ..
            } => {
                if starting {
                    return self.start_from_list(place, &rows);
                }
                if self.place.is_empty() {
                    return Err("地图扫描时意外出现地点列表，停止操作".into());
                }
                if place != self.place {
                    return Err(format!("地点不符，期望「{}」，实际「{place}」", self.place));
                }
                self.detail(view, top, bottom, rows)
            }
            _ => unreachable!(),
        }
    }

    // An already open list provides an identity only. Never use its tap
    // coordinates or credit a battle before re-opening it from the map.
    fn start_from_list(&mut self, place: String, rows: &[FreeRow]) -> Result<Step, String> {
        let mut names = HashSet::new();
        if place.is_empty()
            || rows
                .iter()
                .any(|r| r.name.is_empty() || !names.insert(&r.name))
        {
            return Err("启动时无法唯一确认地点和关卡名".into());
        }
        let row = rows
            .iter()
            .find(|r| r.progress < 3)
            .ok_or("当前列表未看到可核对的未首通自由本，请返回章节大地图启动")?;
        let key = (place.clone(), row.name.clone());
        self.confirmed.insert(key.clone(), row.progress);
        self.target = Some(key);
        self.place = place.clone();
        self.transition(Phase::CheckingStart);
        Ok(Step::CheckStart(place))
    }

    fn open(&mut self, node: &MapNode) -> Result<Step, String> {
        if node.name.is_empty()
            || !(0.08..0.96).contains(&node.x)
            || !(0.12..0.86).contains(&node.y)
        {
            return Err("地图地点或点击位置异常".into());
        }
        self.place = node.name.clone();
        self.transition(Phase::Opening);
        self.list = ListScan::default();
        self.sweep.recentered();
        Ok(Step::Open(node.name.clone(), node.x, node.y))
    }

    fn map(&mut self, view: String, nodes: Vec<MapNode>) -> Result<Step, String> {
        use Phase::*;
        match self.phase {
            CheckingStart => {
                let mut same = nodes.iter().filter(|node| node.name == self.place);
                let node = same.next().ok_or_else(|| {
                    format!(
                        "回到地图后未找到带数字提示的原地点「{}」，停止操作",
                        self.place
                    )
                })?;
                if same.next().is_some() {
                    return Err(format!("地图上有多个「{}」，无法确认原地点", self.place));
                }
                return self.open(node);
            }
            Opening => return self.wait("点击地点后未见对应列表"),
            Closing => {
                self.recheck.remove(&self.place);
                self.visited.insert(std::mem::take(&mut self.place));
                self.transition(Map);
            }
            Returning => {
                if self.exit.reward {
                    // Final reward and a stable map suffice. If the badge remains
                    // (another quest), inspect it again with the attempt ledger.
                    let (name, _) = self.pending.take().ok_or("缺少待确认的自由本")?;
                    self.record_progress(&name, 3);
                    self.transition(Map);
                    let resume = match self.cleared_target() {
                        Some(target) => Resume::Verified(target.to_owned()),
                        None => Resume::Recheck,
                    };
                    return Ok(Step::Settled(
                        format!("「{name}」已领取奖励并返回地图"),
                        resume,
                    ));
                }
                // Some stages return to the bare map. Open only the SAME place
                // and verify progress before recording a round or entering again.
                let node = nodes
                    .iter()
                    .find(|n| n.name == self.place)
                    .ok_or("返回地图后未看到原地点，无法核实首次报酬")?;
                return self.open(node);
            }
            Map => {}
            _ => return Err("地点列表意外关闭".into()),
        }
        if let Some(name) = self.cleared_target() {
            return Ok(Step::Verified(name.to_owned()));
        }
        if self.target.is_some() {
            return Err("当前关卡尚未确认首通，禁止切换地点".into());
        }
        if let Some(labels) = &mut self.survey {
            labels.extend(nodes.iter().map(|node| node.name.clone()));
            if labels.len() > 80 {
                return Err("地图标记数量异常，扫描已停止".into());
            }
        } else if let Some(node) = nodes.iter().find(|n| !self.visited.contains(&n.name)) {
            if self.visited.len() >= 80 {
                return Err("地图地点数达到安全上限".into());
            }
            return self.open(node);
        } else if let Some(node) = nodes.iter().find(|n| self.recheck.contains(&n.name)) {
            return self.open(node);
        }
        self.waiting = 0;
        Ok(self.sweep.advance(view)?.map_or(Step::Finish, Step::Scroll))
    }

    fn detail(
        &mut self,
        view: String,
        top: bool,
        bottom: bool,
        rows: Vec<FreeRow>,
    ) -> Result<Step, String> {
        use Phase::*;
        match self.phase {
            Closing | CheckingStart => return self.wait("关闭地点后没有返回地图"),
            Opening | Returning => {
                self.list = ListScan::default();
                self.transition(List);
            }
            List => {}
            _ => return Err("在非预期阶段看到地点列表，停止操作".into()),
        }
        self.waiting = 0;
        let mut names = HashSet::new();
        if rows.iter().any(|row| !names.insert(&row.name)) {
            return Err("同一地点出现同名自由本，无法确认进度".into());
        }
        // The game can restore a scrolled list after combat. Look for the exact
        // row first, otherwise seek the top and search with overlap.
        if let Some((name, before)) = &self.pending {
            if let Some(row) = rows.iter().find(|r| &r.name == name) {
                if row.progress <= *before
                    || row.progress > 3
                    || (self.exit.reward && row.progress != 3)
                {
                    return Err(format!("「{name}」进度未推进或奖励冲突，停止重入"));
                }
                let note = if row.progress == 3 {
                    "已首通"
                } else {
                    "进度已推进"
                };
                let message = format!("已返回「{}」，「{name}」{note}", self.place);
                self.record_progress(&row.name, row.progress);
                self.pending = None;
                self.list = ListScan::default();
                // Both frames matched the place, full set of rows, progress and
                // scroll bounds. A different quest still needs its own fresh pair.
                let resume = if row.progress < 3 {
                    Resume::Reenter(row.clone())
                } else if self.cleared_target().is_some()
                    || (top && bottom && rows.iter().all(|r| r.progress == 3))
                {
                    Resume::Close
                } else {
                    Resume::Recheck
                };
                return Ok(Step::Settled(message, resume));
            }
        }
        if let Some(name) = self.cleared_target() {
            if rows.iter().any(|r| r.name == name && r.progress != 3) {
                return Err("已首通的关卡进度发生变化".into());
            }
            self.transition(Closing);
            return Ok(Step::Close);
        }
        let scanning = self.list.start(top);
        if self.pending.is_none() {
            // A verified, fully visible row can be re-entered at its NEW y,
            // even when the game restores the middle of a scrolled list.
            let candidate = if let Some((place, name)) = &self.target {
                if place != &self.place {
                    return Err("首通地点改变".into());
                }
                rows.iter().find(|row| &row.name == name)
            } else if scanning {
                rows.iter().find(|row| row.progress < 3)
            } else {
                None
            };
            if let Some(row) = candidate {
                return self.enter(row);
            }
        }
        if scanning && bottom {
            if self.pending.is_some() || self.target.is_some() {
                return Err("已返回地点，但未找到原自由本，无法确认进度".into());
            }
            self.transition(Closing);
            return Ok(Step::Close);
        }
        Ok(Step::Scroll(self.list.scroll(view)?))
    }

    pub(super) fn resume(&mut self, resume: Resume) -> Result<Step, String> {
        match resume {
            Resume::Recheck => Ok(Step::Wait),
            Resume::Verified(name) => Ok(Step::Verified(name)),
            Resume::Close => {
                self.transition(Phase::Closing);
                Ok(Step::Close)
            }
            Resume::Reenter(row) => self.enter(&row),
        }
    }

    fn enter(&mut self, row: &FreeRow) -> Result<Step, String> {
        if self
            .target
            .as_ref()
            .is_some_and(|(place, name)| place != &self.place || name != &row.name)
        {
            return Err("当前自由本与已锁定的关卡不符".into());
        }
        if row.progress >= 3 {
            return Err("未确认出击的关卡进度发生变化".into());
        }
        if row.name.is_empty() || !(0.23..0.75).contains(&row.y) {
            return Err("自由本名称或卡片位置异常".into());
        }
        if self
            .confirmed
            .get(&(self.place.clone(), row.name.clone()))
            .is_some_and(|progress| *progress != row.progress)
        {
            return Err("已确认的关卡进度发生变化，停止重入".into());
        }
        let key = (self.place.clone(), row.name.clone(), row.progress);
        let budget = self.limit.map_or(240, |count| count * 3);
        if self.attempted.len() >= budget || !self.attempted.insert(key) {
            return Err("重复的自由本进度或已达到出击上限".into());
        }
        if self.target.is_none() {
            self.target = Some((self.place.clone(), row.name.clone()));
        }
        self.pending = Some((row.name.clone(), row.progress));
        self.exit = Exit::default();
        self.battle_seen = false;
        self.transition(Phase::Departing);
        Ok(Step::Enter(row.name.clone(), row.y))
    }
}

#[cfg(test)]
mod timeout_tests {
    use super::*;

    #[test]
    fn expired_return_rejects_a_late_reward_and_does_not_reset_on_new_frames() {
        let mut plan = Plan::new(false);
        plan.phase = Phase::InQuest;
        plan.battle_seen = true;
        plan.place = "特别航路".to_owned();
        assert_eq!(plan.route(Screen::BattleResultLoot), Ok(Step::Delegate));
        let start = plan.exit.started.unwrap();
        for id in 1..=4 {
            assert_eq!(
                plan.observe(QuestFrame {
                    frame_id: id,
                    page: QuestPage::Unknown {
                        reason: "章节编号不清".into()
                    },
                }),
                Ok(Step::Wait)
            );
        }
        assert_eq!(plan.return_issue(), Some("章节编号不清"));
        let page = QuestPage::Reward { y: 0.91 };
        assert_eq!(
            plan.observe(QuestFrame {
                frame_id: 5,
                page: page.clone()
            }),
            Ok(Step::Wait)
        );
        assert_eq!(plan.exit.started, Some(start));
        plan.exit.started = Some(start - RETURN_TIMEOUT);
        let err = plan.observe(QuestFrame { frame_id: 6, page }).unwrap_err();
        assert!(err.contains("特别航路") && err.contains("章节编号不清"));
        assert!(!plan.exit.reward);
        assert_eq!(plan.route(Screen::BattleResultContinue), Err(err));
    }
}
