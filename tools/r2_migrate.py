#!/usr/bin/env python3
"""Idempotent R2 reorganization, V Stage restructure, and Assets upload tool for DJMAX-Stash."""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import sys
import threading
import time
from concurrent.futures import ThreadPoolExecutor, as_completed
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any, Callable, Dict, Iterable, List, Optional, Sequence, Set, Tuple

try:
    import boto3
    from boto3.s3.transfer import TransferConfig
    from botocore.config import Config as BotoConfig
    from botocore.exceptions import ClientError
except ImportError:  # pragma: no cover - allow unit tests with mock client if boto3 absent
    boto3 = None
    TransferConfig = None
    BotoConfig = None
    ClientError = Exception

try:
    import openpyxl
except ImportError:  # pragma: no cover
    openpyxl = None


DEFAULT_R2_CONFIG = Path(r"C:\Users\Jen\Downloads\DJMAX-Stash\r2.local.json")
DEFAULT_V_STAGE_DIR = Path(r"C:\Users\Jen\Downloads\V Stage")
DEFAULT_DLC_EYECATCHES_DIR = Path(r"C:\Users\Jen\Downloads\Technika Projects\djmax-dlc-eyecatches")
DEFAULT_UNPACKER_SONGS_DIR = Path(r"C:\Users\Jen\Downloads\djmax-respect-v-unpacker\songs")
DEFAULT_LOCAL_ASSETS_DIR = Path(r"C:\Users\Jen\Downloads\djmax-respect-v-unpacker\skins\LocalAssets")
DEFAULT_XLSX_PATH = Path(r"C:\Users\Jen\Downloads\djmax_songs_with_code.xlsx")
DEFAULT_CHECKPOINT_PATH = Path(os.environ.get("TEMP", os.environ.get("TMPDIR", "/tmp"))) / "djmax_r2_checkpoint.json"

VIDEO_EXTENSIONS = {".mp4", ".avi", ".mov", ".mkv", ".bik"}
ILLEGAL_PATH_CHARS = set('<>:"/\\?*')
SONG_ID_SUFFIX_RE = re.compile(r"\[(\d+)\]$")
SINGLE_PART_ETAG_RE = re.compile(r"^[0-9a-fA-F]{32}$")

DLC_EYECATCH_DIRECT_MAP: Dict[str, Optional[str]] = {
    "Arcaea": "Assets/DLC_Eyecatches/38_3966190_Arcaea_PACK.jpg",
    "Black Square": "Assets/DLC_Eyecatches/09_1300211_BLACK_SQUARE_PACK.jpg",
    "Blue Archive": "Assets/DLC_Eyecatches/36_3653040_Blue_Archive_PACK.jpg",
    "CLEAR PASS": "Assets/DLC_Eyecatches/48_EXTRA_CLEAR_PASS_PREMIUM_TICKET_S1_LEGACY.webp",
    "Chunithm": "Assets/DLC_Eyecatches/18_1472190_CHUNITHM_PACK.jpg",
    "Clazziquai": "Assets/DLC_Eyecatches/08_1300210_Clazziquai_Edition_PACK.jpg",
    "Cytus": "Assets/DLC_Eyecatches/12_1356221_Cytus_Pack.jpg",
    "DNF": "Assets/DLC_Eyecatches/42_5201910_Dungeon_Fighter_PACK.jpg",
    "Deemo": "Assets/DLC_Eyecatches/11_1356220_Deemo_Pack.jpg",
    "ESTiMate": "Assets/DLC_Eyecatches/22_1664550_ESTIMATE_PACK.jpg",
    "EZ2ON": "Assets/DLC_Eyecatches/28_2307470_EZ2ON_PACK.jpg",
    "Emotional Sense": "Assets/DLC_Eyecatches/04_1238760_Emotional_Sense_PACK.jpg",
    "Falcom": "Assets/DLC_Eyecatches/32_2829200_Falcom_PACK.jpg",
    "Girls' Frontline": "Assets/DLC_Eyecatches/19_1472191_GIRLS_FRONTLINE_PACK.jpg",
    "Groove Coaster": "Assets/DLC_Eyecatches/06_1271671_GROOVE_COASTER_PACK.jpg",
    "Guilty Gear": None,
    "Lasting Flare": "Assets/DLC_Eyecatches/65_EXTRA_CLEAR_PASS_PREMIUM_TICKET_S18_HERITAGE.webp",
    "MapleStory": "Assets/DLC_Eyecatches/30_2530380_MapleStory_PACK.jpg",
    "Muse Dash": "Assets/DLC_Eyecatches/25_1958170_Muse_Dash_PACK.jpg",
    "Nexon": "Assets/DLC_Eyecatches/23_1782170_NEXON_PACK.jpg",
    "Ongeki": "Assets/DLC_Eyecatches/40_4496350_O_N_G_E_K_I_PACK.jpg",
    "PLI - 64514 Part.1": "Assets/DLC_Eyecatches/45_EXTRA_PLI_64514_Part_1.png",
    "PLI - 64514 Part.2": "Assets/DLC_Eyecatches/47_EXTRA_PLI_64514_Part_2.png",
    "PLI - LINK": None,
    "PLI - TRIBUTE Vol.2": "Assets/DLC_Eyecatches/46_EXTRA_PLI_TRIBUTE_Vol_2.png",
    "Portable 1": None,
    "Portable 2": None,
    "Portable 3": "Assets/DLC_Eyecatches/21_1568680_Portable_3_PACK.jpg",
    "Respect": None,
    "Respect V": None,
    "Technika 1": "Assets/DLC_Eyecatches/14_1386610_TECHNIKA_PACK.jpg",
    "Technika 2": "Assets/DLC_Eyecatches/15_1386611_TECHNIKA_2_PACK.jpg",
    "Technika 3": "Assets/DLC_Eyecatches/16_1386612_TECHNIKA_3_PACK.jpg",
    "Technika Tune and Q": "Assets/DLC_Eyecatches/26_1958171_TECHNIKA_TUNE_Q_Pack.jpg",
    "Tekken": "Assets/DLC_Eyecatches/34_3222500_TEKKEN_PACK.jpg",
    "Tribute 1": "Assets/DLC_Eyecatches/44_EXTRA_PLI_TRIBUTE_Vol_1.png",
    "Trilogy": "Assets/DLC_Eyecatches/05_1271670_TRILOGY_PACK.jpg",
    "V Extension 1": "Assets/DLC_Eyecatches/01_1080550_V_EXTENSION_PACK.jpg",
    "V Extension 2": "Assets/DLC_Eyecatches/24_1843020_V_EXTENSION_II_PACK.jpg",
    "V Extension 3": "Assets/DLC_Eyecatches/27_2164540_V_EXTENSION_III_PACK.jpg",
    "V Extension 4": "Assets/DLC_Eyecatches/29_2307471_V_EXTENSION_IV_PACK.jpg",
    "V Extension 5": "Assets/DLC_Eyecatches/31_2681820_V_EXTENSION_V_PACK.jpg",
    "V Liberty": "Assets/DLC_Eyecatches/33_3038800_V_LIBERTY_PACK.jpg",
    "V Liberty 2": "Assets/DLC_Eyecatches/35_3371120_V_LIBERTY_II_PACK.jpg",
    "V Liberty 3": "Assets/DLC_Eyecatches/37_3773070_V_LIBERTY_III_PACK.jpg",
    "V Liberty 4": "Assets/DLC_Eyecatches/39_4077430_V_LIBERTY_IV_PACK.jpg",
    "V Liberty 5": "Assets/DLC_Eyecatches/41_4744690_V_LIBERTY_V_PACK.jpg",
    "V Stage": "Assets/DLC_Eyecatches/43_5684650_V_STAGE_PACK.jpg",
}

GEAR_PACK_EYECATCH_MAP: Dict[str, str] = {
    "02": "Assets/DLC_Eyecatches/02_1117550_EXCLUSIVE_GEAR_PACK.jpg",
    "07": "Assets/DLC_Eyecatches/07_1281330_Welcome_to_the_Space_GEAR_PACK.jpg",
    "10": "Assets/DLC_Eyecatches/10_1316550_The_Clear_Blue_Sky_GEAR_PACK.jpg",
    "13": "Assets/DLC_Eyecatches/13_1356222_Lisrim_Gear_Pack.jpg",
    "17": "Assets/DLC_Eyecatches/17_1386616_So_Happy_Gear_Pack.jpg",
    "20": "Assets/DLC_Eyecatches/20_1472192_Tok_Tok_Tok_Gear_Pack.jpg",
}


@dataclass
class SongMetadata:
    song_id: int
    song_code: str
    title_kr: str
    title_en: str
    dlc: str
    artist: str


@dataclass
class RemoteObj:
    key: str
    size: int
    etag: str


@dataclass
class MigrationAction:
    kind: str  # "copy_move", "upload_file", "upload_bytes", "delete_only"
    src_key: Optional[str] = None
    src_path: Optional[Path] = None
    data: Optional[bytes] = None
    dst_key: Optional[str] = None
    delete_src: bool = False
    expected_size: int = 0
    expected_md5: Optional[str] = None
    note: str = ""


@dataclass
class MigrationPlan:
    actions: List[MigrationAction] = field(default_factory=list)
    skipped_identical: int = 0
    collisions_disambiguated: int = 0
    v_stage_songs: int = 0
    vid_full_moved: int = 0
    vid_full_deduped: int = 0
    vid_preview_moved: int = 0
    unpacker_preview_uploads: int = 0
    vid_markers_deleted: int = 0
    dlc_eyecatch_uploads: int = 0
    local_assets_uploads: int = 0
    warnings: List[str] = field(default_factory=list)


def strip_wrapping_quotes(text: str) -> str:
    s = (text or "").strip()
    while len(s) >= 2 and s[0] == '"' and s[-1] == '"':
        s = s[1:-1].strip()
    s = s.replace('""', '"')
    return s


def sanitize_song_segment(text: str) -> str:
    s = strip_wrapping_quotes(text)
    s = s.replace("|", "-")
    out_chars: List[str] = []
    for ch in s:
        if ch in ILLEGAL_PATH_CHARS or ord(ch) < 32:
            out_chars.append("_")
        else:
            out_chars.append(ch)
    cleaned = "".join(out_chars).strip().rstrip(". ")
    return cleaned


def build_v_stage_song_folder_name(meta: SongMetadata) -> str:
    title = sanitize_song_segment(meta.title_en or meta.title_kr)
    artist = sanitize_song_segment(meta.artist)
    if artist:
        base = f"{title} - {artist} [{meta.song_id}]"
    else:
        base = f"{title} [{meta.song_id}]"
    return base.strip().rstrip(". ")


def parse_song_id_from_prefix(song_prefix: str) -> Optional[int]:
    name = song_prefix.rstrip("/").rsplit("/", 1)[-1]
    m = SONG_ID_SUFFIX_RE.search(name)
    return int(m.group(1)) if m else None


def unquote_etag(etag: str) -> str:
    return (etag or "").strip().strip('"')


def is_single_part_etag(etag: str) -> bool:
    return bool(SINGLE_PART_ETAG_RE.match(unquote_etag(etag)))


def file_md5(path: Path) -> str:
    h = hashlib.md5()
    with path.open("rb") as fh:
        while True:
            chunk = fh.read(1024 * 1024)
            if not chunk:
                break
            h.update(chunk)
    return h.hexdigest()


def bytes_md5(data: bytes) -> str:
    return hashlib.md5(data).hexdigest()


def remote_matches_local(obj: RemoteObj, path: Path, known_md5: Optional[str] = None) -> bool:
    size = path.stat().st_size
    if obj.size != size:
        return False
    etag = unquote_etag(obj.etag)
    if is_single_part_etag(etag):
        md5_hex = known_md5 if known_md5 is not None else file_md5(path)
        return etag.lower() == md5_hex.lower()
    return True


def remote_matches_bytes(obj: RemoteObj, data: bytes) -> bool:
    if obj.size != len(data):
        return False
    etag = unquote_etag(obj.etag)
    if is_single_part_etag(etag):
        return etag.lower() == bytes_md5(data).lower()
    return True


def remote_matches_remote(a: RemoteObj, b: RemoteObj) -> bool:
    if a.size != b.size:
        return False
    ea = unquote_etag(a.etag)
    eb = unquote_etag(b.etag)
    if is_single_part_etag(ea) and is_single_part_etag(eb):
        return ea.lower() == eb.lower()
    if ea == eb:
        return True
    # Multipart ETag (<hex>-N): match by exact size when one/both are multipart
    if "-" in ea or "-" in eb:
        return True
    return False


def disambiguate_key(desired_key: str, existing_keys: Set[str], tag: str) -> str:
    if desired_key not in existing_keys:
        return desired_key
    parent, _, name = desired_key.rpartition("/")
    if "." in name:
        stem, _, ext = name.rpartition(".")
        ext_part = f".{ext}"
    else:
        stem, ext_part = name, ""
    candidate = f"{parent}/{stem}_{tag}{ext_part}" if parent else f"{stem}_{tag}{ext_part}"
    idx = 2
    while candidate in existing_keys:
        candidate = (
            f"{parent}/{stem}_{tag}_{idx}{ext_part}"
            if parent
            else f"{stem}_{tag}_{idx}{ext_part}"
        )
        idx += 1
    return candidate


def load_song_metadata(xlsx_path: Path) -> Dict[int, SongMetadata]:
    if openpyxl is None:
        raise RuntimeError("openpyxl is required to parse djmax_songs_with_code.xlsx")
    wb = openpyxl.load_workbook(xlsx_path, read_only=True, data_only=True)
    try:
        ws = wb["Songs"]
        rows = iter(ws.iter_rows(values_only=True))
        header = next(rows, None)
        if not header:
            return {}
        col_idx = {str(h).strip(): i for i, h in enumerate(header) if h is not None}
        id_i = col_idx.get("Song ID", 0)
        code_i = col_idx.get("Song Code", 1)
        kr_i = col_idx.get("Song Name (Korean)", 2)
        en_i = col_idx.get("Song Name (English)", 3)
        dlc_i = col_idx.get("DLC", 4)
        art_i = col_idx.get("Artist", 5)

        out: Dict[int, SongMetadata] = {}
        for r in rows:
            if not r or r[id_i] is None:
                continue
            try:
                sid = int(r[id_i])
            except (TypeError, ValueError):
                continue
            code = str(r[code_i]).strip() if code_i < len(r) and r[code_i] is not None else ""
            kr = str(r[kr_i]) if kr_i < len(r) and r[kr_i] is not None else ""
            en = str(r[en_i]) if en_i < len(r) and r[en_i] is not None else ""
            dlc = str(r[dlc_i]) if dlc_i < len(r) and r[dlc_i] is not None else ""
            artist = str(r[art_i]) if art_i < len(r) and r[art_i] is not None else ""
            out[sid] = SongMetadata(
                song_id=sid,
                song_code=code,
                title_kr=kr,
                title_en=en,
                dlc=dlc,
                artist=artist,
            )
        return out
    finally:
        wb.close()


def index_unpacker_songs(unpacker_songs_dir: Path) -> Dict[str, Path]:
    code_map: Dict[str, Path] = {}
    if not unpacker_songs_dir.is_dir():
        return code_map
    for dlc_dir in sorted(unpacker_songs_dir.iterdir()):
        if not dlc_dir.is_dir():
            continue
        for song_dir in sorted(dlc_dir.iterdir()):
            if song_dir.is_dir():
                code_map[song_dir.name.lower()] = song_dir
    return code_map


def collect_unpacker_preview_files(song_dir: Path, song_code: str) -> List[Tuple[str, Path]]:
    """Collect strictly allowed Preview files from an unpacker song directory.

    Rules:
    - images/covers/song_pic_f_*.png -> flattened to song_pic_f_*.png
    - images/eyecatch.png -> eyecatch.png
    - images/<code>.png -> <code>.png ONLY if eyecatch.png absent or byte-distinct
    - audio/*_preview.ogg (case-insensitive, top-level only) -> <filename>
      (strictly excludes 0-*.ogg, keysounds, _bgm_candidates/)
    - video/*_preview.webm (case-insensitive, top-level only) -> <filename>
      (strictly excludes full *.mp4)
    """
    selected: Dict[str, Path] = {}
    images_dir = song_dir / "images"
    if images_dir.is_dir():
        covers_dir = images_dir / "covers"
        if covers_dir.is_dir():
            for p in sorted(covers_dir.iterdir()):
                if p.is_file() and p.name.lower().startswith("song_pic_f_") and p.suffix.lower() == ".png":
                    selected[p.name] = p
        eyecatch = images_dir / "eyecatch.png"
        eye_md5: Optional[str] = None
        if eyecatch.is_file():
            selected["eyecatch.png"] = eyecatch
            eye_md5 = file_md5(eyecatch)
        code_png = images_dir / f"{song_code}.png"
        if code_png.is_file():
            if eye_md5 is None or file_md5(code_png) != eye_md5:
                selected[code_png.name] = code_png

    audio_dir = song_dir / "audio"
    if audio_dir.is_dir():
        for p in sorted(audio_dir.iterdir()):
            if p.is_file() and p.name.lower().endswith("_preview.ogg"):
                selected[p.name] = p

    video_dir = song_dir / "video"
    if video_dir.is_dir():
        for p in sorted(video_dir.iterdir()):
            if p.is_file() and p.name.lower().endswith("_preview.webm"):
                selected[p.name] = p

    return sorted(selected.items(), key=lambda kv: kv[0].lower())


def synthesize_v_stage_song_json(meta: SongMetadata, folder_name: str, chart_dir: Path) -> bytes:
    charts = sum(1 for p in chart_dir.iterdir() if p.is_file() and p.suffix.lower() == ".pt") if chart_dir.is_dir() else 0
    chart_audio = sum(1 for p in chart_dir.iterdir() if p.is_file() and p.suffix.lower() == ".ogg") if chart_dir.is_dir() else 0
    payload = {
        "DLC": "V Stage",
        "SongId": str(meta.song_id),
        "Title": strip_wrapping_quotes(meta.title_en or meta.title_kr),
        "Artist": strip_wrapping_quotes(meta.artist),
        "SourceArchive": f"V Stage/{folder_name}",
        "Charts": charts,
        "ChartAudio": chart_audio,
        "ImportState": "Restructured and uploaded from V Stage",
    }
    return json.dumps(payload, indent=4, ensure_ascii=False).encode("utf-8")


def build_dlc_eyecatch_map(eyecatches_dir: Path, all_dlc_names: Sequence[str]) -> Dict[str, Any]:
    dlcs_map: Dict[str, Optional[str]] = {}
    for name in sorted(set(all_dlc_names) | set(DLC_EYECATCH_DIRECT_MAP.keys())):
        target = DLC_EYECATCH_DIRECT_MAP.get(name)
        if target is not None:
            rel = target.split("Assets/DLC_Eyecatches/", 1)[-1]
            if not (eyecatches_dir / rel).is_file():
                target = None
        dlcs_map[name] = target

    gear_packs: Dict[str, str] = {}
    for gid, target in sorted(GEAR_PACK_EYECATCH_MAP.items()):
        rel = target.split("Assets/DLC_Eyecatches/", 1)[-1]
        if (eyecatches_dir / rel).is_file():
            gear_packs[gid] = target

    clear_pass_tickets = sorted(
        f"Assets/DLC_Eyecatches/{p.name}"
        for p in eyecatches_dir.iterdir()
        if p.is_file() and "CLEAR_PASS" in p.name
    ) if eyecatches_dir.is_dir() else []

    return {
        "dlcs": dlcs_map,
        "gearPacks": gear_packs,
        "clearPassTickets": clear_pass_tickets,
    }


def _pick_gear_preview_layer(gear_dir: Path, manifest: Dict[str, Any]) -> Optional[str]:
    for layer in manifest.get("frameLayers") or []:
        fname = layer.get("file") if isinstance(layer, dict) else None
        if fname and (gear_dir / fname).is_file():
            return fname
    bg = manifest.get("bg")
    if isinstance(bg, dict):
        fname = bg.get("file")
        if fname and (gear_dir / fname).is_file():
            return fname
    pngs = sorted(p.name for p in gear_dir.glob("*.png"))
    return pngs[0] if pngs else None


def build_local_assets_index(local_assets_dir: Path) -> Dict[str, Any]:
    gears: List[Dict[str, Any]] = []
    gears_root = local_assets_dir / "RespectV" / "gears"
    if gears_root.is_dir():
        for gdir in sorted(p for p in gears_root.iterdir() if p.is_dir()):
            manifest_path = gdir / "manifest.json"
            manifest: Dict[str, Any] = {}
            if manifest_path.is_file():
                manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
            files = [p for p in gdir.rglob("*") if p.is_file()]
            preview_file = _pick_gear_preview_layer(gdir, manifest)
            prefix = f"Assets/LocalAssets/RespectV/gears/{gdir.name}/"
            gears.append(
                {
                    "id": manifest.get("id") or gdir.name,
                    "displayName": manifest.get("displayName") or gdir.name,
                    "category": "RespectV Gears",
                    "accentColor": manifest.get("accentColor") or "#7B8BA5",
                    "fileCount": manifest.get("fileCount") or len(files),
                    "prefix": prefix,
                    "manifestKey": f"{prefix}manifest.json" if manifest_path.is_file() else None,
                    "previewLayerKey": f"{prefix}{preview_file}" if preview_file else None,
                }
            )

    notes: List[Dict[str, Any]] = []
    notes_common = local_assets_dir / "RespectV" / "notes" / "_common"
    if notes_common.is_dir():
        n_files = sorted(p for p in notes_common.rglob("*") if p.is_file())
        n_pngs = [p for p in n_files if p.suffix.lower() == ".png"]
        notes.append(
            {
                "id": "RespectV_notes_common",
                "displayName": "Respect V Common Notes",
                "category": "Notes",
                "accentColor": "#4EA8DE",
                "fileCount": len(n_files),
                "prefix": "Assets/LocalAssets/RespectV/notes/_common/",
                "previewLayerKey": (
                    f"Assets/LocalAssets/RespectV/notes/_common/{n_pngs[0].relative_to(notes_common).as_posix()}"
                    if n_pngs
                    else None
                ),
            }
        )

    technika_skins: List[Dict[str, Any]] = []
    for skin_id, label in [
        ("RespectV_Technika1", "Respect V Technika 1 Skin"),
        ("RespectV_Technika2", "Respect V Technika 2 Skin"),
    ]:
        sdir = local_assets_dir / skin_id
        if sdir.is_dir():
            s_files = [p for p in sdir.rglob("*") if p.is_file()]
            preview_rel = "Note_Basic.png" if (sdir / "Note_Basic.png").is_file() else None
            if preview_rel is None:
                pngs = sorted(p for p in s_files if p.suffix.lower() == ".png")
                if pngs:
                    preview_rel = pngs[0].relative_to(sdir).as_posix()
            technika_skins.append(
                {
                    "id": skin_id,
                    "displayName": label,
                    "category": "Technika Skins",
                    "accentColor": "#2058FC",
                    "fileCount": len(s_files),
                    "prefix": f"Assets/LocalAssets/{skin_id}/",
                    "previewLayerKey": f"Assets/LocalAssets/{skin_id}/{preview_rel}" if preview_rel else None,
                }
            )

    technika_themes: List[Dict[str, Any]] = []
    themes_root = local_assets_dir / "TechnikaThemes"
    if themes_root.is_dir():
        for tdir in sorted(p for p in themes_root.iterdir() if p.is_dir()):
            tjson_path = tdir / "theme.json"
            tdata: Dict[str, Any] = {}
            if tjson_path.is_file():
                tdata = json.loads(tjson_path.read_text(encoding="utf-8"))
            t_files = [p for p in tdir.rglob("*") if p.is_file()]
            preview_name = (tdata.get("files") or {}).get("topBg")
            if not preview_name or not (tdir / preview_name).is_file():
                pngs = sorted(p.name for p in tdir.glob("*.png"))
                preview_name = pngs[0] if pngs else None
            prefix = f"Assets/LocalAssets/TechnikaThemes/{tdir.name}/"
            technika_themes.append(
                {
                    "id": tdata.get("id") or tdir.name,
                    "displayName": tdata.get("displayName") or tdir.name,
                    "category": "Technika Themes",
                    "accentColor": tdata.get("accentColor") or "#2058FC",
                    "fileCount": len(t_files),
                    "prefix": prefix,
                    "themeKey": f"{prefix}theme.json" if tjson_path.is_file() else None,
                    "previewLayerKey": f"{prefix}{preview_name}" if preview_name else None,
                }
            )

    return {
        "gears": gears,
        "notes": notes,
        "technikaSkins": technika_skins,
        "technikaThemes": technika_themes,
    }


class R2ClientPool:
    """Thread-safe S3 client accessor with botocore retries and large single-part threshold."""

    def __init__(self, endpoint: str, bucket: str, access_key: str, secret_key: str, client_override: Any = None):
        self.endpoint = endpoint
        self.bucket = bucket
        self._access_key = access_key
        self._secret_key = secret_key
        self._client_override = client_override
        self._tls = threading.local()
        self.transfer_config = (
            TransferConfig(multipart_threshold=64 * 1024 * 1024, max_concurrency=4)
            if TransferConfig is not None
            else None
        )

    def client(self) -> Any:
        if self._client_override is not None:
            return self._client_override
        if not hasattr(self._tls, "client"):
            self._tls.client = boto3.client(
                "s3",
                endpoint_url=self.endpoint,
                aws_access_key_id=self._access_key,
                aws_secret_access_key=self._secret_key,
                region_name="auto",
                config=BotoConfig(
                    s3={"addressing_style": "path"},
                    max_pool_connections=64,
                    retries={"max_attempts": 5, "mode": "standard"},
                ),
            )
        return self._tls.client

    def list_children(self, prefix: str) -> Tuple[List[str], List[RemoteObj]]:
        s3 = self.client()
        prefixes: List[str] = []
        objs: List[RemoteObj] = []
        kwargs: Dict[str, Any] = {"Bucket": self.bucket, "Prefix": prefix, "Delimiter": "/"}
        while True:
            resp = s3.list_objects_v2(**kwargs)
            prefixes.extend(p["Prefix"] for p in resp.get("CommonPrefixes", []))
            for o in resp.get("Contents", []):
                objs.append(RemoteObj(key=o["Key"], size=int(o["Size"]), etag=str(o.get("ETag", ""))))
            if not resp.get("IsTruncated"):
                break
            kwargs["ContinuationToken"] = resp["NextContinuationToken"]
        return prefixes, objs

    def list_all(self, prefix: str) -> List[RemoteObj]:
        s3 = self.client()
        objs: List[RemoteObj] = []
        kwargs: Dict[str, Any] = {"Bucket": self.bucket, "Prefix": prefix}
        while True:
            resp = s3.list_objects_v2(**kwargs)
            for o in resp.get("Contents", []):
                objs.append(RemoteObj(key=o["Key"], size=int(o["Size"]), etag=str(o.get("ETag", ""))))
            if not resp.get("IsTruncated"):
                break
            kwargs["ContinuationToken"] = resp["NextContinuationToken"]
        return objs

    def head(self, key: str) -> Optional[RemoteObj]:
        s3 = self.client()
        try:
            resp = s3.head_object(Bucket=self.bucket, Key=key)
            return RemoteObj(key=key, size=int(resp["ContentLength"]), etag=str(resp.get("ETag", "")))
        except Exception as exc:
            code = getattr(exc, "response", {}).get("Error", {}).get("Code") if hasattr(exc, "response") else None
            if code in ("404", "NoSuchKey", "NotFound") or isinstance(exc, KeyError):
                return None
            raise

    def copy_object(self, src_key: str, dst_key: str) -> None:
        s3 = self.client()
        s3.copy_object(
            Bucket=self.bucket,
            CopySource={"Bucket": self.bucket, "Key": src_key},
            Key=dst_key,
        )

    def upload_file(self, src_path: Path, dst_key: str) -> None:
        s3 = self.client()
        if self.transfer_config is not None and hasattr(s3, "upload_file"):
            try:
                s3.upload_file(str(src_path), self.bucket, dst_key, Config=self.transfer_config)
                return
            except TypeError:
                pass
        s3.put_object(Bucket=self.bucket, Key=dst_key, Body=src_path.read_bytes())

    def put_bytes(self, dst_key: str, data: bytes, content_type: str = "application/json") -> None:
        s3 = self.client()
        s3.put_object(Bucket=self.bucket, Key=dst_key, Body=data, ContentType=content_type)

    def delete_object(self, key: str) -> None:
        s3 = self.client()
        s3.delete_object(Bucket=self.bucket, Key=key)


def enumerate_r2_song_prefixes(pool: R2ClientPool, workers: int = 24) -> Tuple[List[str], List[str]]:
    dlc_prefixes, _ = pool.list_children("By_DLC/")
    with ThreadPoolExecutor(max_workers=workers) as ex:
        dlc_children = list(ex.map(pool.list_children, dlc_prefixes))
    song_containers: List[str] = []
    for _, (sub_ps, _) in zip(dlc_prefixes, dlc_children):
        for sp in sub_ps:
            if sp.rstrip("/").rsplit("/", 1)[-1] == "Songs":
                song_containers.append(sp)
    with ThreadPoolExecutor(max_workers=workers) as ex:
        sc_children = list(ex.map(pool.list_children, song_containers))
    song_prefixes: List[str] = []
    for _, (s_ps, _) in zip(song_containers, sc_children):
        song_prefixes.extend(s_ps)
    dlc_names = [d.rstrip("/").rsplit("/", 1)[-1] for d in dlc_prefixes]
    return dlc_names, sorted(song_prefixes)


def plan_migration(
    pool: R2ClientPool,
    v_stage_dir: Path,
    dlc_eyecatches_dir: Path,
    unpacker_songs_dir: Path,
    local_assets_dir: Path,
    xlsx_path: Path,
    workers: int = 24,
) -> MigrationPlan:
    plan = MigrationPlan()
    id_to_meta = load_song_metadata(xlsx_path)
    code_to_unpacker = index_unpacker_songs(unpacker_songs_dir)

    dlc_names, song_prefixes = enumerate_r2_song_prefixes(pool, workers=workers)

    with ThreadPoolExecutor(max_workers=workers) as ex:
        song_children_list = list(ex.map(pool.list_children, song_prefixes))

    # Gather Vid/ and Preview/ prefixes to list first (fast)
    prefixes_to_list: List[str] = []
    song_sub_map: Dict[str, Set[str]] = {}
    for sp, (sub_ps, _) in zip(song_prefixes, song_children_list):
        sub_names = {p.rstrip("/").rsplit("/", 1)[-1] for p in sub_ps}
        song_sub_map[sp] = sub_names
        if "Vid" in sub_names:
            prefixes_to_list.append(sp + "Vid/")
        if "Preview" in sub_names:
            prefixes_to_list.append(sp + "Preview/")
        for sub in sub_names:
            if sub != "Vid" and (sub.lower().startswith("vid") or sub.lower() in ("previews", "video")):
                prefixes_to_list.append(sp + sub + "/")

    # Also list existing By_DLC/V Stage/ and Assets/ so uploads are idempotent
    v_stage_existing_list = pool.list_all("By_DLC/V Stage/")
    assets_existing_list = pool.list_all("Assets/")

    prefix_objs: Dict[str, List[RemoteObj]] = {}
    if prefixes_to_list:
        with ThreadPoolExecutor(max_workers=workers) as ex:
            results = list(ex.map(pool.list_all, prefixes_to_list))
        for pfx, objs in zip(prefixes_to_list, results):
            prefix_objs[pfx] = objs

    # Only list Chart and OGG/ for songs that actually have Vid/Full/ files
    chart_prefixes_needed: List[str] = []
    for sp in song_prefixes:
        if "Chart and OGG" in song_sub_map[sp] and any(
            not o.key.endswith("/") and o.key.startswith(sp + "Vid/Full/")
            for o in prefix_objs.get(sp + "Vid/", [])
        ):
            chart_prefixes_needed.append(sp + "Chart and OGG/")
    if chart_prefixes_needed:
        with ThreadPoolExecutor(max_workers=workers) as ex:
            chart_results = list(ex.map(pool.list_all, chart_prefixes_needed))
        for pfx, objs in zip(chart_prefixes_needed, chart_results):
            prefix_objs[pfx] = objs

    # 1. Plan Vid/Full -> Chart and OGG/, Vid/Preview -> Preview/, and Unpacker -> Preview/
    for sp in song_prefixes:
        sub_names = song_sub_map[sp]
        vid_objs = prefix_objs.get(sp + "Vid/", [])
        chart_objs = prefix_objs.get(sp + "Chart and OGG/", [])
        preview_objs = prefix_objs.get(sp + "Preview/", [])

        chart_by_key = {o.key: o for o in chart_objs if not o.key.endswith("/")}
        preview_by_key = {o.key: o for o in preview_objs if not o.key.endswith("/")}
        planned_preview_keys: Dict[str, Tuple[Optional[RemoteObj], Optional[Path]]] = {}

        vid_markers: List[str] = []
        vid_full_files: List[RemoteObj] = []
        vid_preview_files: List[RemoteObj] = []

        for vo in vid_objs:
            if vo.key.endswith("/"):
                vid_markers.append(vo.key)
            elif vo.key.startswith(sp + "Vid/Full/"):
                vid_full_files.append(vo)
            elif vo.key.startswith(sp + "Vid/Preview/"):
                vid_preview_files.append(vo)
            else:
                plan.warnings.append(f"Unexpected Vid key: {vo.key}")

        # Handle Vid/Full/*.mp4 -> Chart and OGG/
        chart_video_objs = [
            o for o in chart_objs
            if not o.key.endswith("/") and Path(o.key).suffix.lower() in VIDEO_EXTENSIONS
        ]
        chart_keys_set = set(chart_by_key.keys())
        for vf in vid_full_files:
            fname = vf.key.rsplit("/", 1)[-1]
            # Check if an identical video already exists anywhere in Chart and OGG/
            identical_existing = next(
                (co for co in chart_video_objs if remote_matches_remote(vf, co)),
                None,
            )
            if identical_existing is not None:
                plan.vid_full_deduped += 1
                plan.actions.append(
                    MigrationAction(
                        kind="delete_only",
                        src_key=vf.key,
                        dst_key=identical_existing.key,
                        delete_src=True,
                        expected_size=identical_existing.size,
                        note=f"Deduped Vid/Full against existing {identical_existing.key}",
                    )
                )
                continue

            desired = sp + "Chart and OGG/" + fname
            if desired in chart_keys_set:
                target = disambiguate_key(desired, chart_keys_set, "vidfull")
                plan.collisions_disambiguated += 1
            else:
                target = desired
            chart_keys_set.add(target)
            plan.vid_full_moved += 1
            plan.actions.append(
                MigrationAction(
                    kind="copy_move",
                    src_key=vf.key,
                    dst_key=target,
                    delete_src=True,
                    expected_size=vf.size,
                    note="Move Vid/Full into Chart and OGG",
                )
            )

        # Handle Vid/Preview/* -> Preview/*
        preview_keys_set = set(preview_by_key.keys())
        for vp in vid_preview_files:
            fname = vp.key.rsplit("/", 1)[-1]
            desired = sp + "Preview/" + fname
            existing = preview_by_key.get(desired)
            if existing is not None:
                if remote_matches_remote(vp, existing):
                    plan.skipped_identical += 1
                    plan.actions.append(
                        MigrationAction(
                            kind="delete_only",
                            src_key=vp.key,
                            dst_key=desired,
                            delete_src=True,
                            expected_size=existing.size,
                            note="Vid/Preview already matches Preview/",
                        )
                    )
                    planned_preview_keys[desired] = (existing, None)
                    continue
                target = disambiguate_key(desired, preview_keys_set, "vidpreview")
                plan.collisions_disambiguated += 1
            else:
                target = desired
            preview_keys_set.add(target)
            plan.vid_preview_moved += 1
            plan.actions.append(
                MigrationAction(
                    kind="copy_move",
                    src_key=vp.key,
                    dst_key=target,
                    delete_src=True,
                    expected_size=vp.size,
                    note="Move Vid/Preview into Preview",
                )
            )
            planned_preview_keys[target] = (vp, None)

        # Handle Unpacker Preview uploads for this song
        sid = parse_song_id_from_prefix(sp)
        meta = id_to_meta.get(sid) if sid is not None else None
        if meta and meta.song_code:
            u_dir = code_to_unpacker.get(meta.song_code.lower())
            if u_dir is not None:
                for fname, local_path in collect_unpacker_preview_files(u_dir, meta.song_code):
                    desired = sp + "Preview/" + fname
                    l_size = local_path.stat().st_size

                    # Check already existing in R2 Preview/
                    if desired in preview_by_key:
                        if remote_matches_local(preview_by_key[desired], local_path):
                            plan.skipped_identical += 1
                            continue
                        target = disambiguate_key(desired, preview_keys_set, "unpacker")
                        plan.collisions_disambiguated += 1
                    elif desired in planned_preview_keys:
                        # Compare against the Vid/Preview object being moved to `desired`
                        moved_remote, _ = planned_preview_keys[desired]
                        if moved_remote is not None and remote_matches_local(moved_remote, local_path):
                            plan.skipped_identical += 1
                            continue
                        target = disambiguate_key(desired, preview_keys_set, "unpacker")
                        plan.collisions_disambiguated += 1
                    else:
                        target = desired

                    preview_keys_set.add(target)
                    plan.unpacker_preview_uploads += 1
                    plan.actions.append(
                        MigrationAction(
                            kind="upload_file",
                            src_path=local_path,
                            dst_key=target,
                            expected_size=l_size,
                            note="Upload unpacker preview file",
                        )
                    )

        # Delete any directory markers under Vid*
        for mk in sorted(vid_markers, key=len, reverse=True):
            plan.vid_markers_deleted += 1
            plan.actions.append(
                MigrationAction(
                    kind="delete_only",
                    src_key=mk,
                    delete_src=True,
                    note="Delete empty Vid directory marker",
                )
            )
        # Also clean any stray non-Vid marker keys if discovered
        for sub in sub_names:
            if sub != "Vid" and (sub.lower().startswith("vid") or sub.lower() in ("previews", "video")):
                for obj in prefix_objs.get(sp + sub + "/", []):
                    if obj.key.endswith("/"):
                        plan.vid_markers_deleted += 1
                        plan.actions.append(
                            MigrationAction(
                                kind="delete_only",
                                src_key=obj.key,
                                delete_src=True,
                                note="Delete stray directory marker",
                            )
                        )

    # 2. Plan V Stage Restructure & Upload
    v_stage_existing = {o.key: o for o in v_stage_existing_list if not o.key.endswith("/")}
    v_stage_dlc_added = False
    if v_stage_dir.is_dir():
        song_dirs = sorted(p for p in v_stage_dir.iterdir() if p.is_dir())
        for sdir in song_dirs:
            m = re.match(r"^(\d+)-(.+)$", sdir.name)
            if not m:
                plan.warnings.append(f"Skipping unrecognized V Stage folder: {sdir.name}")
                continue
            sid = int(m.group(1))
            meta = id_to_meta.get(sid)
            if meta is None:
                plan.warnings.append(f"V Stage ID {sid} missing from xlsx Songs sheet")
                continue
            folder_name = build_v_stage_song_folder_name(meta)
            song_prefix = f"By_DLC/V Stage/Songs/{folder_name}/"
            plan.v_stage_songs += 1
            v_stage_dlc_added = True

            # Chart and OGG/**
            chart_dir = sdir / "Chart and OGG"
            if chart_dir.is_dir():
                for p in sorted(chart_dir.rglob("*")):
                    if p.is_file():
                        rel = p.relative_to(chart_dir).as_posix()
                        dst = f"{song_prefix}Chart and OGG/{rel}"
                        _queue_upload_if_needed(plan, p, dst, v_stage_existing, "V Stage chart/audio")

            # video/*.mp4 -> Chart and OGG/*.mp4
            video_dir = sdir / "video"
            if video_dir.is_dir():
                for p in sorted(video_dir.iterdir()):
                    if p.is_file() and p.suffix.lower() in VIDEO_EXTENSIONS:
                        dst = f"{song_prefix}Chart and OGG/{p.name}"
                        _queue_upload_if_needed(plan, p, dst, v_stage_existing, "V Stage MV -> Chart and OGG")

            # Previews/* -> Preview/*
            previews_dir = sdir / "Previews"
            if previews_dir.is_dir():
                for p in sorted(previews_dir.rglob("*")):
                    if p.is_file():
                        rel = p.relative_to(previews_dir).as_posix()
                        dst = f"{song_prefix}Preview/{rel}"
                        _queue_upload_if_needed(plan, p, dst, v_stage_existing, "V Stage preview")

            # eyecatch.png -> Preview/eyecatch.png
            eye = sdir / "eyecatch.png"
            if eye.is_file():
                dst = f"{song_prefix}Preview/eyecatch.png"
                _queue_upload_if_needed(plan, eye, dst, v_stage_existing, "V Stage eyecatch")

            # keysound-bank-manifest.json
            kbm = sdir / "keysound-bank-manifest.json"
            if kbm.is_file():
                dst = f"{song_prefix}keysound-bank-manifest.json"
                _queue_upload_if_needed(plan, kbm, dst, v_stage_existing, "V Stage keysound manifest")

            # Synthesize song.json
            song_json_bytes = synthesize_v_stage_song_json(meta, folder_name, chart_dir)
            _queue_bytes_if_needed(plan, song_json_bytes, f"{song_prefix}song.json", v_stage_existing, "V Stage song.json")

    # 3. Plan Assets/DLC_Eyecatches/ & Assets/LocalAssets/
    assets_existing = {o.key: o for o in assets_existing_list if not o.key.endswith("/")}
    if dlc_eyecatches_dir.is_dir():
        for p in sorted(dlc_eyecatches_dir.iterdir()):
            if p.is_file():
                dst = f"Assets/DLC_Eyecatches/{p.name}"
                if _queue_upload_if_needed(plan, p, dst, assets_existing, "DLC eyecatch asset"):
                    plan.dlc_eyecatch_uploads += 1
        all_dlcs = list(dlc_names)
        if v_stage_dlc_added and "V Stage" not in all_dlcs:
            all_dlcs.append("V Stage")
        map_bytes = json.dumps(build_dlc_eyecatch_map(dlc_eyecatches_dir, all_dlcs), indent=2, ensure_ascii=False).encode("utf-8")
        if _queue_bytes_if_needed(plan, map_bytes, "Assets/DLC_Eyecatches/dlc_eyecatch_map.json", assets_existing, "DLC eyecatch map"):
            plan.dlc_eyecatch_uploads += 1

    if local_assets_dir.is_dir():
        for p in sorted(local_assets_dir.rglob("*")):
            if p.is_file():
                rel = p.relative_to(local_assets_dir).as_posix()
                dst = f"Assets/LocalAssets/{rel}"
                if _queue_upload_if_needed(plan, p, dst, assets_existing, "LocalAssets file"):
                    plan.local_assets_uploads += 1
        idx_bytes = json.dumps(build_local_assets_index(local_assets_dir), indent=2, ensure_ascii=False).encode("utf-8")
        if _queue_bytes_if_needed(plan, idx_bytes, "Assets/LocalAssets/index.json", assets_existing, "LocalAssets index"):
            plan.local_assets_uploads += 1

    return plan


def _queue_upload_if_needed(
    plan: MigrationPlan,
    src_path: Path,
    dst_key: str,
    existing: Dict[str, RemoteObj],
    note: str,
) -> bool:
    l_size = src_path.stat().st_size
    ex = existing.get(dst_key)
    if ex is not None and remote_matches_local(ex, src_path):
        plan.skipped_identical += 1
        return False
    plan.actions.append(
        MigrationAction(
            kind="upload_file",
            src_path=src_path,
            dst_key=dst_key,
            expected_size=l_size,
            note=note,
        )
    )
    return True


def _queue_bytes_if_needed(
    plan: MigrationPlan,
    data: bytes,
    dst_key: str,
    existing: Dict[str, RemoteObj],
    note: str,
) -> bool:
    ex = existing.get(dst_key)
    if ex is not None and remote_matches_bytes(ex, data):
        plan.skipped_identical += 1
        return False
    plan.actions.append(
        MigrationAction(
            kind="upload_bytes",
            data=data,
            dst_key=dst_key,
            expected_size=len(data),
            expected_md5=bytes_md5(data),
            note=note,
        )
    )
    return True


def load_checkpoint(path: Optional[Path]) -> Set[str]:
    if path is None or not path.is_file():
        return set()
    try:
        data = json.loads(path.read_text(encoding="utf-8"))
        return set(data.get("completed", []))
    except Exception:
        return set()


def save_checkpoint(path: Optional[Path], completed: Set[str]) -> None:
    if path is None:
        return
    path.parent.mkdir(parents=True, exist_ok=True)
    tmp = path.with_suffix(".tmp")
    tmp.write_text(json.dumps({"completed": sorted(completed)}, indent=2), encoding="utf-8")
    tmp.replace(path)


def _action_id(act: MigrationAction) -> str:
    return f"{act.kind}|{act.src_key or ''}|{act.dst_key or ''}|{act.delete_src}"


def execute_action(pool: R2ClientPool, act: MigrationAction) -> str:
    if act.kind == "copy_move":
        assert act.src_key and act.dst_key
        pool.copy_object(act.src_key, act.dst_key)
        head = pool.head(act.dst_key)
        if head is None or head.size != act.expected_size:
            raise RuntimeError(
                f"Destination verification failed for {act.dst_key}: got {head.size if head else None}, expected {act.expected_size}"
            )
        if act.delete_src:
            pool.delete_object(act.src_key)
    elif act.kind == "upload_file":
        assert act.src_path and act.dst_key
        pool.upload_file(act.src_path, act.dst_key)
        head = pool.head(act.dst_key)
        if head is None or head.size != act.expected_size:
            raise RuntimeError(
                f"Upload verification failed for {act.dst_key}: got {head.size if head else None}, expected {act.expected_size}"
            )
    elif act.kind == "upload_bytes":
        assert act.data is not None and act.dst_key
        pool.put_bytes(act.dst_key, act.data)
        head = pool.head(act.dst_key)
        if head is None or head.size != act.expected_size:
            raise RuntimeError(
                f"Bytes upload verification failed for {act.dst_key}: got {head.size if head else None}, expected {act.expected_size}"
            )
    elif act.kind == "delete_only":
        assert act.src_key
        if act.dst_key:
            head = pool.head(act.dst_key)
            if head is None or (act.expected_size > 0 and head.size != act.expected_size):
                raise RuntimeError(
                    f"Refusing to delete {act.src_key}: expected target {act.dst_key} (size={act.expected_size}) missing or mismatched"
                )
        pool.delete_object(act.src_key)
    else:
        raise ValueError(f"Unknown action kind: {act.kind}")
    return _action_id(act)


def apply_plan(
    pool: R2ClientPool,
    plan: MigrationPlan,
    workers: int = 24,
    checkpoint_path: Optional[Path] = None,
) -> int:
    completed = load_checkpoint(checkpoint_path)
    # Run non-marker actions first, then directory-marker deletions last
    primary = [a for a in plan.actions if a.note != "Delete empty Vid directory marker" and a.note != "Delete stray directory marker"]
    markers = [a for a in plan.actions if a.note in ("Delete empty Vid directory marker", "Delete stray directory marker")]

    done_count = 0
    lock = threading.Lock()

    def run_batch(batch: List[MigrationAction]) -> None:
        nonlocal done_count
        pending = [a for a in batch if _action_id(a) not in completed]
        if not pending:
            return
        total_pending = len(pending)
        with ThreadPoolExecutor(max_workers=workers) as ex:
            futs = {ex.submit(execute_action, pool, act): act for act in pending}
            for idx_done, fut in enumerate(as_completed(futs), 1):
                aid = fut.result()
                with lock:
                    completed.add(aid)
                    done_count += 1
                    if checkpoint_path is not None and done_count % 250 == 0:
                        save_checkpoint(checkpoint_path, completed)
                    if idx_done % 500 == 0 or idx_done == total_pending:
                        print(f"[r2_migrate] progress: {idx_done}/{total_pending} in batch (total={done_count})", file=sys.stderr, flush=True)

    run_batch(primary)
    run_batch(markers)
    save_checkpoint(checkpoint_path, completed)
    return done_count


def build_song_preview_index(pool: R2ClientPool, workers: int = 24) -> Dict[str, Dict[str, Any]]:
    """Build Assets/song_preview_index.json from verified live/mock R2 state."""
    _, song_prefixes = enumerate_r2_song_prefixes(pool, workers=workers)

    def inspect_song(sp: str) -> Optional[Tuple[str, Dict[str, Any]]]:
        sid = parse_song_id_from_prefix(sp)
        if sid is None:
            return None
        preview_objs = [o for o in pool.list_all(sp + "Preview/") if not o.key.endswith("/")]
        chart_objs = [o for o in pool.list_all(sp + "Chart and OGG/") if not o.key.endswith("/")]

        eyecatch: Optional[str] = None
        covers: List[str] = []
        code_pngs: List[str] = []
        preview_ogg: Optional[str] = None
        preview_webm: Optional[str] = None

        for o in sorted(preview_objs, key=lambda x: x.key.lower()):
            fname = o.key.rsplit("/", 1)[-1]
            fl = fname.lower()
            if fl == "eyecatch.png":
                eyecatch = o.key
            elif fl.startswith("song_pic_f_") and fl.endswith(".png"):
                covers.append(o.key)
            elif fl.endswith(".png"):
                code_pngs.append(o.key)
            elif fl.endswith(".ogg") and preview_ogg is None:
                preview_ogg = o.key
            elif fl.endswith(".webm") and preview_webm is None:
                preview_webm = o.key

        cover = covers[0] if covers else (code_pngs[0] if code_pngs else None)
        has_mv = any(Path(o.key).suffix.lower() in VIDEO_EXTENSIONS for o in chart_objs)
        return (
            str(sid),
            {
                "eyecatch": eyecatch,
                "cover": cover,
                "previewOgg": preview_ogg,
                "previewWebm": preview_webm,
                "hasMv": has_mv,
            },
        )

    index: Dict[str, Dict[str, Any]] = {}
    with ThreadPoolExecutor(max_workers=workers) as ex:
        for res in ex.map(inspect_song, song_prefixes):
            if res is not None:
                sid_str, entry = res
                index[sid_str] = entry
    return dict(sorted(index.items(), key=lambda kv: int(kv[0])))


def verify_r2_layout(pool: R2ClientPool, workers: int = 24, expected_v_stage_songs: int = 20) -> List[str]:
    """Read-only verification of post-migration R2 invariants. Returns list of failure messages."""
    errors: List[str] = []
    dlc_names, song_prefixes = enumerate_r2_song_prefixes(pool, workers=workers)
    if "V Stage" not in dlc_names:
        errors.append("Missing By_DLC/V Stage/ DLC folder")

    v_stage_prefixes = [sp for sp in song_prefixes if sp.startswith("By_DLC/V Stage/Songs/")]
    if len(v_stage_prefixes) != expected_v_stage_songs:
        errors.append(f"Expected {expected_v_stage_songs} V Stage songs, found {len(v_stage_prefixes)}")

    def check_song(sp: str) -> List[str]:
        errs: List[str] = []
        sub_ps, root_objs = pool.list_children(sp)
        for o in root_objs:
            name = o.key.rsplit("/", 1)[-1].lower()
            if name.startswith("vid") or name in ("previews", "video"):
                errs.append(f"Forbidden leftover key at song root: {o.key}")
            if not o.key.endswith("/") and Path(o.key).suffix.lower() in VIDEO_EXTENSIONS:
                errs.append(f"Stray video outside Chart and OGG: {o.key}")
        for sub_p in sub_ps:
            sname = sub_p.rstrip("/").rsplit("/", 1)[-1]
            sl = sname.lower()
            if sl.startswith("vid") or sl.startswith("previews") or sl.startswith("video"):
                errs.append(f"Forbidden leftover subfolder/marker: {sub_p}")
                continue
            if sname != "Chart and OGG":
                for o in pool.list_all(sub_p):
                    rel_segs = [seg.lower() for seg in o.key[len(sp):].split("/") if seg]
                    if any(seg.startswith("vid") or seg.startswith("previews") or seg.startswith("video") for seg in rel_segs[:-1]):
                        errs.append(f"Forbidden nested directory/marker: {o.key}")
                    if o.key.endswith("/"):
                        if any(seg.startswith("vid") or seg.startswith("previews") or seg.startswith("video") for seg in rel_segs):
                            errs.append(f"Forbidden directory marker: {o.key}")
                        continue
                    if Path(o.key).suffix.lower() in VIDEO_EXTENSIONS:
                        errs.append(f"Stray video outside Chart and OGG: {o.key}")
        if sp.startswith("By_DLC/V Stage/Songs/"):
            sub_names = {p.rstrip("/").rsplit("/", 1)[-1] for p in sub_ps}
            if "Chart and OGG" not in sub_names:
                errs.append(f"V Stage song missing Chart and OGG/: {sp}")
            if "Preview" not in sub_names:
                errs.append(f"V Stage song missing Preview/: {sp}")
            if not any(o.key.endswith("/song.json") for o in root_objs):
                errs.append(f"V Stage song missing song.json: {sp}")
            chart_objs = pool.list_all(sp + "Chart and OGG/")
            if not any(Path(o.key).suffix.lower() in VIDEO_EXTENSIONS for o in chart_objs if not o.key.endswith("/")):
                errs.append(f"V Stage song missing full MV in Chart and OGG/: {sp}")
        return errs

    with ThreadPoolExecutor(max_workers=workers) as ex:
        for res in ex.map(check_song, song_prefixes):
            errors.extend(res)

    s3 = pool.client()
    for required_asset in (
        "Assets/DLC_Eyecatches/dlc_eyecatch_map.json",
        "Assets/LocalAssets/index.json",
        "Assets/song_preview_index.json",
    ):
        head = pool.head(required_asset)
        if head is None:
            errors.append(f"Missing required asset index: {required_asset}")
        else:
            try:
                raw = s3.get_object(Bucket=pool.bucket, Key=required_asset)["Body"].read()
                json.loads(raw.decode("utf-8"))
            except Exception as exc:
                errors.append(f"Invalid JSON in {required_asset}: {exc}")

    return errors


def load_r2_credentials(config_path: Path) -> Dict[str, str]:
    data = json.loads(config_path.read_text(encoding="utf-8"))
    return {
        "endpoint": data["endpoint"],
        "bucket": data["bucket"],
        "access_key_id": data["access_key_id"],
        "secret_access_key": data["secret_access_key"],
    }


def summarize_plan(plan: MigrationPlan) -> Dict[str, Any]:
    return {
        "total_actions": len(plan.actions),
        "copy_move": sum(1 for a in plan.actions if a.kind == "copy_move"),
        "upload_file": sum(1 for a in plan.actions if a.kind == "upload_file"),
        "upload_bytes": sum(1 for a in plan.actions if a.kind == "upload_bytes"),
        "delete_only": sum(1 for a in plan.actions if a.kind == "delete_only"),
        "skipped_identical": plan.skipped_identical,
        "collisions_disambiguated": plan.collisions_disambiguated,
        "v_stage_songs": plan.v_stage_songs,
        "vid_full_moved": plan.vid_full_moved,
        "vid_full_deduped": plan.vid_full_deduped,
        "vid_preview_moved": plan.vid_preview_moved,
        "unpacker_preview_uploads": plan.unpacker_preview_uploads,
        "vid_markers_deleted": plan.vid_markers_deleted,
        "dlc_eyecatch_uploads": plan.dlc_eyecatch_uploads,
        "local_assets_uploads": plan.local_assets_uploads,
        "warnings": plan.warnings,
    }


def main(argv: Optional[Sequence[str]] = None) -> int:
    parser = argparse.ArgumentParser(description="DJMAX-Stash R2 migration & asset upload tool")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--dry-run", action="store_true", help="Plan and print counts without modifying R2 (default)")
    mode.add_argument("--apply", action="store_true", help="Execute migration, upload assets, and update song_preview_index.json")
    mode.add_argument("--verify-only", action="store_true", help="Read-only verification of post-migration R2 invariants")

    parser.add_argument("--checkpoint", type=Path, default=DEFAULT_CHECKPOINT_PATH, help="Checkpoint JSON path")
    parser.add_argument("--r2-config", type=Path, default=DEFAULT_R2_CONFIG, help="Path to r2.local.json")
    parser.add_argument("--workers", type=int, default=24, help="Concurrent S3 worker threads")
    parser.add_argument("--v-stage-dir", type=Path, default=DEFAULT_V_STAGE_DIR)
    parser.add_argument("--dlc-eyecatches-dir", type=Path, default=DEFAULT_DLC_EYECATCHES_DIR)
    parser.add_argument("--unpacker-songs-dir", type=Path, default=DEFAULT_UNPACKER_SONGS_DIR)
    parser.add_argument("--local-assets-dir", type=Path, default=DEFAULT_LOCAL_ASSETS_DIR)
    parser.add_argument("--xlsx-path", type=Path, default=DEFAULT_XLSX_PATH)
    args = parser.parse_args(argv)

    creds = load_r2_credentials(args.r2_config)
    pool = R2ClientPool(
        endpoint=creds["endpoint"],
        bucket=creds["bucket"],
        access_key=creds["access_key_id"],
        secret_key=creds["secret_access_key"],
    )

    if args.verify_only:
        t0 = time.time()
        errors = verify_r2_layout(pool, workers=args.workers)
        result = {"ok": len(errors) == 0, "error_count": len(errors), "errors": errors[:50], "elapsed_s": round(time.time() - t0, 2)}
        print(json.dumps(result, indent=2, ensure_ascii=False))
        return 0 if not errors else 2

    t0 = time.time()
    plan = plan_migration(
        pool=pool,
        v_stage_dir=args.v_stage_dir,
        dlc_eyecatches_dir=args.dlc_eyecatches_dir,
        unpacker_songs_dir=args.unpacker_songs_dir,
        local_assets_dir=args.local_assets_dir,
        xlsx_path=args.xlsx_path,
        workers=args.workers,
    )
    summary = summarize_plan(plan)

    if not args.apply:
        summary["mode"] = "dry-run"
        summary["elapsed_s"] = round(time.time() - t0, 2)
        print(json.dumps(summary, indent=2, ensure_ascii=False))
        return 0

    executed = apply_plan(pool, plan, workers=args.workers, checkpoint_path=args.checkpoint)
    preview_index = build_song_preview_index(pool, workers=args.workers)
    index_bytes = json.dumps(preview_index, indent=2, ensure_ascii=False).encode("utf-8")
    pool.put_bytes("Assets/song_preview_index.json", index_bytes, content_type="application/json")
    head = pool.head("Assets/song_preview_index.json")
    if head is None or head.size != len(index_bytes):
        raise RuntimeError("Failed to verify Assets/song_preview_index.json upload")

    summary["mode"] = "apply"
    summary["actions_executed"] = executed
    summary["song_preview_index_entries"] = len(preview_index)
    summary["elapsed_s"] = round(time.time() - t0, 2)
    print(json.dumps(summary, indent=2, ensure_ascii=False))
    return 0


if __name__ == "__main__":
    sys.exit(main())
