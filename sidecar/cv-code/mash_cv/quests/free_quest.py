"""CN chapter maps. Read one frame, never navigate or cache visits here.

The orange notification and grey infinity probes build on Softspok's
mash-app PR #143 (MIT). A badge is only a reason to inspect a named place.
"""
import re
import unicodedata
from collections import Counter
from dataclasses import dataclass

import cv2
import numpy as np

from mash_cv.core.text import _ocr_region
from mash_cv.detection.elements import _find_element_by_name

# All pixel measurements below refer to a normalized 1920 x 1080 game frame.
WIDTH, HEIGHT = 1920, 1080
FULL = {"x": 0, "y": 0, "w": 1, "h": 1}
NON_FREE = re.compile(
    r"主线|幕间|强化|灵衣|活动关卡|限时|期间限定|开放时间|剩余时间|活动限定|开放期间|"
    r"mainquest|interlude|rankup|eventquest|limited|限期|时间限定|剩余\d+[天日小时分]|"
    r"\d+[天日小时分]后结束|尚未开放|未解锁|开放条件|解锁条件"
)
CHAPTER = re.compile(r"特异点|异闻带|序章|终章|奏章|断章|亚种|ordealcall|lostbelt|"
                     r"singularity|epicofremnant|亜種|pseudosingularity|a\.d\.|b\.c\.")


class Uncertain(ValueError):
    pass


@dataclass(frozen=True)
class Word:
    text: str
    x: float
    y: float
    score: float
    left: float

    @classmethod
    def read(cls, fragment):
        r = fragment["region"]
        text = re.sub(r"\s+", "", unicodedata.normalize("NFKC", fragment["text"])).lower()
        return cls(text, r["x"] + r["w"] / 2, r["y"] + r["h"] / 2,
                   fragment["ocrConfidence"], r["x"])


def _one(words, description):
    if len(words) != 1 or words[0].score < 0.86:
        raise Uncertain(description)
    return words[0].text


def _view_id(crop, *, detail=False):
    # Only for stability and drag boundaries. This is NOT the place/quest ID.
    small = cv2.resize(cv2.cvtColor(crop, cv2.COLOR_BGR2GRAY), (33, 16),
                       interpolation=cv2.INTER_AREA)
    # Dark terrain animates through the translucent panel. Suppress small
    # gradients there, but retain detail when scanning a bright, empty map.
    gradients = np.diff(small.astype(np.int16), axis=1)
    return np.packbits(gradients > (6 if detail else 0)).tobytes().hex()


def unchanged(before, after):
    if before.shape != after.shape:
        return False
    first, last = (cv2.resize(img, (320, 180), interpolation=cv2.INTER_AREA)
                   for img in (before, after))
    delta = cv2.absdiff(first, last).max(axis=2)
    return (delta > 45).mean() < .025


def _weekly_hud(word):
    # The weekly mission widget overlaps some labels on the chapter map.
    # Do not filter these strings outside the widget or on a quest card.
    return (.36 < word.x < .47 and .765 < word.y < .91
            and re.fullmatch(r"周常任务|完成\d+/\d+|剩余\d+[天日小时分]", word.text))


def _level_hud(word):
    # The Master level can sit directly below a valid label after a drag.
    # Only exclude the exact counter inside its fixed bottom-left strip.
    return (.17 < word.x < .29 and .85 < word.y < .89
            and re.fullmatch(r"等级\d{1,3}/\d{1,3}", word.text))


def _place_name(name):
    # The new badge and the location panel can use different glyphs for 别.
    return "特别航路" if name == "特別航路" else name


def _nodes(img, words):
    hsv = cv2.cvtColor(img, cv2.COLOR_BGR2HSV)
    mask = cv2.inRange(hsv, (0, 110, 145), (23, 255, 255))
    mask |= cv2.inRange(hsv, (172, 110, 145), (179, 255, 255))
    mask = cv2.morphologyEx(mask, cv2.MORPH_CLOSE, np.ones((3, 3), np.uint8))
    contours, _ = cv2.findContours(mask, cv2.RETR_EXTERNAL, cv2.CHAIN_APPROX_SIMPLE)
    nodes = []
    for contour in contours:
        x, y, w, h = cv2.boundingRect(contour)
        bx, by = (x + w / 2) / WIDTH, (y + h / 2) / HEIGHT
        if not (36 <= w <= 80 and .83 <= w / h <= 1.18
                and .12 < bx < .985 and .075 < by < .79):
            continue
        if (bx < .17 and by < .23) or (bx < .49 and by > .68) or (bx > .8 and by > .70):
            continue  # HUD counters or covered tap targets
        if cv2.contourArea(contour) / (w * h) < .61:
            continue
        core = img[y+h//5:y+4*h//5, x+w//5:x+4*w//5]
        if (core.min(axis=2) > 180).mean() < .018:
            continue  # number inside the badge
        # A permanent label is more stable under camera motion than the icon.
        labels = [t for t in words if abs(t.x - (bx - .034)) < .042
                  and .09 < t.y - by < .242 and t.text not in ("上一次", "上次执行")
                  and not _weekly_hud(t) and not _level_hud(t)
                  and re.search(r"[\u4e00-\u9fffA-Za-z]", t.text)]
        # Read each badge independently. A clipped neighbor cannot veto the map.
        if len(labels) != 1 or labels[0].score < .86 or NON_FREE.search(labels[0].text):
            continue
        name = _place_name(labels[0].text)
        nodes.append({"name": name, "x": round(bx - .034, 4), "y": round(by + .066, 4)})
    counts = Counter(n["name"] for n in nodes)
    return sorted((n for n in nodes if counts[n["name"]] == 1), key=lambda n: (n["y"], n["x"]))


def _infinity(mask):
    contours, links = cv2.findContours(mask, cv2.RETR_CCOMP, cv2.CHAIN_APPROX_SIMPLE)
    if links is None:
        return False
    for i, c in enumerate(contours):
        x, y, w, h = cv2.boundingRect(c)
        if not (60 <= w <= 87 and 42 <= h <= 68 and 1.1 < w / h < 1.65):
            continue
        holes = [cv2.boundingRect(inner) for inner, link in zip(contours, links[0])
                 if link[3] == i and cv2.contourArea(inner) > .025 * w * h]
        if len(holes) == 2 and abs(holes[0][0] - holes[1][0]) > w * .3:
            return True
    return False


def _progress(img, y):
    center = round(HEIGHT * (y + .040))
    hsv = cv2.cvtColor(img[center-35:center+35, 1358:1536], cv2.COLOR_BGR2HSV)
    grey = cv2.inRange(hsv, (0, 0, 60), (179, 55, 186))
    blue = cv2.inRange(hsv, (84, 92, 140), (116, 255, 255))
    lit, unlit = (_infinity(mask[:, 85:]) for mask in (blue, grey))
    if lit == unlit:
        raise Uncertain("无法确认任务进行度的无穷符号")
    arrows = []
    for a, b in ((0, 38), (41, 82)):
        values = [float((mask[6:-6, a:b] > 0).mean()) for mask in (blue, grey)]
        if max(values) < .35 or min(values) > .18:
            raise Uncertain("无法区分进度箭头")
        arrows.append(values[0] > values[1])
    if arrows == [False, True] or (lit and not all(arrows)):
        raise Uncertain("任务进行度矛盾")
    return 3 if lit else sum(arrows)


def _scroll(img):
    # Position of the white thumb, ignoring the two pointed caps.
    track = (img[160:861, 1880:1890].min(axis=2) > 178).mean(axis=1) > .65
    indices = np.flatnonzero(track)
    if len(indices) < 20 or np.diff(indices).max() > 5:
        raise Uncertain("无法确认地点列表滚动条")
    return bool(indices[0] <= 4), bool(indices[-1] >= len(track)-5)


def _rows(img, words, *, bottom=True):
    # Bind all evidence to the same progress label, never borrow the title,
    # first reward or infinity from an adjacent card.
    panel = [t for t in words if .48 < t.x < .975 and .12 < t.y < .89]
    anchors = [t for t in panel if t.text == "任务进行度"
               and .715 < t.x < .795 and t.score >= .82 and .215 < t.y < .80]
    if not anchors:
        raise Uncertain("未找到完整的任务进行度")
    rows = []
    for anchor in anchors:
        y = anchor.y
        card = [t for t in panel if -.104 < t.y-y < .117]
        badge = sorted([t for t in card if .493 < t.x < .588 and abs(t.y-y) < .062
                        and t.score >= .82], key=lambda t: t.y)
        label = "".join(t.text for t in badge)
        free = label in ("freequest", "自由关卡")
        # OCR may interleave other columns between "Main" and "Quest".
        # Only ignore the duration of an explicitly identified AP discount.
        note = "".join(t.text for t in card)
        timed = "举办期间" in "".join(
            t.text for t in card if not t.text.startswith("首次通关前消耗ap")
        )
        if NON_FREE.search(label) or NON_FREE.search(note) or timed:
            continue
        if y >= .747 and not bottom:
            continue  # the next overlapping scroll will expose the full card
        if not free:
            raise Uncertain("无法唯一确认关卡类型")
        if not (.233 < y < .747):
            raise Uncertain("自由本卡片位于列表边缘")
        title = _one([t for t in card if .585 < t.left < .65 and -.084 < t.y-y < -.045],
                     "无法唯一确认自由本标题")
        progress = _progress(img, y)
        reward = [t.text for t in card if .846 < t.x < .944 and abs(t.y-y) < .054
                  and t.score >= .82]
        claimed = "已获取" in reward or "已获得" in reward
        first = any(t in ("首次报酬", "首次奖励", "首通奖励") for t in reward)
        if first == claimed or claimed != (progress == 3):
            raise Uncertain("首次报酬与任务进行度不一致")
        if any(r["name"] == title for r in rows):
            raise Uncertain("无法区分同名关卡")
        rows.append({"name": title, "progress": progress, "y": round(y, 4)})
    return sorted(rows, key=lambda row: row["y"])


def _chapter_lines(words):
    title = sorted((t for t in words if t.x > .60 and t.y < .064 and t.score >= .85),
                   key=lambda t: t.x)
    subtitle = sorted((t for t in words if t.x > .61 and .064 <= t.y < .12 and t.score >= .76),
                      key=lambda t: t.x)
    return "".join(t.text for t in title), "".join(t.text for t in subtitle)


def _recheck_ordeal_three(ocr, img, sub):
    # A map label behind the heading can turn 肇 into 擘. The misread is
    # only a reason to read the pixels again, never an accepted chapter ID.
    reason = "无法复核原型肇始的章节标题及编号"
    if ocr is None or sub not in ("ordealcalliii", "ordealcalliiii", "ordealcalliiiii"):
        raise Uncertain(reason)

    def lines(left, height):
        data = _ocr_region(ocr, img, dict(x=left, y=0, w=1-left, h=height))
        if data.get("error"):
            raise Uncertain(reason)
        return _chapter_lines([Word.read(f) for f in data["fragments"]])

    title, number = lines(.55, .17)
    if title != "新灵长后继战原型肇始":
        raise Uncertain(reason)
    # A trailing stroke can be read as extra I's. A tighter crop must
    # independently resolve the exact number before the runner sees a map.
    if number in ("ordealcalliiii", "ordealcalliiiii"):
        _, number = lines(.65, .142)
    if number != "ordealcalliii":
        raise Uncertain(reason)
    return title


def _verify_ordeal_three_subtitle(ocr, img):
    # The last l of Call and the first stroke of III can merge in OCR.
    # Check the three white stems between the serifs independently, then
    # read the words without the numeral. Coordinates are for 1920x1080.
    if ocr is None:
        return False
    stems = cv2.inRange(img[90:112, 1857:1899], (185, 185, 185), (255, 255, 255))
    count, _, stats, centers = cv2.connectedComponentsWithStats(stems)
    if count != 4:  # background and exactly three white components
        return False
    order = np.argsort(centers[1:, 0]) + 1
    for idx, expected in zip(order, (12, 21.5, 31)):
        _, _, width, height, area = stats[idx]
        if (abs(centers[idx, 0] - expected) > 2 or height != stems.shape[0]
                or not 5 <= width <= 9 or not 54 <= area <= 102):
            return False

    def read(crop):
        padded = cv2.copyMakeBorder(crop, 32, 32, 32, 32, cv2.BORDER_CONSTANT)
        data = _ocr_region(ocr, padded, FULL)
        if data.get("error"):
            return []
        return sorted((Word.read(f) for f in data["fragments"]), key=lambda t: t.x)

    # The hotel icon sometimes contributes a low-confidence digit to the
    # word crop. Never drop it and proceed: independently read the white
    # lettering in the same frame. A conflicting clear word still vetoes.
    crop = img[70:126, 1580:1858]
    tokens = read(crop)
    if "".join(t.text for t in tokens if t.score >= .86) != "ordealcall":
        return False
    if all(t.score >= .86 for t in tokens):
        return True
    white = cv2.inRange(crop, (185, 185, 185), (255, 255, 255))
    clean = read(cv2.cvtColor(white, cv2.COLOR_GRAY2BGR))
    return (all(t.score >= .86 for t in clean)
            and "".join(t.text for t in clean) == "ordealcall")


def _classify(img, words, *, ocr=None):
    nav = _one([t for t in words if t.text in ("关闭", "返回") and .046 < t.x < .121
                and .023 < t.y < .087], "缺少地图导航")
    if not any(t.text == "菜单" and t.x > .87 and .86 < t.y < .96 and t.score >= .86 for t in words):
        raise Uncertain("未确认地图菜单")
    chapter, sub = _chapter_lines(words)
    # The Ordeal Call selector has the same back/menu controls, but repeats
    # the English heading above chapter banners. Its counters are not places.
    if ("ordealcall" in chapter or
            ("ordealcall" in sub and not re.search(r"[\u4e00-\u9fff]", chapter)) or
            any(t.x < .17 and .12 < t.y < .21 and "人理奠基盘" in t.text for t in words)):
        raise Uncertain("未确认奏章地图，请从章节选择页进入具体章节大地图")
    if len(chapter) < 2 or NON_FREE.search(chapter + sub):
        raise Uncertain("未确认常驻章节标题")
    if chapter == "新灵长后继战原型肇始" and not sub.endswith("ordealcalliii"):
        # At 1080p the translucent hotel label can make OCR duplicate
        # each stem of III. A noncanonical run of 4–6 I's only permits
        # the independent word + stem check. Reject real number conflicts.
        numbered = re.search(r"ordealcall(?:[ivx]+|[0-9]+)$", sub)
        if ((numbered and not re.fullmatch(r"ordealcalli{4,6}", numbered[0]))
                or CHAPTER.search(sub.replace("ordealcall", ""))
                or not _verify_ordeal_three_subtitle(ocr, img)):
            raise Uncertain("无法确认原型肇始的章节编号，等待地图标题清晰")
    elif not CHAPTER.search(chapter + sub):
        raise Uncertain("未确认常驻章节标题")
    if chapter == "新灵长后继战原型擘始":
        chapter = _recheck_ordeal_three(ocr, img, sub)
    if nav == "返回":
        if any(t.text == "任务进行度" and t.x > .68 for t in words):
            raise Uncertain("地图与列表标记冲突")
        return dict(kind="map", chapter=chapter, view=_view_id(img[165:810, 320:1750]),
                    nodes=_nodes(img, words))
    place = _one([t for t in words if abs(t.x-.275) < .037 and abs(t.y-.675) < .024],
                 "无法确认地点名称")
    top, bottom = _scroll(img)
    return dict(kind="detail", chapter=chapter, place=_place_name(place), top=top, bottom=bottom,
                view=_view_id(img[150:875, 945:1840], detail=True),
                rows=_rows(img, words, bottom=bottom))


def inspect(ocr, settings, store, frame):
    if abs(frame.shape[1] / frame.shape[0] - 16 / 9) > .015:
        return dict(kind="unknown", reason="地图识别需要未裁剪的 16:9 游戏画面")
    img = cv2.resize(frame, (WIDTH, HEIGHT), interpolation=cv2.INTER_AREA)

    def element(screen, key):
        return _find_element_by_name(ocr, settings, store, img, screen, key)

    if element("InterludeCompletion", "reward_title").get("found"):
        button = element("InterludeCompletion", "reward_continue")
        if button.get("found") and .44 < button["x"] < .56 and .85 < button["y"] < .98:
            return dict(kind="reward", y=button["y"])
        return dict(kind="unknown", reason="奖励页尚未出现继续提示")
    if ((img[22:92, 60:232].min(axis=2) > 175).mean() < .40 or
            (img[962:1005, 1695:1850].min(axis=2) > 170).mean() < .32):
        return dict(kind="unknown", reason="导航或菜单不可见")
    if element("InterludeMap", "return_to_list").get("found"):
        return dict(kind="unknown", reason="当前为幕间物语地图")
    data = _ocr_region(ocr, img, FULL)
    if data.get("error"):
        return dict(kind="unknown", reason=data["error"])
    try:
        return _classify(img, [Word.read(f) for f in data["fragments"]], ocr=ocr)
    except Uncertain as error:
        return dict(kind="unknown", reason=str(error))
