//! CN chapter navigation and the ordinary battle's non-repeat exit.
//! Never let an unrecognized map fall through to the generic popup tap.
use super::*;
use plan::{Plan, Step};

mod plan;
mod scan;
#[cfg(test)]
mod tests;

pub(super) struct Chapter(Plan);

impl Chapter {
    pub(super) fn survey() -> Self {
        Self(Plan::survey())
    }

    pub(super) fn new(ordinary: bool, limit: Option<usize>) -> Self {
        Self(Plan::new(ordinary).with_limit(limit))
    }
}

impl Runner {
    pub(super) fn handle_chapter_screen(&mut self, screen: Screen) -> AutomationResult<bool> {
        let Some(mut chapter) = self.chapter.take() else {
            return Ok(false);
        };
        let tag = if self.config.free_quest {
            "FreeQuest"
        } else {
            "BattleResult"
        };
        let decision = chapter.0.route(screen);
        let decision = match decision {
            Ok(Step::Inspect) => {
                let frame = self.sidecar().inspect_free_quest()?;
                let step = chapter.0.observe(frame);
                if matches!(step, Ok(Step::Wait)) {
                    if let Some(issue) = chapter.0.return_issue() {
                        self.emit(tag, &format!("正在核对战后画面，{issue}，暂不点击"));
                    }
                }
                step
            }
            other => other,
        };
        // Count the round before deciding whether another input is allowed.
        // A stop request during accounting or slow I/O must not start a new fight.
        let decision = match decision {
            Ok(Step::Settled(message, resume)) if !self.is_cancelled() => {
                let confirmed = Instant::now();
                self.emit(tag, &message);
                self.record_quest_battle_completion();
                self.settlement = Settlement::default();
                if !self.config.free_quest || self.should_stop_after_current() {
                    self.run
                        .finish_after_settlement(self.should_stop_after_current());
                    Ok(Step::Wait)
                } else if self.is_cancelled() || confirmed.elapsed() >= POLL_INTERVAL {
                    Ok(Step::Wait)
                } else {
                    chapter.0.resume(resume)
                }
            }
            Ok(Step::Settled(..)) => Ok(Step::Wait),
            other => other,
        };
        self.chapter = Some(chapter);
        let step = decision.map_err(|reason| format!("国服地图识别停止，{reason}"))?;
        if self.is_cancelled() {
            return Ok(true);
        }
        match step {
            Step::Delegate => return Ok(false),
            Step::Inspect | Step::Settled(..) => unreachable!(),
            Step::Wait => return Ok(true),
            Step::Verified(name) => {
                self.emit(
                    tag,
                    &format!("已确认「{name}」首通并返回章节地图，达到本次首通目标"),
                );
                self.run
                    .finish_after_settlement(self.should_stop_after_current());
            }
            Step::Finish => {
                self.emit(tag, &self.chapter.as_ref().unwrap().0.finish_message());
                self.run
                    .finish_after_settlement(self.should_stop_after_current());
            }
            Step::NoAp => {
                self.emit(tag, "行动力不足，未使用恢复道具");
                self.run.finish_with_reason(BattleStopReason::ApUnavailable);
            }
            Step::Reward(y) => {
                self.emit(tag, "已确认获得奖励及继续提示");
                self.tap_at(tag, Point::new(0.5, y));
            }
            Step::EndRepeat => {
                self.emit(tag, "结束连续出击，返回原地图检查进度");
                self.tap_at(tag, BATTLE_RESULT_CONTINUE_STOP);
            }
            _ if self.should_stop_after_current() => self.run.finish_after_settlement(true),
            Step::Open(name, x, y) => {
                self.emit(tag, &format!("检查地点「{name}」"));
                self.tap_at(tag, Point::new(x, y));
            }
            Step::Enter(name, y) => {
                self.emit(tag, &format!("进入未首通自由本「{name}」"));
                self.tap_at(tag, Point::new(0.715, y));
            }
            Step::CheckStart(place) => {
                self.emit(
                    tag,
                    &format!("从「{place}」列表启动，先关闭列表并在地图核对原地点"),
                );
                self.tap_at(tag, Point::new(0.082, 0.057));
            }
            Step::Close => {
                self.emit(tag, "地点检查完毕，关闭列表并核对地图");
                self.tap_at(tag, Point::new(0.082, 0.057));
            }
            Step::Scroll(drag) => {
                use scan::Drag::*;
                let plan = &self.chapter.as_ref().unwrap().0;
                let retry = plan.retry_drag();
                let direction = match drag {
                    Left => "左",
                    Right => "右",
                    Up => "上",
                    Down => "下",
                    ListTop | ListNext => "",
                };
                if !direction.is_empty() {
                    let action = if retry {
                        "换位置再次探边"
                    } else {
                        "移动视野"
                    };
                    self.emit(
                        tag,
                        &format!("{}，向{direction}{action}", plan.scan_status()),
                    );
                }
                let (x, y, tx, ty) = drag.gesture(retry);
                self.swipe_with_settle_at(tag, Point::new(x, y), Point::new(tx, ty), 520, 300);
            }
        }
        Ok(true)
    }
}
