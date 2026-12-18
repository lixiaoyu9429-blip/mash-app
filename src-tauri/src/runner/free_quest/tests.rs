use super::plan::{Plan, Step};
use super::scan::{Drag, Sweep};
use crate::screen::{FreeRow, MapNode, QuestFrame, QuestPage, Screen::*};

struct Replay(Plan, u64);

fn map(names: &[&str], x: f64) -> QuestPage {
    QuestPage::Map {
        chapter: "冬木".into(),
        view: "a".repeat(128),
        nodes: names
            .iter()
            .enumerate()
            .map(|(i, n)| MapNode {
                name: n.to_string(),
                x: x + i as f64 * 0.1,
                y: 0.45,
            })
            .collect(),
    }
}

fn list(name: &str, progress: Option<u8>) -> QuestPage {
    QuestPage::Detail {
        chapter: "冬木".into(),
        place: name.into(),
        view: "1".repeat(128),
        top: true,
        bottom: true,
        rows: progress
            .into_iter()
            .map(|progress| FreeRow {
                name: "宅邸残迹".into(),
                progress,
                y: 0.26,
            })
            .collect(),
    }
}

impl Replay {
    fn frame(&mut self, page: QuestPage) -> Result<Step, String> {
        assert_eq!(self.0.route(Unknown)?, Step::Inspect);
        self.1 += 1;
        self.0.observe(QuestFrame {
            page,
            frame_id: self.1,
        })
    }

    fn pair(&mut self, page: QuestPage) -> Result<Step, String> {
        assert_eq!(self.frame(page.clone())?, Step::Wait);
        self.frame(page)
    }

    fn started() -> Self {
        let mut r = Self(Plan::new(false), 0);
        assert!(matches!(r.pair(map(&["甲"], 0.3)), Ok(Step::Open(..))));
        assert!(matches!(r.pair(list("甲", Some(0))), Ok(Step::Enter(..))));
        r
    }

    fn win(&mut self) {
        for screen in [
            SupportSelect,
            TeamConfirm,
            Battle,
            Attack,
            Unknown,
            BattleResultBond,
            BattleResultExp,
            BattleResultLoot,
            BattleResultFriendRequest,
        ] {
            assert_eq!(self.0.route(screen), Ok(Step::Delegate));
        }
    }
}

#[test]
fn three_stages_each_require_a_fresh_departure_and_verified_progress() {
    let mut r = Replay::started();
    for progress in 1..=3 {
        r.win();
        if progress == 3 {
            assert_eq!(r.pair(QuestPage::Reward { y: 0.9 }), Ok(Step::Reward(0.9)));
        }
        assert!(matches!(
            r.pair(list("甲", Some(progress))),
            Ok(Step::Settled(..))
        ));
        let step = r.pair(list("甲", Some(progress))).unwrap();
        if progress == 3 {
            assert_eq!(step, Step::Close);
        } else {
            assert!(matches!(step, Step::Enter(..)));
        }
    }
    assert_eq!(
        r.pair(map(&["甲", "乙"], 0.5)),
        Ok(Step::Open("乙".into(), 0.6, 0.45))
    );
}

#[test]
fn cleared_and_non_free_badges_are_retired_after_close_even_if_camera_moves() {
    let mut r = Replay(Plan::new(false), 0);
    assert!(matches!(
        r.pair(map(&["甲", "乙"], 0.3)),
        Ok(Step::Open(..))
    ));
    assert_eq!(r.pair(list("甲", None)), Ok(Step::Close));
    assert_eq!(r.pair(list("甲", None)), Ok(Step::Wait));
    assert_eq!(
        r.pair(map(&["甲", "乙"], 0.5)),
        Ok(Step::Open("乙".into(), 0.6, 0.45))
    );
    assert_eq!(r.pair(list("乙", Some(3))), Ok(Step::Close));
    assert_eq!(
        r.pair(map(&["乙", "甲"], 0.2)),
        Ok(Step::Scroll(Drag::Left))
    );
}

#[test]
fn ordinary_cn_fallback_uses_two_map_frames_then_settles_without_a_tap() {
    let mut r = Replay(Plan::new(true), 0);
    assert_eq!(r.0.route(Unknown), Ok(Step::Delegate));
    assert_eq!(r.0.route(BattleResultLoot), Ok(Step::Delegate));
    assert!(matches!(r.pair(list("甲", Some(3))), Ok(Step::Settled(..))));
    let mut ordinary = Plan::new(true);
    ordinary.route(BattleResultLoot).unwrap();
    assert_eq!(ordinary.route(BattleResultContinue), Ok(Step::Delegate));
    assert_eq!(ordinary.route(Unknown), Ok(Step::Delegate));
}

#[test]
fn bare_map_without_reward_reopens_only_the_original_place() {
    let mut r = Replay::started();
    r.win();
    assert_eq!(
        r.pair(map(&["乙", "甲"], 0.5)),
        Ok(Step::Open("甲".into(), 0.6, 0.45))
    );
    assert!(matches!(r.pair(list("甲", Some(1))), Ok(Step::Settled(..))));
    let mut r = Replay::started();
    r.win();
    assert!(r.pair(map(&["乙"], 0.5)).is_err());
}

#[test]
fn repeat_is_closed_once_and_an_unchanged_reward_is_not_retapped() {
    let mut r = Replay::started();
    r.win();
    assert_eq!(r.0.route(BattleResultContinue), Ok(Step::EndRepeat));
    assert_eq!(r.0.route(BattleResultContinue), Ok(Step::Wait));
    assert_eq!(r.pair(QuestPage::Reward { y: 0.9 }), Ok(Step::Reward(0.9)));
    assert_eq!(r.pair(QuestPage::Reward { y: 0.9 }), Ok(Step::Wait));
    assert!(matches!(r.pair(map(&["乙"], 0.2)), Ok(Step::Settled(..))));
}

#[test]
fn no_unchanged_progress_reentry_and_no_premature_success() {
    let mut r = Replay::started();
    r.win();
    assert!(r.pair(list("甲", Some(0))).is_err());
    let mut r = Replay::started();
    assert!(r.0.route(BattleResultLoot).is_err());
    let mut r = Replay::started();
    assert_eq!(r.0.route(APRecovery), Ok(Step::NoAp));
    assert!(Plan::new(false).route(SupportSelect).is_err());
    assert!(Plan::new(false).route(RankUpQuest).is_err());
    assert!(Plan::new(false).route(InterludeList).is_err());
}

#[test]
fn late_first_clear_reward_needs_two_fresh_frames_and_only_one_tap() {
    for ordinary in [false, true] {
        let mut r = if ordinary {
            let mut r = Replay(Plan::new(true), 0);
            assert_eq!(r.0.route(BattleResultLoot), Ok(Step::Delegate));
            r
        } else {
            let mut r = Replay::started();
            r.win();
            r
        };
        // The animation can consume eleven polls before the prompt appears.
        for _ in 0..11 {
            assert_eq!(
                r.frame(QuestPage::Unknown {
                    reason: "奖励动画".into()
                }),
                Ok(Step::Wait)
            );
        }
        let reward = QuestPage::Reward { y: 0.9 };
        assert_eq!(r.frame(reward.clone()), Ok(Step::Wait));
        assert_eq!(r.frame(reward.clone()), Ok(Step::Reward(0.9)));
        assert_eq!(r.pair(reward), Ok(Step::Wait));
        assert!(matches!(r.pair(list("甲", Some(3))), Ok(Step::Settled(..))));
    }
}

#[test]
fn returning_allows_one_final_confirmation_but_never_unbounded_retries() {
    for confirm in [true, false] {
        let mut r = Replay::started();
        r.win();
        for _ in 0..35 {
            assert_eq!(
                r.frame(QuestPage::Unknown {
                    reason: "过渡".into()
                }),
                Ok(Step::Wait)
            );
        }
        assert_eq!(r.frame(QuestPage::Reward { y: 0.9 }), Ok(Step::Wait));
        if confirm {
            assert_eq!(r.frame(QuestPage::Reward { y: 0.9 }), Ok(Step::Reward(0.9)));
        } else {
            assert!(r.frame(list("甲", Some(1))).is_err());
        }
    }
}

#[test]
fn repeated_frames_unconfirmed_pages_and_missing_support_are_bounded() {
    let mut r = Replay::started();
    for _ in 1..36 {
        assert_eq!(r.0.route(Unknown), Ok(Step::Wait));
    }
    assert!(r.0.route(Unknown).is_err());
    let mut r = Replay::started();
    r.win();
    for id in 1..36 {
        let page = QuestPage::Unknown {
            reason: "动画或遮挡".into(),
        };
        assert_eq!(
            r.0.observe(QuestFrame {
                frame_id: 4 + id,
                page
            }),
            Ok(Step::Wait)
        );
    }
    assert!(r
        .0
        .observe(QuestFrame {
            frame_id: 40,
            page: QuestPage::Unknown {
                reason: "动画或遮挡".into()
            }
        })
        .is_err());
    let mut plan = Plan::new(false);
    for _ in 1..12 {
        assert_eq!(
            plan.observe(QuestFrame {
                frame_id: 1,
                page: map(&["甲"], 0.3)
            }),
            Ok(Step::Wait)
        );
    }
    assert!(plan
        .observe(QuestFrame {
            frame_id: 1,
            page: map(&["甲"], 0.3)
        })
        .is_err());
}

#[test]
fn different_location_chapter_or_early_reward_is_not_actionable() {
    let mut r = Replay(Plan::new(false), 0);
    assert!(r.pair(QuestPage::Reward { y: 0.9 }).is_err());
    let mut r = Replay::started();
    r.win();
    assert!(r.pair(list("乙", Some(3))).is_err());
    let mut r = Replay::started();
    r.win();
    let mut other = list("甲", Some(3));
    if let QuestPage::Detail { chapter, .. } = &mut other {
        *chapter = "其他章节".into();
    }
    assert!(r.pair(other).is_err());
}

#[test]
fn list_must_move_after_a_scroll_and_full_list_never_scrolls() {
    let mut r = Replay(Plan::new(false), 0);
    r.pair(map(&["甲"], 0.3)).unwrap();
    let mut page = list("甲", None);
    if let QuestPage::Detail { bottom, .. } = &mut page {
        *bottom = false;
    }
    assert_eq!(r.pair(page.clone()), Ok(Step::Scroll(Drag::ListNext)));
    assert!(r.pair(page).is_err());
}

#[test]
fn snake_scan_checks_edges_twice_and_reverses_after_a_row() {
    let mut sweep = Sweep::default();
    use Drag::*;
    for direction in [Left, Left, Up, Up, Right, Right, Down] {
        assert_eq!(sweep.advance("1".repeat(128)), Ok(Some(direction)));
    }
    for direction in [Left, Left, Down, Down] {
        assert_eq!(sweep.advance("e".repeat(128)), Ok(Some(direction)));
    }
    assert_eq!(sweep.advance("e".repeat(128)), Ok(None));
}

#[test]
fn wire_format_requires_frame_id_and_a_known_kind() {
    let raw = r#"{"frameId":10,"kind":"detail","chapter":"冬木","place":"甲","top":true,"bottom":true,"rows":[{"name":"宅邸残迹","progress":1,"y":0.25}],"view":"a"}"#;
    assert!(serde_json::from_str::<QuestFrame>(raw).is_ok());
    assert!(serde_json::from_str::<QuestFrame>(r#"{"kind":"reward","y":0.9}"#).is_err());
    assert!(serde_json::from_str::<QuestFrame>(r#"{"frameId":5,"kind":"popup"}"#).is_err());
}

#[test]
fn stale_row_cannot_reenter_a_confirmed_clear() {
    let mut r = Replay::started();
    r.win();
    assert!(matches!(r.pair(list("甲", Some(3))), Ok(Step::Settled(..))));
    assert!(r.pair(list("甲", Some(2))).is_err());
}

#[test]
fn single_quest_pins_the_name_across_reordering_and_stops_on_the_map() {
    let mut r = Replay(Plan::new(false).with_limit(Some(1)), 0);
    assert!(matches!(
        r.pair(map(&["甲", "乙"], 0.3)),
        Ok(Step::Open(..))
    ));
    assert!(matches!(r.pair(list("甲", Some(0))), Ok(Step::Enter(..))));
    for progress in 1..=3 {
        r.win();
        let mut page = list("甲", Some(progress));
        if let QuestPage::Detail { rows, .. } = &mut page {
            rows.insert(
                0,
                FreeRow {
                    name: "另一关".into(),
                    progress: 0,
                    y: 0.53,
                },
            );
        }
        assert!(matches!(r.pair(page.clone()), Ok(Step::Settled(..))));
        let next = r.pair(page).unwrap();
        if progress == 3 {
            assert_eq!(next, Step::Close);
        } else {
            assert_eq!(next, Step::Enter("宅邸残迹".into(), 0.26));
        }
    }
    assert_eq!(
        r.pair(map(&["乙"], 0.4)),
        Ok(Step::Verified("宅邸残迹".into()))
    );
}

#[test]
fn single_quest_will_not_switch_targets_when_the_original_row_disappears() {
    let mut r = Replay(Plan::new(false).with_limit(Some(1)), 0);
    r.pair(map(&["甲"], 0.3)).unwrap();
    r.pair(list("甲", Some(1))).unwrap();
    r.win();
    r.pair(list("甲", Some(2))).unwrap();
    let mut other = list("甲", Some(0));
    if let QuestPage::Detail { rows, .. } = &mut other {
        rows[0].name = "另一关".into();
    }
    assert!(r.pair(other).is_err());
}

#[test]
fn single_quest_reward_then_bare_map_does_not_open_another_location() {
    let mut r = Replay(Plan::new(false).with_limit(Some(1)), 0);
    r.pair(map(&["甲"], 0.3)).unwrap();
    r.pair(list("甲", Some(2))).unwrap();
    r.win();
    assert_eq!(r.pair(QuestPage::Reward { y: 0.9 }), Ok(Step::Reward(0.9)));
    assert!(matches!(r.pair(map(&["乙"], 0.4)), Ok(Step::Settled(..))));
    assert!(matches!(r.pair(map(&["乙"], 0.4)), Ok(Step::Verified(_))));
}

#[test]
fn scrolled_progress_reenters_verified_row_without_rewinding_or_changing_target() {
    for limit in [None, Some(1), Some(2)] {
        let mut r = Replay(Plan::new(false).with_limit(limit), 0);
        r.pair(map(&["甲"], 0.3)).unwrap();
        r.pair(list("甲", Some(0))).unwrap();
        r.win();
        let mut page = list("甲", Some(1));
        if let QuestPage::Detail {
            rows, top, bottom, ..
        } = &mut page
        {
            *top = false;
            *bottom = false;
            rows[0].y = 0.3255;
            rows.insert(
                0,
                FreeRow {
                    name: "另一关".into(),
                    progress: 0,
                    y: 0.26,
                },
            );
        }
        assert!(matches!(r.pair(page.clone()), Ok(Step::Settled(..))));
        assert_eq!(r.pair(page), Ok(Step::Enter("宅邸残迹".into(), 0.3255)));
    }
}

#[test]
fn two_distinct_places_with_same_title_take_six_battles_then_stop_on_map() {
    let mut r = Replay(Plan::new(false).with_limit(Some(2)), 0);
    r.pair(map(&["已完成", "甲", "乙"], 0.2)).unwrap();
    assert_eq!(r.pair(list("已完成", Some(3))), Ok(Step::Close));
    for place in ["甲", "乙"] {
        let x = if place == "甲" { 0.25 } else { 0.4 };
        let next = r.pair(map(&["已完成", "甲", "乙", "丙"], x)).unwrap();
        assert!(matches!(next, Step::Open(ref n, ..) if n == place));
        for before in 0..3 {
            assert!(matches!(
                r.pair(list(place, Some(before))),
                Ok(Step::Enter(..))
            ));
            r.win();
            assert!(matches!(
                r.pair(list(place, Some(before + 1))),
                Ok(Step::Settled(..))
            ));
        }
        assert_eq!(r.pair(list(place, Some(3))), Ok(Step::Close));
    }
    assert!(matches!(r.pair(map(&["丙"], 0.2)), Ok(Step::Verified(_))));
}

#[test]
fn two_quests_can_share_a_place_and_finish_via_bare_map() {
    let mut r = Replay(Plan::new(false).with_limit(Some(2)), 0);
    r.pair(map(&["甲"], 0.3)).unwrap();
    r.pair(list("甲", Some(2))).unwrap();
    r.win();
    let mut page = list("甲", Some(3));
    if let QuestPage::Detail { rows, .. } = &mut page {
        rows.push(FreeRow {
            name: "下一关".into(),
            progress: 2,
            y: 0.53,
        });
    }
    assert!(matches!(r.pair(page.clone()), Ok(Step::Settled(..))));
    assert_eq!(r.pair(page), Ok(Step::Enter("下一关".into(), 0.53)));
    r.win();
    r.pair(QuestPage::Reward { y: 0.9 }).unwrap();
    assert!(matches!(r.pair(map(&["乙"], 0.4)), Ok(Step::Settled(..))));
    assert_eq!(
        r.pair(map(&["乙"], 0.4)),
        Ok(Step::Verified("下一关".into()))
    );
}

#[test]
fn continuous_modes_do_not_substitute_another_row_mid_quest() {
    for limit in [Some(2), None] {
        let mut r = Replay(Plan::new(false).with_limit(limit), 0);
        r.pair(map(&["甲"], 0.3)).unwrap();
        r.pair(list("甲", Some(0))).unwrap();
        r.win();
        r.pair(list("甲", Some(1))).unwrap();
        let mut page = list("甲", Some(0));
        if let QuestPage::Detail { rows, .. } = &mut page {
            rows[0].name = "相似关卡".into();
        }
        assert!(r.pair(page).is_err());
    }
}

#[test]
fn cannot_credit_two_matching_rows_or_change_target_on_unexpected_completion() {
    let mut r = Replay::started();
    r.win();
    let mut ambiguous = list("甲", Some(1));
    if let QuestPage::Detail { rows, .. } = &mut ambiguous {
        rows.push(FreeRow {
            name: rows[0].name.clone(),
            progress: 3,
            y: 0.53,
        });
    }
    assert!(r.pair(ambiguous).is_err());
    let mut r = Replay::started();
    r.win();
    r.pair(list("甲", Some(1))).unwrap();
    assert!(r.pair(list("甲", Some(3))).is_err());
}

#[test]
fn one_fresh_pair_can_settle_and_reenter_or_close_without_an_extra_poll() {
    for limit in [None, Some(1), Some(2)] {
        let mut r = Replay(Plan::new(false).with_limit(limit), 0);
        r.pair(map(&["甲"], 0.3)).unwrap();
        r.pair(list("甲", Some(0))).unwrap();
        for progress in 1..=3 {
            r.win();
            let mut page = list("甲", Some(progress));
            if let QuestPage::Detail { rows, top, .. } = &mut page {
                rows[0].y = 0.3255;
                *top = progress == 3;
            }
            let Step::Settled(_, resume) = r.pair(page).unwrap() else {
                panic!("expected one settlement after two fresh frames");
            };
            let step = r.0.resume(resume).unwrap();
            if progress < 3 {
                assert_eq!(step, Step::Enter("宅邸残迹".into(), 0.3255));
            } else {
                assert_eq!(step, Step::Close);
            }
        }
        let next = r.pair(map(&["甲", "乙"], 0.3)).unwrap();
        if limit == Some(1) {
            assert_eq!(next, Step::Verified("宅邸残迹".into()));
        } else {
            assert_eq!(next, Step::Open("乙".into(), 0.4, 0.45));
        }
    }
}

#[test]
fn changing_row_and_replayed_frame_cannot_trigger_immediate_reentry() {
    let mut r = Replay::started();
    r.win();
    let page = list("甲", Some(1));
    assert_eq!(r.frame(page.clone()), Ok(Step::Wait));
    assert_eq!(
        r.0.observe(QuestFrame {
            page: page.clone(),
            frame_id: r.1
        }),
        Ok(Step::Wait)
    );
    assert_eq!(r.frame(page.clone()), Ok(Step::Wait));
    let mut shifted = page;
    if let QuestPage::Detail { rows, .. } = &mut shifted {
        rows[0].y = 0.52;
    }
    assert_eq!(r.frame(shifted.clone()), Ok(Step::Wait));
    let Step::Settled(_, resume) = r.frame(shifted).unwrap() else {
        panic!()
    };
    assert_eq!(r.0.resume(resume), Ok(Step::Enter("宅邸残迹".into(), 0.52)));
}

#[test]
fn resumed_entry_checks_position_and_dropped_continuation_needs_two_new_frames() {
    let mut r = Replay::started();
    r.win();
    let mut invalid = list("甲", Some(1));
    if let QuestPage::Detail { rows, .. } = &mut invalid {
        rows[0].y = 0.8;
    }
    let Step::Settled(_, resume) = r.pair(invalid).unwrap() else {
        panic!()
    };
    assert!(r.0.resume(resume).is_err());

    let mut r = Replay::started();
    r.win();
    // The runner can discard the immediate action if accounting took too long.
    assert!(matches!(r.pair(list("甲", Some(1))), Ok(Step::Settled(..))));
    assert_eq!(
        r.pair(list("甲", Some(1))),
        Ok(Step::Enter("宅邸残迹".into(), 0.26))
    );
}

#[test]
fn incomplete_list_or_another_quest_must_be_inspected_again() {
    for more_rows in [false, true] {
        let mut r = Replay::started();
        r.win();
        let mut page = list("甲", Some(3));
        if let QuestPage::Detail { rows, bottom, .. } = &mut page {
            if more_rows {
                rows.push(FreeRow {
                    name: "下一关".into(),
                    progress: 0,
                    y: 0.52,
                });
            } else {
                *bottom = false;
            }
        }
        let Step::Settled(_, resume) = r.pair(page.clone()).unwrap() else {
            panic!()
        };
        assert_eq!(r.0.resume(resume), Ok(Step::Wait));
        let next = r.pair(page).unwrap();
        if more_rows {
            assert_eq!(next, Step::Enter("下一关".into(), 0.52));
        } else {
            assert_eq!(next, Step::Scroll(Drag::ListNext));
        }
    }
}

#[test]
fn final_reward_and_confirmed_bare_map_can_finish_immediately() {
    let mut r = Replay(Plan::new(false).with_limit(Some(1)), 0);
    r.pair(map(&["甲"], 0.3)).unwrap();
    r.pair(list("甲", Some(2))).unwrap();
    r.win();
    assert_eq!(r.pair(QuestPage::Reward { y: 0.9 }), Ok(Step::Reward(0.9)));
    let Step::Settled(_, resume) = r.pair(map(&["乙"], 0.3)).unwrap() else {
        panic!()
    };
    assert_eq!(r.0.resume(resume), Ok(Step::Verified("宅邸残迹".into())));
}

#[test]
fn unlocked_node_needs_new_frames_and_never_overrides_a_chapter_mismatch() {
    let mut r = Replay::started();
    r.win();
    assert_eq!(r.pair(QuestPage::Reward { y: 0.9 }), Ok(Step::Reward(0.9)));
    // The previous node disappears and a previously invisible location opens.
    let after = map(&["乙"], 0.64);
    let Step::Settled(_, resume) = r.pair(after.clone()).unwrap() else {
        panic!("expected a single confirmed clear");
    };
    assert_eq!(r.0.resume(resume), Ok(Step::Wait));
    assert_eq!(r.frame(after.clone()), Ok(Step::Wait));
    assert_eq!(
        r.frame(after.clone()),
        Ok(Step::Open("乙".into(), 0.64, 0.45))
    );
    assert_eq!(r.pair(list("乙", Some(3))), Ok(Step::Close));

    let mut r = Replay::started();
    r.win();
    assert_eq!(r.pair(QuestPage::Reward { y: 0.9 }), Ok(Step::Reward(0.9)));
    let mut other = after;
    if let QuestPage::Map { chapter, .. } = &mut other {
        *chapter = "冬木改".into();
    }
    let reason = r.pair(other).unwrap_err();
    assert!(reason.contains("期望「冬木」") && reason.contains("实际「冬木改」"));
    assert!(reason.contains("禁止跨章节操作"));
}

#[test]
fn map_uses_the_badge_position_even_when_the_background_animates() {
    let mut r = Replay(Plan::new(false), 0);
    assert_eq!(r.frame(map(&["甲"], 0.3)), Ok(Step::Wait));
    assert_eq!(r.frame(map(&["甲"], 0.5)), Ok(Step::Wait));
    let mut page = map(&["甲"], 0.5);
    if let QuestPage::Map { view, .. } = &mut page {
        *view = "5".repeat(128);
    }
    assert_eq!(r.frame(page), Ok(Step::Open("甲".into(), 0.5, 0.45)));
}

#[test]
fn list_start_enters_first_visible_unfinished_row_without_a_map_round_trip() {
    let mut r = Replay(Plan::new(false).with_limit(Some(1)), 0);
    let mut page = list("乙", Some(1));
    if let QuestPage::Detail { rows, top, .. } = &mut page {
        *top = false;
        rows[0].y = 0.52;
        rows.insert(
            0,
            FreeRow {
                name: "已完成".into(),
                progress: 3,
                y: 0.26,
            },
        );
    }
    assert_eq!(r.frame(page.clone()), Ok(Step::Wait));
    if let QuestPage::Detail { view, .. } = &mut page {
        *view = "e".repeat(128);
    }
    assert_eq!(r.frame(page), Ok(Step::Enter("宅邸残迹".into(), 0.52)));
    r.win();
    let Step::Settled(_, resume) = r.pair(list("乙", Some(2))).unwrap() else {
        panic!()
    };
    assert_eq!(r.0.resume(resume), Ok(Step::Enter("宅邸残迹".into(), 0.26)));
    r.win();
    let Step::Settled(_, resume) = r.pair(list("乙", Some(3))).unwrap() else {
        panic!()
    };
    assert_eq!(r.0.resume(resume), Ok(Step::Close));
    assert_eq!(
        r.pair(map(&["甲"], 0.3)),
        Ok(Step::Verified("宅邸残迹".into()))
    );
}

#[test]
fn direct_start_still_checks_place_chapter_and_progress_on_return() {
    let mut wrong = list("乙", Some(2));
    if let QuestPage::Detail { chapter, .. } = &mut wrong {
        *chapter = "另一个章节".into();
    }
    for bad in [
        wrong,
        list("甲", Some(2)),
        list("乙", Some(1)),
        list("乙", Some(0)),
    ] {
        let mut r = Replay(Plan::new(false), 0);
        assert!(matches!(r.pair(list("乙", Some(1))), Ok(Step::Enter(..))));
        r.win();
        assert!(r.pair(bad).is_err());
    }
}

#[test]
fn direct_start_waits_for_two_matching_cards_in_every_battle_scope() {
    for limit in [Some(1), Some(2), None] {
        let mut r = Replay(Plan::new(false).with_limit(limit), 0);
        assert_eq!(r.frame(list("甲", Some(0))), Ok(Step::Wait));
        assert_eq!(r.frame(list("乙", Some(0))), Ok(Step::Wait));
        assert_eq!(r.frame(list("乙", Some(2))), Ok(Step::Wait));
        assert_eq!(
            r.frame(list("乙", Some(2))),
            Ok(Step::Enter("宅邸残迹".into(), 0.26))
        );
    }
}

#[test]
fn initial_list_requires_a_unique_unfinished_row_and_cannot_hijack_a_map_scan() {
    let mut duplicate = list("乙", Some(1));
    if let QuestPage::Detail { rows, .. } = &mut duplicate {
        rows.push(rows[0].clone());
    }
    for bad in [
        duplicate,
        list("乙", None),
        list("乙", Some(3)),
        list("", Some(0)),
    ] {
        let mut r = Replay(Plan::new(false), 0);
        assert!(r.pair(bad).is_err());
    }
    let mut r = Replay(Plan::new(false), 0);
    assert!(matches!(r.pair(map(&[], 0.3)), Ok(Step::Scroll(_))));
    assert!(r.pair(list("乙", Some(1))).is_err());
}

fn grid_page(x: usize, y: usize, names: &[&str]) -> QuestPage {
    let mut page = map(names, 0.35);
    if let QuestPage::Map { view, .. } = &mut page {
        *view = format!("{:04x}", y * 50 + x).repeat(32);
    }
    page
}

#[test]
fn survey_covers_every_cell_from_any_start_without_opening_a_badge() {
    use Drag::*;
    for width in 1..=5 {
        for height in 1..=4 {
            if width == 1 && height == 1 {
                continue;
            }
            for start in 0..(width * height) {
                let mut r = Replay(Plan::survey(), 0);
                let (mut x, mut y) = (start % width, start / width);
                let mut seen = std::collections::HashSet::new();
                let mut dropped = false;
                loop {
                    seen.insert((x, y));
                    let names: &[&str] = if x + 1 == width && y + 1 == height {
                        &["远处"]
                    } else {
                        &["重复"]
                    };
                    match r.pair(grid_page(x, y, names)).unwrap() {
                        Step::Scroll(dir) => {
                            // A missed first gesture in the interior is not an edge.
                            if !dropped
                                && (dir == Right && x + 1 < width || dir == Down && y + 1 < height)
                            {
                                dropped = true;
                                continue;
                            }
                            match dir {
                                Left => x = x.saturating_sub(1),
                                Right => x = (x + 1).min(width - 1),
                                Up => y = y.saturating_sub(1),
                                Down => y = (y + 1).min(height - 1),
                                _ => panic!("list gesture in map survey"),
                            }
                        }
                        Step::Finish => break,
                        step => panic!("unexpected action {step:?}"),
                    }
                }
                assert_eq!(seen.len(), width * height);
                assert!(r.0.finish_message().contains("远处"));
                assert_eq!(r.0.finish_message().matches("重复").count(), 1);
            }
        }
    }
}

#[test]
fn survey_refuses_a_static_map_or_a_non_map_without_tapping() {
    let mut r = Replay(Plan::survey(), 0);
    for dir in [Drag::Left, Drag::Up, Drag::Right, Drag::Down] {
        let mut probes = Vec::new();
        for _ in 0..2 {
            assert_eq!(r.pair(map(&[], 0.4)), Ok(Step::Scroll(dir)));
            probes.push(dir.gesture(r.0.retry_drag()));
        }
        assert_ne!(probes[0], probes[1]);
    }
    assert!(r
        .pair(map(&[], 0.4))
        .unwrap_err()
        .contains("未确认地图移动"));
    for other in [list("甲", Some(2)), QuestPage::Reward { y: 0.9 }] {
        let mut r = Replay(Plan::survey(), 0);
        assert!(r.pair(other).is_err());
    }
    for other in [
        SupportSelect,
        Battle,
        APRecovery,
        BattleResultLoot,
        BattleResultContinue,
    ] {
        assert!(Plan::survey().route(other).is_err());
    }
    let mut r = Replay(Plan::survey(), 0);
    r.pair(map(&[], 0.4)).unwrap();
    let mut next = grid_page(1, 0, &["乙"]);
    if let QuestPage::Map { chapter, .. } = &mut next {
        *chapter = "另一章".into();
    }
    assert!(r.pair(next).unwrap_err().contains("禁止跨章节"));
}

#[test]
fn chapter_pans_beyond_the_starting_view_and_rechecks_places_after_unlock() {
    let mut r = Replay(Plan::new(false), 0);
    assert_eq!(r.pair(grid_page(1, 0, &[])), Ok(Step::Scroll(Drag::Left)));
    assert!(matches!(
        r.pair(grid_page(0, 0, &["甲"])),
        Ok(Step::Open(..))
    ));
    assert_eq!(r.pair(list("甲", None)), Ok(Step::Close));
    assert_eq!(
        r.pair(grid_page(0, 0, &["甲"])),
        Ok(Step::Scroll(Drag::Left))
    );
    assert!(matches!(r.pair(grid_page(0,0,&["甲","乙"])),Ok(Step::Open(name,..)) if name=="乙"));
    assert!(matches!(r.pair(list("乙", Some(2))), Ok(Step::Enter(..))));
    r.win();
    let Ok(Step::Settled(_, resume)) = r.pair(list("乙", Some(3))) else {
        panic!()
    };
    assert_eq!(r.0.resume(resume), Ok(Step::Close));
    assert!(matches!(r.pair(grid_page(0,0,&["甲","乙"])),Ok(Step::Open(name,..)) if name=="甲"));
    assert_eq!(
        r.pair(list("甲", Some(0))),
        Ok(Step::Enter("宅邸残迹".into(), 0.26))
    );
}
