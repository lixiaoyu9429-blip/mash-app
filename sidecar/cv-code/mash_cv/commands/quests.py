import time

from mash_cv.core.session import CvSession
from mash_cv.quests.rows import _find_interlude_rows, _find_rank_up_quest_rows


def find_rank_up_quest_rows(session: CvSession, cmd: dict) -> dict:
    img, err = session.frames.load_frame(cmd)
    if img is None:
        return {
            "rows": [],
            "diagnostics": {"rankUpAnchorCount": 0, "costAnchorCount": 0, "pairedRowCount": 0},
            "error": err,
        }
    return _find_rank_up_quest_rows(session.settings, session.store, img)


def find_interlude_rows(session: CvSession, cmd: dict) -> dict:
    img, err = session.frames.load_frame(cmd)
    if img is None:
        return {"error": err}
    return _find_interlude_rows(session.store, img, cmd["screen"])


def inspect_free_quest(session: CvSession, cmd: dict) -> dict:
    from mash_cv.quests.free_quest import inspect, unchanged

    stream = session.frames.stream
    metadata = None
    if stream is not None and not cmd.get("imagePath"):
        img, metadata = stream.get_latest_snapshot()
        if img is None or not stream.is_decoder_alive():
            return {"error": "no live frame for free quest"}
    else:
        img, err = session.frames.load_frame(cmd)
        if img is None:
            return {"error": err}
    if session.ocr_service.current_server != "CN":
        return {"error": "free quests require CN"}
    result = inspect(session.ocr_service, session.settings, session.store, img)
    if metadata is not None:
        if result["kind"] != "unknown":
            # OCR can take several frames. Discard results if the camera or
            # menu moved meanwhile, or if the latest frame has gone stale.
            latest, info = stream.get_latest_snapshot()
            if (latest is None or not stream.is_decoder_alive()
                    or info["streamId"] != metadata["streamId"]
                    or info["frameId"] < metadata["frameId"]
                    or not 0 <= int(time.time() * 1000) - info["decodedAtMs"] <= 1500
                    or not unchanged(img, latest)):
                result = {"kind": "unknown", "reason": "识别期间画面已变化或视频流已过期"}
        result["frameId"] = metadata["frameId"]
    return result
