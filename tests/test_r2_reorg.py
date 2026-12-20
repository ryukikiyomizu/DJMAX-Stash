import hashlib
import io
import json
import sys
import tempfile
import unittest
from pathlib import Path
from typing import Any, Dict, List, Optional, Tuple

import openpyxl

REPO_ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(REPO_ROOT / "tools"))

import r2_migrate  # noqa: E402


class MockS3Client:
    """Thread-safe in-memory S3 mock implementing boto3 methods used by r2_migrate."""

    def __init__(self) -> None:
        self.objects: Dict[str, Tuple[bytes, str]] = {}  # key -> (data, etag)
        self.fail_head_for: set[str] = set()
        self.delete_log: List[str] = []

    def put_raw(self, key: str, data: bytes, etag: Optional[str] = None) -> None:
        if etag is None:
            etag = f'"{hashlib.md5(data).hexdigest()}"'
        self.objects[key] = (data, etag)

    def list_objects_v2(self, Bucket: str, Prefix: str = "", Delimiter: Optional[str] = None, ContinuationToken: Optional[str] = None, MaxKeys: int = 1000) -> Dict[str, Any]:
        matching = sorted(k for k in self.objects.keys() if k.startswith(Prefix))
        if not Delimiter:
            contents = [
                {"Key": k, "Size": len(self.objects[k][0]), "ETag": self.objects[k][1]}
                for k in matching
            ]
            return {"Contents": contents, "IsTruncated": False}

        common_prefixes = set()
        contents = []
        for k in matching:
            rest = k[len(Prefix):]
            if Delimiter in rest:
                sub = rest.split(Delimiter, 1)[0]
                common_prefixes.add(Prefix + sub + Delimiter)
            else:
                contents.append({"Key": k, "Size": len(self.objects[k][0]), "ETag": self.objects[k][1]})
        return {
            "CommonPrefixes": [{"Prefix": p} for p in sorted(common_prefixes)],
            "Contents": contents,
            "IsTruncated": False,
        }

    def head_object(self, Bucket: str, Key: str) -> Dict[str, Any]:
        if Key in self.fail_head_for or Key not in self.objects:
            raise KeyError(Key)
        data, etag = self.objects[Key]
        return {"ContentLength": len(data), "ETag": etag}

    def get_object(self, Bucket: str, Key: str) -> Dict[str, Any]:
        if Key not in self.objects:
            raise KeyError(Key)
        data, etag = self.objects[Key]
        return {"Body": io.BytesIO(data), "ContentLength": len(data), "ETag": etag}

    def copy_object(self, Bucket: str, CopySource: Dict[str, str], Key: str) -> Dict[str, Any]:
        src = CopySource["Key"]
        if src not in self.objects:
            raise KeyError(src)
        data, etag = self.objects[src]
        self.objects[Key] = (data, etag)
        return {"CopyObjectResult": {"ETag": etag}}

    def put_object(self, Bucket: str, Key: str, Body: bytes, **kwargs: Any) -> Dict[str, Any]:
        if isinstance(Body, (bytes, bytearray)):
            data = bytes(Body)
        else:
            data = Body.read()
        etag = f'"{hashlib.md5(data).hexdigest()}"'
        self.objects[Key] = (data, etag)
        return {"ETag": etag}

    def upload_file(self, Filename: str, Bucket: str, Key: str, **kwargs: Any) -> None:
        data = Path(Filename).read_bytes()
        self.put_object(Bucket=Bucket, Key=Key, Body=data)

    def delete_object(self, Bucket: str, Key: str) -> Dict[str, Any]:
        self.delete_log.append(Key)
        self.objects.pop(Key, None)
        return {}


def write_test_xlsx(path: Path, rows: List[Tuple[int, str, str, str, str, str]]) -> None:
    wb = openpyxl.Workbook()
    ws = wb.active
    ws.title = "Songs"
    ws.append(["Song ID", "Song Code", "Song Name (Korean)", "Song Name (English)", "DLC", "Artist"])
    for r in rows:
        ws.append(list(r))
    wb.save(path)
    wb.close()


class TestR2Reorg(unittest.TestCase):
    def setUp(self) -> None:
        self.tmp = tempfile.TemporaryDirectory()
        self.root = Path(self.tmp.name)
        self.v_stage = self.root / "V Stage"
        self.eyecatches = self.root / "djmax-dlc-eyecatches"
        self.unpacker_songs = self.root / "unpacker_songs"
        self.local_assets = self.root / "LocalAssets"
        self.xlsx = self.root / "djmax_songs_with_code.xlsx"
        self.checkpoint = self.root / "checkpoint.json"

        self.v_stage.mkdir()
        self.eyecatches.mkdir()
        self.unpacker_songs.mkdir()
        self.local_assets.mkdir()

        write_test_xlsx(
            self.xlsx,
            [
                (100, "testdedupe", "테스트", "Test Dedupe", "Blue Archive", "Tester"),
                (101, "testmultipart", "멀티", "Test Multipart", "Blue Archive", "Tester"),
                (102, "testcollision", "충돌", "Test Collision", "Arcaea", "Tester"),
                (103, "testunpacker", "언팩", "Test Unpacker", "Arcaea", "Tester"),
                (857, "eternalpromise", "영원", '"NB RANGER : Eternal Promise (feat. A.MON, JUNGMATO)"', "V STAGE PACK", "NieN"),
                (861, "loaditup", "로드", '"Load It Up | Remix? <v1>."', "V STAGE PACK", "MINIMONSTER... "),
            ],
        )

    def tearDown(self) -> None:
        self.tmp.cleanup()

    def test_sanitization_and_v_stage_folder_naming(self) -> None:
        meta = r2_migrate.load_song_metadata(self.xlsx)
        self.assertEqual(
            r2_migrate.build_v_stage_song_folder_name(meta[857]),
            "NB RANGER _ Eternal Promise (feat. A.MON, JUNGMATO) - NieN [857]",
        )
        self.assertEqual(
            r2_migrate.build_v_stage_song_folder_name(meta[861]),
            "Load It Up - Remix_ _v1_ - MINIMONSTER [861]",
        )
        self.assertEqual(
            r2_migrate.sanitize_song_segment('  ""Quoted | Name<>:"/\\?*..  '),
            "_Quoted - Name________",
        )
        self.assertEqual(
            r2_migrate.sanitize_song_segment('  ""Clean | Title""  '),
            "Clean - Title",
        )

    def test_v_stage_restructure_and_upload(self) -> None:
        s857 = self.v_stage / "0857-eternalpromise"
        (s857 / "Chart and OGG").mkdir(parents=True)
        (s857 / "Previews").mkdir(parents=True)
        (s857 / "video").mkdir(parents=True)
        (s857 / "Chart and OGG" / "0-eternalpromise.ogg").write_bytes(b"oggdata")
        (s857 / "Chart and OGG" / "eternalpromise_4b_nm.pt").write_bytes(b"ptdata")
        (s857 / "video" / "eternalpromise.mp4").write_bytes(b"mp4full")
        (s857 / "Previews" / "eternalpromise_preview.ogg").write_bytes(b"prevogg")
        (s857 / "Previews" / "eternalpromise_preview.webm").write_bytes(b"prevwebm")
        (s857 / "Previews" / "song_pic_f_eternalpromise_01.png").write_bytes(b"cover1")
        (s857 / "eyecatch.png").write_bytes(b"eyecatch1")
        (s857 / "keysound-bank-manifest.json").write_text('{"songId":857}', encoding="utf-8")

        s3 = MockS3Client()
        pool = r2_migrate.R2ClientPool("http://mock", "djmax", "k", "s", client_override=s3)
        plan = r2_migrate.plan_migration(
            pool, self.v_stage, self.eyecatches, self.unpacker_songs, self.local_assets, self.xlsx, workers=2
        )
        self.assertEqual(plan.v_stage_songs, 1)
        r2_migrate.apply_plan(pool, plan, workers=2, checkpoint_path=self.checkpoint)

        base = "By_DLC/V Stage/Songs/NB RANGER _ Eternal Promise (feat. A.MON, JUNGMATO) - NieN [857]/"
        self.assertIn(base + "Chart and OGG/0-eternalpromise.ogg", s3.objects)
        self.assertIn(base + "Chart and OGG/eternalpromise_4b_nm.pt", s3.objects)
        self.assertIn(base + "Chart and OGG/eternalpromise.mp4", s3.objects)
        self.assertIn(base + "Preview/eternalpromise_preview.ogg", s3.objects)
        self.assertIn(base + "Preview/eternalpromise_preview.webm", s3.objects)
        self.assertIn(base + "Preview/song_pic_f_eternalpromise_01.png", s3.objects)
        self.assertIn(base + "Preview/eyecatch.png", s3.objects)
        self.assertIn(base + "keysound-bank-manifest.json", s3.objects)
        self.assertIn(base + "song.json", s3.objects)

        sj = json.loads(s3.objects[base + "song.json"][0].decode("utf-8"))
        self.assertEqual(sj["DLC"], "V Stage")
        self.assertEqual(sj["SongId"], "857")
        self.assertEqual(sj["Title"], "NB RANGER : Eternal Promise (feat. A.MON, JUNGMATO)")
        self.assertEqual(sj["Artist"], "NieN")
        self.assertEqual(sj["Charts"], 1)
        self.assertEqual(sj["ChartAudio"], 1)

        # Zero Previews/ or video/ keys uploaded
        self.assertFalse(any("/Previews/" in k or "/video/" in k for k in s3.objects))

    def test_vid_full_dedupe_multipart_collision_and_verify_before_delete(self) -> None:
        s3 = MockS3Client()
        # 1. Single-part MD5 dedupe: Vid/Full/foo.mp4 == Chart and OGG/foo_full.mp4
        p1 = "By_DLC/Blue Archive/Songs/Test Dedupe [100]/"
        s3.put_raw(p1 + "Chart and OGG/foo_full.mp4", b"identical-mv-bytes")
        s3.put_raw(p1 + "Vid/Full/foo.mp4", b"identical-mv-bytes")

        # 2. Multipart ETag dedupe: same size + <hex>-N ETag
        p2 = "By_DLC/Blue Archive/Songs/Test Multipart [101]/"
        s3.put_raw(p2 + "Chart and OGG/bar_full.mp4", b"A" * 500, etag='"0123456789abcdef0123456789abcdef-4"')
        s3.put_raw(p2 + "Vid/Full/bar.mp4", b"A" * 500, etag='"0123456789abcdef0123456789abcdef-4"')

        # 3. Collision fallback: Chart and OGG/baz.mp4 exists with DIFFERENT bytes -> preserve & copy to baz_vidfull.mp4
        p3 = "By_DLC/Arcaea/Songs/Test Collision [102]/"
        s3.put_raw(p3 + "Chart and OGG/baz.mp4", b"existing-different-mv")
        s3.put_raw(p3 + "Vid/Full/baz.mp4", b"new-vidfull-mv-content")
        s3.put_raw(p3 + "Vid/Full/", b"")
        s3.put_raw(p3 + "Vid/", b"")

        pool = r2_migrate.R2ClientPool("http://mock", "djmax", "k", "s", client_override=s3)
        plan = r2_migrate.plan_migration(
            pool, self.v_stage, self.eyecatches, self.unpacker_songs, self.local_assets, self.xlsx, workers=2
        )
        self.assertEqual(plan.vid_full_deduped, 2)
        self.assertEqual(plan.vid_full_moved, 1)
        self.assertEqual(plan.collisions_disambiguated, 1)
        self.assertEqual(plan.vid_markers_deleted, 2)

        r2_migrate.apply_plan(pool, plan, workers=2, checkpoint_path=self.checkpoint)

        self.assertNotIn(p1 + "Vid/Full/foo.mp4", s3.objects)
        self.assertIn(p1 + "Chart and OGG/foo_full.mp4", s3.objects)
        self.assertNotIn(p2 + "Vid/Full/bar.mp4", s3.objects)
        self.assertIn(p2 + "Chart and OGG/bar_full.mp4", s3.objects)

        # Collision preserved existing and wrote disambiguated file
        self.assertEqual(s3.objects[p3 + "Chart and OGG/baz.mp4"][0], b"existing-different-mv")
        self.assertEqual(s3.objects[p3 + "Chart and OGG/baz_vidfull.mp4"][0], b"new-vidfull-mv-content")
        self.assertNotIn(p3 + "Vid/Full/baz.mp4", s3.objects)
        self.assertNotIn(p3 + "Vid/", s3.objects)
        self.assertNotIn(p3 + "Vid/Full/", s3.objects)

    def test_delete_aborts_if_destination_head_verification_fails(self) -> None:
        s3 = MockS3Client()
        p = "By_DLC/Arcaea/Songs/Test Collision [102]/"
        s3.put_raw(p + "Vid/Full/only.mp4", b"mv-payload")
        s3.fail_head_for.add(p + "Chart and OGG/only.mp4")

        pool = r2_migrate.R2ClientPool("http://mock", "djmax", "k", "s", client_override=s3)
        act = r2_migrate.MigrationAction(
            kind="copy_move",
            src_key=p + "Vid/Full/only.mp4",
            dst_key=p + "Chart and OGG/only.mp4",
            delete_src=True,
            expected_size=len(b"mv-payload"),
        )
        with self.assertRaises(RuntimeError):
            r2_migrate.execute_action(pool, act)
        # Source key MUST NOT be deleted when verification fails!
        self.assertIn(p + "Vid/Full/only.mp4", s3.objects)

    def test_unpacker_preview_filters_and_eyecatch_dedupe(self) -> None:
        # Song 103 in R2 has Vid/Preview/testunpacker_preview.ogg (identical to unpacker) + Vid/ marker
        s3 = MockS3Client()
        p = "By_DLC/Arcaea/Songs/Test Unpacker [103]/"
        s3.put_raw(p + "Chart and OGG/0-testunpacker.ogg", b"mainogg")
        s3.put_raw(p + "Vid/", b"")
        s3.put_raw(p + "Vid/Preview/", b"")
        s3.put_raw(p + "Vid/Preview/testunpacker_preview.ogg", b"same-preview-ogg")
        s3.put_raw(p + "Vid/Preview/testunpacker_preview.webm", b"r2-webm")

        u = self.unpacker_songs / "ARCAEA" / "testunpacker"
        (u / "images" / "covers").mkdir(parents=True)
        (u / "audio" / "_bgm_candidates").mkdir(parents=True)
        (u / "video").mkdir(parents=True)

        (u / "images" / "covers" / "song_pic_f_testunpacker_01.png").write_bytes(b"cover01")
        (u / "images" / "covers" / "song_pic_f_testunpacker_02.png").write_bytes(b"cover02")
        (u / "images" / "eyecatch.png").write_bytes(b"eye-bytes")
        # Identical code.png should be skipped; let's test distinct code.png in another song or test both
        (u / "images" / "testunpacker.png").write_bytes(b"eye-bytes")
        (u / "audio" / "testunpacker_preview.ogg").write_bytes(b"same-preview-ogg")
        (u / "audio" / "0-testunpacker.ogg").write_bytes(b"exclude-keysound")
        (u / "audio" / "1-synth.ogg").write_bytes(b"exclude-keysound-2")
        (u / "audio" / "_bgm_candidates" / "cand_1.ogg").write_bytes(b"exclude-bgm")
        (u / "video" / "testunpacker_preview.webm").write_bytes(b"different-webm")
        (u / "video" / "testunpacker.mp4").write_bytes(b"exclude-full-mp4")

        # Song 100 has distinct <code>.png
        u100 = self.unpacker_songs / "BLUE ARCHIVE" / "testdedupe"
        (u100 / "images").mkdir(parents=True)
        (u100 / "images" / "eyecatch.png").write_bytes(b"eye-100")
        (u100 / "images" / "testdedupe.png").write_bytes(b"distinct-code-png")
        s3.put_raw("By_DLC/Blue Archive/Songs/Test Dedupe [100]/Chart and OGG/a.mp4", b"mv100")

        pool = r2_migrate.R2ClientPool("http://mock", "djmax", "k", "s", client_override=s3)
        plan = r2_migrate.plan_migration(
            pool, self.v_stage, self.eyecatches, self.unpacker_songs, self.local_assets, self.xlsx, workers=2
        )
        r2_migrate.apply_plan(pool, plan, workers=2, checkpoint_path=self.checkpoint)

        # Identical code.png skipped, covers flattened, keysounds & full mp4 excluded
        self.assertIn(p + "Preview/song_pic_f_testunpacker_01.png", s3.objects)
        self.assertIn(p + "Preview/song_pic_f_testunpacker_02.png", s3.objects)
        self.assertIn(p + "Preview/eyecatch.png", s3.objects)
        self.assertNotIn(p + "Preview/testunpacker.png", s3.objects)
        self.assertIn(p + "Preview/testunpacker_preview.ogg", s3.objects)
        self.assertIn(p + "Preview/testunpacker_preview.webm", s3.objects)
        # Distinct unpacker webm preserved r2-webm and wrote disambiguated _unpacker.webm
        self.assertEqual(s3.objects[p + "Preview/testunpacker_preview.webm"][0], b"r2-webm")
        self.assertEqual(s3.objects[p + "Preview/testunpacker_preview_unpacker.webm"][0], b"different-webm")
        self.assertNotIn(p + "Preview/0-testunpacker.ogg", s3.objects)
        self.assertNotIn(p + "Preview/1-synth.ogg", s3.objects)
        self.assertNotIn(p + "Preview/cand_1.ogg", s3.objects)
        self.assertNotIn(p + "Preview/testunpacker.mp4", s3.objects)
        self.assertNotIn(p + "Vid/", s3.objects)
        self.assertNotIn(p + "Vid/Preview/", s3.objects)

        # Distinct code.png uploaded for song 100
        self.assertIn("By_DLC/Blue Archive/Songs/Test Dedupe [100]/Preview/eyecatch.png", s3.objects)
        self.assertIn("By_DLC/Blue Archive/Songs/Test Dedupe [100]/Preview/testdedupe.png", s3.objects)

    def test_assets_indexes_and_verify_only(self) -> None:
        # Populate minimal DLC eyecatches + LocalAssets + 20 V Stage songs? Use expected_v_stage_songs=1 for quick test
        (self.eyecatches / "38_3966190_Arcaea_PACK.jpg").write_bytes(b"jpg1")
        (self.eyecatches / "02_1117550_EXCLUSIVE_GEAR_PACK.jpg").write_bytes(b"jpg2")
        (self.eyecatches / "manifest.json").write_text("[]", encoding="utf-8")

        gear_dir = self.local_assets / "RespectV" / "gears" / "GearAlice"
        gear_dir.mkdir(parents=True)
        (gear_dir / "manifest.json").write_text(
            json.dumps({
                "id": "GearAlice",
                "displayName": "Alice",
                "accentColor": "#C79855",
                "fileCount": 2,
                "frameLayers": [{"file": "body.png"}],
            }),
            encoding="utf-8",
        )
        (gear_dir / "body.png").write_bytes(b"gearpng")

        notes_dir = self.local_assets / "RespectV" / "notes" / "_common"
        notes_dir.mkdir(parents=True)
        (notes_dir / "note.png").write_bytes(b"notepng")

        t1_dir = self.local_assets / "RespectV_Technika1"
        t1_dir.mkdir(parents=True)
        (t1_dir / "Note_Basic.png").write_bytes(b"t1png")

        theme_dir = self.local_assets / "TechnikaThemes" / "Technika1"
        theme_dir.mkdir(parents=True)
        (theme_dir / "theme.json").write_text(
            json.dumps({"id": "Technika1", "displayName": "Technika 1", "accentColor": "#173CB7", "files": {"topBg": "top_bg.png"}}),
            encoding="utf-8",
        )
        (theme_dir / "top_bg.png").write_bytes(b"topbg")

        s857 = self.v_stage / "0857-eternalpromise"
        (s857 / "Chart and OGG").mkdir(parents=True)
        (s857 / "Previews").mkdir(parents=True)
        (s857 / "video").mkdir(parents=True)
        (s857 / "Chart and OGG" / "0-eternalpromise.ogg").write_bytes(b"ogg")
        (s857 / "video" / "eternalpromise.mp4").write_bytes(b"mp4")
        (s857 / "Previews" / "eternalpromise_preview.ogg").write_bytes(b"pogg")
        (s857 / "eyecatch.png").write_bytes(b"eye")

        s3 = MockS3Client()
        s3.put_raw("By_DLC/Arcaea/Songs/Song A [103]/Chart and OGG/a.pt", b"pt")
        s3.put_raw("By_DLC/Arcaea/Songs/Song A [103]/Preview/song_pic_f_a_01.png", b"cov")

        pool = r2_migrate.R2ClientPool("http://mock", "djmax", "k", "s", client_override=s3)
        plan = r2_migrate.plan_migration(
            pool, self.v_stage, self.eyecatches, self.unpacker_songs, self.local_assets, self.xlsx, workers=2
        )
        r2_migrate.apply_plan(pool, plan, workers=2, checkpoint_path=self.checkpoint)

        # Build & upload song_preview_index.json
        sp_idx = r2_migrate.build_song_preview_index(pool, workers=2)
        pool.put_bytes("Assets/song_preview_index.json", json.dumps(sp_idx).encode("utf-8"))

        self.assertIn("857", sp_idx)
        self.assertTrue(sp_idx["857"]["hasMv"])
        self.assertIsNotNone(sp_idx["857"]["eyecatch"])
        self.assertEqual(sp_idx["103"]["cover"], "By_DLC/Arcaea/Songs/Song A [103]/Preview/song_pic_f_a_01.png")
        self.assertFalse(sp_idx["103"]["hasMv"])

        # DLC eyecatch map check
        dlc_map = json.loads(s3.objects["Assets/DLC_Eyecatches/dlc_eyecatch_map.json"][0].decode("utf-8"))
        self.assertEqual(dlc_map["dlcs"]["Arcaea"], "Assets/DLC_Eyecatches/38_3966190_Arcaea_PACK.jpg")
        self.assertIsNone(dlc_map["dlcs"]["Portable 1"])
        self.assertEqual(dlc_map["gearPacks"]["02"], "Assets/DLC_Eyecatches/02_1117550_EXCLUSIVE_GEAR_PACK.jpg")

        # LocalAssets index check
        la_idx = json.loads(s3.objects["Assets/LocalAssets/index.json"][0].decode("utf-8"))
        self.assertEqual(la_idx["gears"][0]["id"], "GearAlice")
        self.assertEqual(la_idx["gears"][0]["previewLayerKey"], "Assets/LocalAssets/RespectV/gears/GearAlice/body.png")
        self.assertEqual(len(la_idx["notes"]), 1)
        self.assertEqual(len(la_idx["technikaSkins"]), 1)
        self.assertEqual(len(la_idx["technikaThemes"]), 1)

        # Verify-only passes cleanly
        self.assertEqual(r2_migrate.verify_r2_layout(pool, workers=2, expected_v_stage_songs=1), [])

        # Verify-only catches leftover Vid/, Previews/, video/, and stray .mp4 outside Chart and OGG/
        s3.put_raw("By_DLC/Arcaea/Songs/Song A [103]/Vid/", b"")
        s3.put_raw("By_DLC/Arcaea/Songs/Song A [103]/Previews/old.ogg", b"x")
        s3.put_raw("By_DLC/Arcaea/Songs/Song A [103]/video/stray.mp4", b"x")
        s3.put_raw("By_DLC/Arcaea/Songs/Song A [103]/Preview/bad.mp4", b"x")
        errs = r2_migrate.verify_r2_layout(pool, workers=2, expected_v_stage_songs=1)
        self.assertTrue(any("Vid" in e for e in errs))
        self.assertTrue(any("Previews" in e for e in errs))
        self.assertTrue(any("video" in e for e in errs))
        self.assertTrue(any("bad.mp4" in e for e in errs))

        # Re-running plan_migration on clean state produces 0 actions (idempotent)
        for bad in [
            "By_DLC/Arcaea/Songs/Song A [103]/Vid/",
            "By_DLC/Arcaea/Songs/Song A [103]/Previews/old.ogg",
            "By_DLC/Arcaea/Songs/Song A [103]/video/stray.mp4",
            "By_DLC/Arcaea/Songs/Song A [103]/Preview/bad.mp4",
        ]:
            s3.objects.pop(bad, None)
        plan2 = r2_migrate.plan_migration(
            pool, self.v_stage, self.eyecatches, self.unpacker_songs, self.local_assets, self.xlsx, workers=2
        )
        self.assertEqual(len(plan2.actions), 0)


if __name__ == "__main__":
    unittest.main()
