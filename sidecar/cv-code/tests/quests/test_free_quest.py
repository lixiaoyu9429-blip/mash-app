"""Replay Softspok's public PR #143 samples. No personal game data required."""
import time
from dataclasses import replace
from types import SimpleNamespace

import cv2
import numpy as np
import pytest
from mash_cv.commands.quests import inspect_free_quest
from mash_cv.quests import free_quest as fq

from ..paths import SCREENSHOTS, SERVERS

DATA = SCREENSHOTS / "quests/free_quest"


def image(name):
    img = cv2.imread(str(DATA / name))
    assert img is not None
    return cv2.resize(img, (1920, 1080), interpolation=cv2.INTER_AREA)


def word(text, x, y, left=None, confidence=1):
    return fq.Word(text, x, y, confidence, x if left is None else left)


def sample_words():
    return [
        word("关闭", .085, .056), word("菜单", .927, .906),
        word("虚数罗针内界平面之月", .815, .036), word("ordealcalli", .918, .093),
        word("外围部", .276, .675), word("建设中", .631, .207, .606),
        word("free", .546, .244), word("quest", .549, .298),
        word("首次报酬", .893, .241), word("任务进行度", .753, .270),
        word("首次通关前消耗ap为0!举办期间2日", .791, .358),
    ]


@pytest.fixture
def cn(cv_session):
    cv_session.ocr_service.set_server("CN")
    cv_session.store.load_templates(str(SERVERS / "cn/templates"))
    cv_session.settings.load_config(str(SERVERS / "cn/cv.json"))
    return cv_session


@pytest.mark.parametrize("title,subtitle,rank", [
    ("ordealcall", "ordealcall", "山人理奠基盘山"),
    ("ordealcall", "", ""),
    ("ordeal", "ordealcall", ""),
    ("新灵长后继战原型肇始", "ordealcalliii", "人理奠基盘"),
])
def test_ordeal_selector_counters_are_not_locations(title, subtitle, rank):
    # Reproduce the selector's normalized OCR layout without account data.
    words = [word("返回", .084, .056), word("菜单", .92, .91),
             word(title, .904, .045), word(subtitle, .91, .102), word(rank, .071, .158),
             word("ordealcalliii", .614, .175), word("新灵长后继战", .676, .231),
             word("-完成-", .879, .35), word("宇宙开发都市", .276, .671)]
    with pytest.raises(fq.Uncertain, match="章节选择页"):
        fq._classify(np.zeros((1080, 1920, 3), np.uint8), words)


def test_ordeal_three_overlay_needs_exact_recheck_of_title_and_number(monkeypatch):
    frame = np.zeros((1080, 1920, 3), np.uint8)
    words = [word("返回", .08, .05), word("菜单", .92, .91),
             word("新灵长后继战原型擘始", .84, .04), word("ordealcalliiiii", .92, .09)]

    def crop(title, number, confidence=.95):
        def fragment(text, y):
            return dict(text=text, ocrConfidence=confidence,
                        region=dict(x=.72, y=y, w=.2, h=.03))
        return dict(fragments=[fragment(title, .015), fragment(number, .075)])

    expected = "新灵长后继战原型肇始"
    reads = iter([crop(expected, "Ordeal Call ⅢII"), crop(expected, "Ordeal Call Ⅲ")])
    monkeypatch.setattr(fq, "_ocr_region", lambda *_: next(reads))
    assert fq._classify(frame, words, ocr=object())["chapter"] == expected
    # Ordinary frame recognition must not invoke the fallback.
    clean = words[:2] + [word(expected, .84, .04), word("ordealcalliii", .92, .09)]
    assert fq._classify(frame, clean, ocr=object())["chapter"] == expected
    for bad in [crop(expected, "Ordeal Call Ⅱ"), crop(expected, "Ordeal Call Ⅲ", .46),
                crop("新灵长后继战原型擘始", "Ordeal Call Ⅲ"), {"error": "failed"}]:
        monkeypatch.setattr(fq, "_ocr_region", lambda *_: bad)
        with pytest.raises(fq.Uncertain):
            fq._classify(frame, words, ocr=object())
    with pytest.raises(fq.Uncertain):
        fq._classify(frame, words[:3] + [word("ordealcallii", .92, .09)], ocr=object())


def test_map_label_over_subtitle_requires_heading_words_and_three_distinct_stems(monkeypatch):
    frame = np.zeros((1080, 1920, 3), np.uint8)
    for x in (1869, 1879, 1888):
        for y in range(22):
            left = x - y // 6
            frame[90 + y, left:left+4] = 255
    words = [word("返回", .08, .05), word("菜单", .92, .91),
             word("新灵长后继战原型肇始", .84, .04), word("ordealcalfm", .92, .09)]

    def read(_, crop, region):
        assert region == fq.FULL and crop.shape == (120, 342, 3)
        return result

    def subtitle(text, score=.94):
        return dict(fragments=[dict(text=text, ocrConfidence=score,
                                   region=dict(x=.1, y=.3, w=.8, h=.4))])

    monkeypatch.setattr(fq, "_ocr_region", read)
    result = subtitle("Ordeal Call")
    assert fq._classify(frame, words, ocr=object())["chapter"] == words[2].text
    # The hotel name and the duplicated numeral occur on returning at 2/3.
    duplicates = words[:3] + [word("马里昂酒店ordealcalliiiiii", .89, .09)]
    for count in (4, 5, 6):
        repeated = words[:3] + [word("马里昂酒店ordealcall" + "i" * count, .89, .09)]
        assert fq._classify(frame, repeated, ocr=object())["chapter"] == words[2].text
    for number in ("i", "ii", "iv", "v", "vi", "2", "iiiiiii"):
        with pytest.raises(fq.Uncertain):
            fq._classify(frame, words[:3] + [word("马里昂酒店ordealcall" + number, .89, .09)],
                         ocr=object())
    for unsafe in [words[:2] + [word("其他章节", .84, .04), words[3]],
                   words[:3] + [word("lostbeltordealcalliiiiii", .92, .09)],
                   words[:3] + [word("活动限定", .92, .09)]]:
        with pytest.raises(fq.Uncertain):
            fq._classify(frame, unsafe, ocr=object())
    for start, end, color in [(1884, 1899, 0), (1860, 1862, 255), (1870, 1885, 255)]:
        damaged = frame.copy()
        damaged[90:112, start:end] = color
        with pytest.raises(fq.Uncertain):
            fq._classify(damaged, words, ocr=object())
        with pytest.raises(fq.Uncertain):
            fq._classify(damaged, duplicates, ocr=object())
    for result in [subtitle("Ordeal Call", .73), subtitle("Ordeal Cal"),
                   subtitle("Ordeal Call Ill"), {"error": "unavailable"}, {"fragments": []}]:
        with pytest.raises(fq.Uncertain):
            fq._classify(frame, words, ocr=object())
        with pytest.raises(fq.Uncertain):
            fq._classify(frame, duplicates, ocr=object())


def test_background_digit_requires_exact_white_letters_and_no_clear_conflict(monkeypatch):
    frame = np.full((1080, 1920, 3), (110, 175, 220), np.uint8)
    frame[90:105, 1750:1780] = 230
    for x in (1869, 1879, 1888):
        for y in range(22):
            frame[90+y, x-y//6:x-y//6+4] = 255
    words = [word("返回", .08, .05), word("菜单", .92, .91),
             word("新灵长后继战原型肇始", .84, .04), word("马里昂酒店ordealcall", .86, .09)]

    def fragment(text, score, x=.1):
        return dict(text=text, ocrConfidence=score, region=dict(x=x, y=.3, w=.15, h=.4))

    def read(_, crop, region):
        if len(np.unique(crop)) <= 2:
            assert set(np.unique(crop)) == {0, 255}
            return dict(fragments=clean)
        return dict(fragments=[fragment("Ordeal", .999), fragment("Call", .999, .6),
                               fragment("5", digit_score, .85)])

    monkeypatch.setattr(fq, "_ocr_region", read)
    digit_score = .519
    clean = [fragment("Ordeal Call", .972)]
    assert fq._classify(frame, words, ocr=object())["kind"] == "map"
    digit_score = .96
    with pytest.raises(fq.Uncertain):
        fq._classify(frame, words, ocr=object())
    digit_score = .519
    for clean in [[], [fragment("Ordeal Call", .75)], [fragment("Ordeal Call 5", .97)]]:
        with pytest.raises(fq.Uncertain):
            fq._classify(frame, words, ocr=object())


def test_unlocked_place_uses_same_name_on_both_pages():
    frame = np.zeros((1080, 1920, 3), np.uint8)
    cv2.circle(frame, (1325, 410), 30, (0, 95, 245), -1)
    cv2.putText(frame, "1", (1310, 425), cv2.FONT_HERSHEY_SIMPLEX, 1.4, (255, 255, 255), 4)
    node, = fq._nodes(frame, [word("特別航路", .65, .51)])
    for name in ("特别航路", "特別航路"):
        words = [replace(t, text=name) if t.text == "外围部" else t for t in sample_words()]
        assert fq._classify(image("cn_location_detail.jpg"), words)["place"] == node["name"] == "特别航路"
    assert fq._place_name("其他航路") == "其他航路"


def test_named_badges_keep_identity_when_map_moves_and_ignore_hud():
    labels = ["外围部", "生产部农地", "维持部本部", "生产部本部", "维持部商业街", "警防部广场", "警防部本部"]
    coords = [(.230, .412), (.351, .577), (.673, .589), (.205, .681), (.880, .751),
              (.376, .843), (.521, .956)]
    for filename, dx, dy in [("cn_bright_map.jpg", 0, 0), ("cn_shifted_map.jpg", .048, -.120)]:
        words = [word(name, x+dx, y+dy) for name, (x, y) in zip(labels, coords)]
        frame = image(filename)
        assert [n["name"] for n in fq._nodes(frame, words)] == labels
        assert [n["name"] for n in fq._nodes(frame, words[:-1])] == labels[:-1]


def test_dubai_short_label_gap_and_unreadable_neighbors_are_local_to_each_badge():
    frame = np.zeros((1080, 1920, 3), np.uint8)
    for x, y in [(1015, 494), (1860, 315), (1874, 508)]:
        cv2.circle(frame, (x, y), 30, (0, 95, 245), -1)
        cv2.putText(frame, "1", (x-13, y+15), cv2.FONT_HERSHEY_SIMPLEX, 1.4, (255, 255, 255), 4)
    port = word("迪拜云溪港", .493, .579)
    plaza = word("喷泉广场", .94, .391)
    mall = word("高扬购物中心", .94, .629)

    def names(*words):
        return [n["name"] for n in fq._nodes(frame, words)]

    assert names(port, plaza, mall) == [plaza.text, port.text, mall.text]
    for neighbor in ([], [replace(plaza, score=.35)], [plaza, word("另一个地点", .95, .4)]):
        assert names(port, mall, *neighbor) == [port.text, mall.text]
    assert names(port, plaza, replace(mall, text=plaza.text)) == [port.text]


def test_crater_above_level_hud_keeps_one_place_and_rejects_ambiguity():
    frame = np.zeros((1080, 1920, 3), np.uint8)
    cv2.circle(frame, (533, 684), 30, (0, 95, 245), -1)
    cv2.putText(frame, "1", (520, 700), cv2.FONT_HERSHEY_SIMPLEX, 1.4, (255, 255, 255), 4)
    label = word("环形山中心区", .236, .773)
    level = word("等级121/180", .23, .871)
    assert [n["name"] for n in fq._nodes(frame, [label, level])] == [label.text]
    for words in ([level], [label, level, word("地点乙", .23, .85)],
                  [label, replace(level, text="等级观测站")],
                  [replace(label, score=.64), level]):
        assert fq._nodes(frame, words) == []
    assert not fq._level_hud(replace(level, x=.75))
    assert not fq._level_hud(replace(level, y=.48))


def test_badge_above_weekly_widget_keeps_only_unambiguous_place():
    frame = np.zeros((1080, 1920, 3), np.uint8)
    cv2.circle(frame, (843, 643), 30, (0, 95, 245), -1)
    cv2.putText(frame, "1", (830, 660), cv2.FONT_HERSHEY_SIMPLEX, 1.4, (255, 255, 255), 4)
    labels = [word("地点甲", .407, .736), word("周常任务", .423, .796),
              word("完成5/7", .417, .815), word("剩余3日", .41, .828)]
    assert [n["name"] for n in fq._nodes(frame, labels)] == ["地点甲"]
    assert fq._nodes(frame, labels + [word("地点乙", .420, .795)]) == []
    assert fq._nodes(frame, labels[1:]) == []
    assert not fq._weekly_hud(word("剩余3日", .8, .815))


def test_progress_requires_consistent_arrows_infinity_and_reward():
    original = image("cn_location_detail.jpg")
    words = sample_words()
    page = fq._classify(original, words)
    assert page["place"] == "外围部" and page["top"] and page["bottom"]
    assert page["rows"] == [{"name": "建设中", "progress": 1, "y": .270}]
    cleared = image("cn_cleared.png")
    completed = [replace(w, text="已获取", y=.281) if w.text == "首次报酬"
                 else replace(w, y=w.y-.009) if w.x > .48 and .15 < w.y < .4 else w for w in words]
    assert fq._classify(cleared, completed)["rows"][0]["progress"] == 3
    with pytest.raises(fq.Uncertain):
        fq._classify(original, [replace(w, text="已获取") if w.text == "首次报酬" else w for w in words])
    original[285:380, 1443:1536] = 0
    with pytest.raises(fq.Uncertain):
        fq._classify(original, words)


@pytest.mark.parametrize("bad", ["主线关卡", "限时", "期间限定", "幕间物语", "强化任务",
                                "灵衣", "eventquest", "剩余3日", "举办期间2日",
                                "首次通关前消耗ap为0!限时开放", "尚未开放", "未解锁"])
def test_never_enters_excluded_categories_even_with_a_free_marker(bad):
    assert fq._rows(image("cn_location_detail.jpg"), sample_words()+[word(bad, .8, .24)]) == []


@pytest.mark.parametrize("parts", [("main", "quest"), ("event", "quest"), ("rank", "up")])
def test_excluded_badge_split_by_other_columns_does_not_block_a_free_row(parts):
    extra = [word(parts[0], .54, .495), word("任务进行度", .75, .522),
             word(parts[1], .54, .55)]
    rows = fq._rows(image("cn_location_detail.jpg"), sample_words() + extra)
    assert [row["name"] for row in rows] == ["建设中"]


@pytest.mark.parametrize(("left", "right", "expected"), [
    (False, False, 0), (True, False, 1), (True, True, 2), (False, True, None),
])
def test_before_clear_arrows_must_light_in_order(left, right, expected):
    # Assemble the four possible states from the two measured arrow crops.
    img = image("cn_location_detail.jpg")
    strip = img[300:370, 1358:1440]
    blue, grey = strip[:, :41].copy(), strip[:, 41:].copy()
    strip[:, :41] = blue if left else grey
    strip[:, 41:] = blue if right else grey
    if expected is None:
        with pytest.raises(fq.Uncertain):
            fq._progress(img, .2704)
    else:
        assert fq._progress(img, .2704) == expected


def test_no_cross_row_evidence_or_low_confidence_titles():
    frame = image("cn_location_detail.jpg")
    for key in ("首次报酬", "quest", "建设中"):
        with pytest.raises(fq.Uncertain):
            fq._rows(frame, [replace(w, y=.52) if w.text == key else w for w in sample_words()])
    with pytest.raises(fq.Uncertain):
        fq._rows(frame, [replace(w, score=.3) if w.text == "建设中" else w for w in sample_words()])
    chinese = [replace(w, text={"free": "自由", "quest": "关卡"}.get(w.text, w.text)) for w in sample_words()]
    assert fq._rows(frame, chinese)[0]["progress"] == 1


def test_reward_requires_both_title_and_prompt(cn):
    frame = image("../interlude/cn_quest_reward.jpg")
    assert fq.inspect(cn.ocr_service, cn.settings, cn.store, frame)["kind"] == "reward"
    frame[:360] = 0
    assert fq.inspect(cn.ocr_service, cn.settings, cn.store, frame)["kind"] == "unknown"


@pytest.mark.parametrize("name", ["cn_map.jpg", "cn_cleared_map.jpg", "cn_orleans_map.jpg"])
def test_reject_interlude_shortcut_maps(cn, name):
    assert inspect_free_quest(cn, {"imagePath": str(DATA.parent / "interlude" / name)})["kind"] == "unknown"


def test_live_frame_identity_is_captured_with_pixels(cn):
    frame = image("../interlude/cn_quest_reward.jpg")
    cn.frames.stream = SimpleNamespace(
        get_latest_snapshot=lambda: (frame, {"frameId": 37, "streamId": "cn", "decodedAtMs": int(time.time() * 1000)}),
        is_decoder_alive=lambda: True, stop=lambda: None,
    )
    reply = inspect_free_quest(cn, {})
    assert reply["kind"] == "reward" and reply["frameId"] == 37


@pytest.mark.parametrize("change", ["camera", "stale", "restart"])
def test_live_ocr_is_discarded_if_the_stream_changed(cn, change):
    img = image("../interlude/cn_quest_reward.jpg")
    latest = image("cn_shifted_map.jpg") if change == "camera" else img
    start = {"frameId": 37, "streamId": "cn", "decodedAtMs": int(time.time() * 1000)}
    end = dict(start, frameId=38)
    if change == "restart":
        end["streamId"] = "other"
    if change == "stale":
        end["decodedAtMs"] -= 5000
    snapshots = iter([(img, start), (latest, end)])
    cn.frames.stream = SimpleNamespace(
        get_latest_snapshot=lambda: next(snapshots),
        is_decoder_alive=lambda: True, stop=lambda: None,
    )
    assert inspect_free_quest(cn, {})["kind"] == "unknown"
