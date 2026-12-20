use crate::core::util::normalise_prefix;
use md5::{Digest, Md5};
use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use url::Url;

#[derive(Clone)]
pub struct DemoObject {
    pub data: Vec<u8>,
    pub etag: String,
}

#[derive(Clone)]
pub struct MockStashServer {
    pub addr: SocketAddr,
    pub url: String,
    pub token: String,
}

fn make_obj(data: Vec<u8>) -> DemoObject {
    let mut hasher = Md5::new();
    hasher.update(&data);
    let etag = format!("{:x}", hasher.finalize());
    DemoObject { data, etag }
}

pub fn default_demo_objects() -> BTreeMap<String, DemoObject> {
    let mut map = BTreeMap::new();
    let mut ogg = b"OggS\x00\x02demo-keysound-payload-".to_vec();
    ogg.resize(16 * 1024, 0x42);

    let pt_nm = b"PTFF-DEMO-NM-CHART-DATA-0123456789".repeat(64);
    let pt_hd = b"PTFF-DEMO-HD-CHART-DATA-9876543210".repeat(80);
    let pt_mx = b"PTFF-DEMO-MX-CHART-DATA-ABCDEF0123".repeat(96);
    let mut mv = b"\x00\x00\x00\x18ftypmp42demo-mv-video-".to_vec();
    mv.resize(512 * 1024, 0x7A);
    let gear = b"PNG-DEMO-GEAR-SKIN-TEXTURE".repeat(200);

    let entries: &[(&str, Vec<u8>)] = &[
        (
            "djmax/By_DLC/Arcaea/Songs/AI[UE]OON [737]/Chart and OGG/aiueoon.ogg",
            ogg.clone(),
        ),
        (
            "djmax/By_DLC/Arcaea/Songs/AI[UE]OON [737]/Chart and OGG/aiueoon_4b_nm.pt",
            pt_nm.clone(),
        ),
        (
            "djmax/By_DLC/Arcaea/Songs/AI[UE]OON [737]/Chart and OGG/aiueoon_6b_mx.pt",
            pt_mx.clone(),
        ),
        (
            "djmax/By_DLC/Arcaea/Songs/AI[UE]OON [737]/MV/aiueoon_bga.mp4",
            mv.clone(),
        ),
        (
            "djmax/By_DLC/Arcaea/Songs/Halcyon [222]/Chart and OGG/halcyon.ogg",
            ogg.clone(),
        ),
        (
            "djmax/By_DLC/Arcaea/Songs/Halcyon [222]/Chart and OGG/halcyon_5b_hd.pt",
            pt_hd.clone(),
        ),
        (
            "djmax/By_DLC/Arcaea/Gears/arcaea_gear_frame.png",
            gear.clone(),
        ),
        (
            "djmax/By_DLC/Arcaea/Other Assets/arcaea_plate.png",
            gear.clone(),
        ),
        (
            "djmax/By_DLC/Black Square/Songs/Fermion [104]/Chart & OGG/fermion.ogg",
            ogg.clone(),
        ),
        (
            "djmax/By_DLC/Black Square/Songs/Fermion [104]/Chart & OGG/fermion_8b_mx.pt",
            pt_mx.clone(),
        ),
        (
            "djmax/By_DLC/Black Square/Songs/Heart of Witch [109]/Chart & OGG/witch.ogg",
            ogg,
        ),
        (
            "djmax/By_DLC/Black Square/Songs/Heart of Witch [109]/Chart & OGG/witch_6b_hd.pt",
            pt_hd,
        ),
        ("djmax/By_DLC/Black Square/Gears/bs_gear.png", gear),
    ];

    for (k, v) in entries {
        map.insert((*k).to_string(), make_obj(v.clone()));
    }
    map
}

fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

fn col_letter(mut idx: usize) -> String {
    let mut s = String::new();
    idx += 1;
    while idx > 0 {
        let rem = (idx - 1) % 26;
        s.insert(0, (b'A' + rem as u8) as char);
        idx = (idx - 1) / 26;
    }
    s
}

enum DemoCell<'a> {
    Num(i64),
    Str(&'a str),
    Empty,
}

fn build_worksheet_xml(rows: &[Vec<DemoCell<'_>>]) -> String {
    let mut xml = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>"#,
    );
    for (r_idx, row) in rows.iter().enumerate() {
        let r_num = r_idx + 1;
        xml.push_str(&format!(r#"<row r="{r_num}">"#));
        for (c_idx, cell) in row.iter().enumerate() {
            let coord = format!("{}{r_num}", col_letter(c_idx));
            match cell {
                DemoCell::Empty => {}
                DemoCell::Num(n) => {
                    xml.push_str(&format!(r#"<c r="{coord}"><v>{n}</v></c>"#));
                }
                DemoCell::Str(s) => {
                    let esc = xml_escape(s);
                    xml.push_str(&format!(
                        r#"<c r="{coord}" t="inlineStr"><is><t>{esc}</t></is></c>"#
                    ));
                }
            }
        }
        xml.push_str("</row>");
    }
    xml.push_str("</sheetData></worksheet>");
    xml
}

/// Generate a valid minimal OOXML `.xlsx` workbook matching `djmax_songs_with_code.xlsx` schema for `--demo` and tests.
pub fn build_demo_xlsx_bytes() -> Vec<u8> {
    use std::io::{Cursor, Write};
    use zip::write::SimpleFileOptions;

    let songs_rows: Vec<Vec<DemoCell<'_>>> = vec![
        vec![
            DemoCell::Str("Song ID"),
            DemoCell::Str("Song Code"),
            DemoCell::Str("Song Name (Korean)"),
            DemoCell::Str("Song Name (English)"),
            DemoCell::Str("DLC"),
            DemoCell::Str("Artist"),
            DemoCell::Str("4B stars"),
            DemoCell::Str("5B stars"),
            DemoCell::Str("6B stars"),
            DemoCell::Str("8B stars"),
            DemoCell::Str("4B NM"),
            DemoCell::Str("4B HD"),
            DemoCell::Str("4B MX"),
            DemoCell::Str("4B SC"),
            DemoCell::Str("5B NM"),
            DemoCell::Str("5B HD"),
            DemoCell::Str("5B MX"),
            DemoCell::Str("5B SC"),
            DemoCell::Str("6B NM"),
            DemoCell::Str("6B HD"),
            DemoCell::Str("6B MX"),
            DemoCell::Str("6B SC"),
            DemoCell::Str("8B NM"),
            DemoCell::Str("8B HD"),
            DemoCell::Str("8B MX"),
            DemoCell::Str("8B SC"),
            DemoCell::Str("Match source"),
        ],
        vec![
            DemoCell::Num(104),
            DemoCell::Str("fermion"),
            DemoCell::Str("Fermion"),
            DemoCell::Str("Fermion"),
            DemoCell::Str("Black Square"),
            DemoCell::Str("makou"),
            DemoCell::Num(13),
            DemoCell::Num(14),
            DemoCell::Num(15),
            DemoCell::Num(15),
            DemoCell::Num(6),
            DemoCell::Num(10),
            DemoCell::Num(13),
            DemoCell::Num(12),
            DemoCell::Num(6),
            DemoCell::Num(10),
            DemoCell::Num(14),
            DemoCell::Num(12),
            DemoCell::Num(7),
            DemoCell::Num(11),
            DemoCell::Num(15),
            DemoCell::Num(13),
            DemoCell::Num(7),
            DemoCell::Num(11),
            DemoCell::Num(15),
            DemoCell::Num(13),
            DemoCell::Str("title"),
        ],
        vec![
            DemoCell::Num(109),
            DemoCell::Str("witch"),
            DemoCell::Str("Heart of Witch"),
            DemoCell::Str("Heart of Witch"),
            DemoCell::Str("Black Square"),
            DemoCell::Str("ReX"),
            DemoCell::Num(11),
            DemoCell::Num(12),
            DemoCell::Num(12),
            DemoCell::Num(13),
            DemoCell::Num(4),
            DemoCell::Num(8),
            DemoCell::Num(11),
            DemoCell::Empty,
            DemoCell::Num(5),
            DemoCell::Num(8),
            DemoCell::Num(12),
            DemoCell::Empty,
            DemoCell::Num(5),
            DemoCell::Num(9),
            DemoCell::Num(12),
            DemoCell::Empty,
            DemoCell::Num(5),
            DemoCell::Num(9),
            DemoCell::Num(13),
            DemoCell::Empty,
            DemoCell::Str("title"),
        ],
        vec![
            DemoCell::Num(218),
            DemoCell::Empty,
            DemoCell::Str("Only On"),
            DemoCell::Str("Only On"),
            DemoCell::Empty,
            DemoCell::Str("Dok2"),
            DemoCell::Empty,
            DemoCell::Empty,
            DemoCell::Empty,
            DemoCell::Empty,
            DemoCell::Empty,
            DemoCell::Empty,
            DemoCell::Empty,
            DemoCell::Empty,
            DemoCell::Empty,
            DemoCell::Empty,
            DemoCell::Empty,
            DemoCell::Empty,
            DemoCell::Empty,
            DemoCell::Empty,
            DemoCell::Empty,
            DemoCell::Empty,
            DemoCell::Empty,
            DemoCell::Empty,
            DemoCell::Empty,
            DemoCell::Empty,
            DemoCell::Str("unmatched"),
        ],
        vec![
            DemoCell::Num(222),
            DemoCell::Str("halcyon"),
            DemoCell::Str("Halcyon"),
            DemoCell::Str("Halcyon"),
            DemoCell::Str("Arcaea"),
            DemoCell::Str("xi"),
            DemoCell::Num(14),
            DemoCell::Num(15),
            DemoCell::Num(15),
            DemoCell::Num(15),
            DemoCell::Num(6),
            DemoCell::Num(10),
            DemoCell::Num(14),
            DemoCell::Num(14),
            DemoCell::Num(6),
            DemoCell::Num(11),
            DemoCell::Num(15),
            DemoCell::Num(14),
            DemoCell::Num(7),
            DemoCell::Num(11),
            DemoCell::Num(15),
            DemoCell::Num(14),
            DemoCell::Num(7),
            DemoCell::Num(11),
            DemoCell::Num(15),
            DemoCell::Num(14),
            DemoCell::Str("title"),
        ],
        vec![
            DemoCell::Num(737),
            DemoCell::Str("aiueoon"),
            DemoCell::Str("AI[UE]OON"),
            DemoCell::Str("AI[UE]OON"),
            DemoCell::Str("Arcaea"),
            DemoCell::Str("MYUKKE."),
            DemoCell::Num(12),
            DemoCell::Num(12),
            DemoCell::Num(13),
            DemoCell::Num(13),
            DemoCell::Num(5),
            DemoCell::Num(9),
            DemoCell::Num(12),
            DemoCell::Num(9),
            DemoCell::Num(5),
            DemoCell::Num(9),
            DemoCell::Num(12),
            DemoCell::Num(9),
            DemoCell::Num(6),
            DemoCell::Num(10),
            DemoCell::Num(13),
            DemoCell::Num(10),
            DemoCell::Num(6),
            DemoCell::Num(10),
            DemoCell::Num(13),
            DemoCell::Num(10),
            DemoCell::Str("title"),
        ],
        vec![
            DemoCell::Num(850),
            DemoCell::Str("atashidesu"),
            DemoCell::Str("atashidesu (feat. Hatsune Miku)"),
            DemoCell::Str("atashidesu (feat. Hatsune Miku)"),
            DemoCell::Str("V STAGE PACK"),
            DemoCell::Str("Sobrem"),
            DemoCell::Num(11),
            DemoCell::Num(12),
            DemoCell::Num(13),
            DemoCell::Num(13),
            DemoCell::Num(4),
            DemoCell::Num(8),
            DemoCell::Num(11),
            DemoCell::Num(8),
            DemoCell::Num(5),
            DemoCell::Num(9),
            DemoCell::Num(12),
            DemoCell::Num(9),
            DemoCell::Num(5),
            DemoCell::Num(9),
            DemoCell::Num(13),
            DemoCell::Num(10),
            DemoCell::Num(5),
            DemoCell::Num(9),
            DemoCell::Num(13),
            DemoCell::Num(10),
            DemoCell::Str("patch_2026-12-17"),
        ],
        vec![
            DemoCell::Num(857),
            DemoCell::Str("eternalpromise"),
            DemoCell::Str(r#""NB RANGER : Eternal Promise (feat. A.MON, JUNGMATO)""#),
            DemoCell::Str(r#""NB RANGER : Eternal Promise (feat. A.MON, JUNGMATO)""#),
            DemoCell::Str("V STAGE PACK"),
            DemoCell::Str("NieN"),
            DemoCell::Num(13),
            DemoCell::Num(13),
            DemoCell::Num(14),
            DemoCell::Num(14),
            DemoCell::Num(5),
            DemoCell::Num(9),
            DemoCell::Num(13),
            DemoCell::Num(11),
            DemoCell::Num(6),
            DemoCell::Num(10),
            DemoCell::Num(13),
            DemoCell::Num(11),
            DemoCell::Num(6),
            DemoCell::Num(10),
            DemoCell::Num(14),
            DemoCell::Num(12),
            DemoCell::Num(6),
            DemoCell::Num(10),
            DemoCell::Num(14),
            DemoCell::Num(12),
            DemoCell::Str("patch_2026-12-17"),
        ],
    ];

    let patch_rows: Vec<Vec<DemoCell<'_>>> = vec![
        vec![
            DemoCell::Str("Song ID"),
            DemoCell::Str("Song Code"),
            DemoCell::Str("Korean"),
            DemoCell::Str("English"),
            DemoCell::Str("DLC"),
            DemoCell::Str("Artist"),
            DemoCell::Str("Status"),
        ],
        vec![
            DemoCell::Num(850),
            DemoCell::Str("atashidesu"),
            DemoCell::Str("atashidesu (feat. Hatsune Miku)"),
            DemoCell::Str("atashidesu (feat. Hatsune Miku)"),
            DemoCell::Str("V STAGE PACK"),
            DemoCell::Str("Sobrem"),
            DemoCell::Str("patch 2026-12-17"),
        ],
        vec![
            DemoCell::Num(857),
            DemoCell::Str("eternalpromise"),
            DemoCell::Str(r#""NB RANGER : Eternal Promise (feat. A.MON, JUNGMATO)""#),
            DemoCell::Str(r#""NB RANGER : Eternal Promise (feat. A.MON, JUNGMATO)""#),
            DemoCell::Str("V STAGE PACK"),
            DemoCell::Str("NieN"),
            DemoCell::Str("patch 2026-12-17"),
        ],
    ];

    let missing_rows: Vec<Vec<DemoCell<'_>>> = vec![
        vec![
            DemoCell::Str("Song ID"),
            DemoCell::Str("Song Code"),
            DemoCell::Str("Korean"),
            DemoCell::Str("English"),
            DemoCell::Str("DLC"),
            DemoCell::Str("Artist"),
            DemoCell::Str("Why"),
        ],
        vec![
            DemoCell::Num(218),
            DemoCell::Empty,
            DemoCell::Str("Only On"),
            DemoCell::Str("Only On"),
            DemoCell::Empty,
            DemoCell::Str("Dok2"),
            DemoCell::Str("no rating in community SongList.db"),
        ],
    ];

    let sources_rows: Vec<Vec<DemoCell<'_>>> = vec![
        vec![
            DemoCell::Str("Column(s)"),
            DemoCell::Str("Source"),
            DemoCell::Str("Notes"),
        ],
        vec![
            DemoCell::Str("Song ID"),
            DemoCell::Str("Game data.unity3d -> song_text_table"),
            DemoCell::Str("Demo fixture workbook"),
        ],
    ];

    let content_types = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>
  <Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>
  <Override PartName="/xl/worksheets/sheet2.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>
  <Override PartName="/xl/worksheets/sheet3.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>
  <Override PartName="/xl/worksheets/sheet4.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>
</Types>"#;

    let root_rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/>
</Relationships>"#;

    let workbook_xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <sheets>
    <sheet name="Songs" sheetId="1" r:id="rId1"/>
    <sheet name="New_in_patch_2026-12-17" sheetId="2" r:id="rId2"/>
    <sheet name="Missing_Stars" sheetId="3" r:id="rId3"/>
    <sheet name="Sources" sheetId="4" r:id="rId4"/>
  </sheets>
</workbook>"#;

    let workbook_rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/>
  <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet2.xml"/>
  <Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet3.xml"/>
  <Relationship Id="rId4" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet4.xml"/>
</Relationships>"#;

    let mut buf = Cursor::new(Vec::new());
    {
        let mut zip = zip::ZipWriter::new(&mut buf);
        let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        let files = [
            ("[Content_Types].xml", content_types.to_string()),
            ("_rels/.rels", root_rels.to_string()),
            ("xl/workbook.xml", workbook_xml.to_string()),
            ("xl/_rels/workbook.xml.rels", workbook_rels.to_string()),
            ("xl/worksheets/sheet1.xml", build_worksheet_xml(&songs_rows)),
            ("xl/worksheets/sheet2.xml", build_worksheet_xml(&patch_rows)),
            ("xl/worksheets/sheet3.xml", build_worksheet_xml(&missing_rows)),
            ("xl/worksheets/sheet4.xml", build_worksheet_xml(&sources_rows)),
        ];
        for (path, content) in files {
            let _ = zip.start_file(path, opts);
            let _ = zip.write_all(content.as_bytes());
        }
        let _ = zip.finish();
    }
    buf.into_inner()
}

/// Extended demo fixture set used by `--demo` GUI/CLI startup and new Milestone 3/5 integration tests.
/// Preserves `default_demo_objects()` unchanged for existing integration tests.
pub fn full_demo_objects() -> BTreeMap<String, DemoObject> {
    let mut map = default_demo_objects();

    // Minimal valid 1x1 PNG
    let tiny_png: Vec<u8> = vec![
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F,
        0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00,
        0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49,
        0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ];
    let mut ogg = b"OggS\x00\x02demo-vstage-audio-".to_vec();
    ogg.resize(8 * 1024, 0x55);
    let pt_nm = b"PTFF-VSTAGE-NM-CHART-DATA-0123456789".repeat(32);
    let pt_mx = b"PTFF-VSTAGE-MX-CHART-DATA-ABCDEF0123".repeat(48);
    let mut mv = b"\x00\x00\x00\x18ftypmp42demo-vstage-mv-".to_vec();
    mv.resize(128 * 1024, 0x6B);
    let mut webm = b"\x1A\x45\xDF\xA3demo-preview-webm-".to_vec();
    webm.resize(16 * 1024, 0x33);

    let extra: Vec<(&str, Vec<u8>)> = vec![
        // V Stage songs (with MVs inside Chart and OGG/ and Previews inside Preview/)
        (
            "djmax/By_DLC/V Stage/Songs/atashidesu (feat. Hatsune Miku) - Sobrem [850]/Chart and OGG/atashidesu.ogg",
            ogg.clone(),
        ),
        (
            "djmax/By_DLC/V Stage/Songs/atashidesu (feat. Hatsune Miku) - Sobrem [850]/Chart and OGG/atashidesu_4b_nm.pt",
            pt_nm.clone(),
        ),
        (
            "djmax/By_DLC/V Stage/Songs/atashidesu (feat. Hatsune Miku) - Sobrem [850]/Chart and OGG/atashidesu.mp4",
            mv.clone(),
        ),
        (
            "djmax/By_DLC/V Stage/Songs/atashidesu (feat. Hatsune Miku) - Sobrem [850]/Preview/eyecatch.png",
            tiny_png.clone(),
        ),
        (
            "djmax/By_DLC/V Stage/Songs/atashidesu (feat. Hatsune Miku) - Sobrem [850]/Preview/song_pic_f_atashidesu_01.png",
            tiny_png.clone(),
        ),
        (
            "djmax/By_DLC/V Stage/Songs/atashidesu (feat. Hatsune Miku) - Sobrem [850]/Preview/atashidesu_preview.ogg",
            ogg.clone(),
        ),
        (
            "djmax/By_DLC/V Stage/Songs/atashidesu (feat. Hatsune Miku) - Sobrem [850]/Preview/atashidesu_preview.webm",
            webm.clone(),
        ),
        (
            "djmax/By_DLC/V Stage/Songs/atashidesu (feat. Hatsune Miku) - Sobrem [850]/song.json",
            br#"{"DLC":"V Stage","SongId":850,"Title":"atashidesu (feat. Hatsune Miku)","Artist":"Sobrem"}"#.to_vec(),
        ),
        (
            "djmax/By_DLC/V Stage/Songs/NB RANGER _ Eternal Promise (feat. A.MON, JUNGMATO) - NieN [857]/Chart and OGG/eternalpromise.ogg",
            ogg.clone(),
        ),
        (
            "djmax/By_DLC/V Stage/Songs/NB RANGER _ Eternal Promise (feat. A.MON, JUNGMATO) - NieN [857]/Chart and OGG/eternalpromise_6b_mx.pt",
            pt_mx,
        ),
        (
            "djmax/By_DLC/V Stage/Songs/NB RANGER _ Eternal Promise (feat. A.MON, JUNGMATO) - NieN [857]/Chart and OGG/eternalpromise.mp4",
            mv,
        ),
        (
            "djmax/By_DLC/V Stage/Songs/NB RANGER _ Eternal Promise (feat. A.MON, JUNGMATO) - NieN [857]/Preview/eyecatch.png",
            tiny_png.clone(),
        ),
        (
            "djmax/By_DLC/V Stage/Songs/NB RANGER _ Eternal Promise (feat. A.MON, JUNGMATO) - NieN [857]/Preview/eternalpromise_preview.ogg",
            ogg,
        ),
        (
            "djmax/By_DLC/V Stage/Songs/NB RANGER _ Eternal Promise (feat. A.MON, JUNGMATO) - NieN [857]/Preview/eternalpromise_preview.webm",
            webm,
        ),
        // Spreadsheet
        (
            "djmax/By_DLC/djmax_songs_with_code.xlsx",
            build_demo_xlsx_bytes(),
        ),
        // DLC Eyecatches
        (
            "djmax/Assets/DLC_Eyecatches/38_3966190_Arcaea_PACK.png",
            tiny_png.clone(),
        ),
        (
            "djmax/Assets/DLC_Eyecatches/09_1300211_BLACK_SQUARE_PACK.png",
            tiny_png.clone(),
        ),
        (
            "djmax/Assets/DLC_Eyecatches/43_5684650_V_STAGE_PACK.png",
            tiny_png.clone(),
        ),
        (
            "djmax/Assets/DLC_Eyecatches/dlc_eyecatch_map.json",
            serde_json::to_vec_pretty(&serde_json::json!({
                "dlcs": {
                    "Arcaea": "Assets/DLC_Eyecatches/38_3966190_Arcaea_PACK.png",
                    "Black Square": "Assets/DLC_Eyecatches/09_1300211_BLACK_SQUARE_PACK.png",
                    "V Stage": "Assets/DLC_Eyecatches/43_5684650_V_STAGE_PACK.png"
                },
                "gear_packs": {}
            }))
            .unwrap(),
        ),
        // Song preview & eyecatch index
        (
            "djmax/Assets/song_preview_index.json",
            serde_json::to_vec_pretty(&serde_json::json!({
                "850": {
                    "eyecatch": "By_DLC/V Stage/Songs/atashidesu (feat. Hatsune Miku) - Sobrem [850]/Preview/eyecatch.png",
                    "cover": "By_DLC/V Stage/Songs/atashidesu (feat. Hatsune Miku) - Sobrem [850]/Preview/song_pic_f_atashidesu_01.png",
                    "previewOgg": "By_DLC/V Stage/Songs/atashidesu (feat. Hatsune Miku) - Sobrem [850]/Preview/atashidesu_preview.ogg",
                    "previewWebm": "By_DLC/V Stage/Songs/atashidesu (feat. Hatsune Miku) - Sobrem [850]/Preview/atashidesu_preview.webm",
                    "hasMv": true
                },
                "857": {
                    "eyecatch": "By_DLC/V Stage/Songs/NB RANGER _ Eternal Promise (feat. A.MON, JUNGMATO) - NieN [857]/Preview/eyecatch.png",
                    "cover": null,
                    "previewOgg": "By_DLC/V Stage/Songs/NB RANGER _ Eternal Promise (feat. A.MON, JUNGMATO) - NieN [857]/Preview/eternalpromise_preview.ogg",
                    "previewWebm": "By_DLC/V Stage/Songs/NB RANGER _ Eternal Promise (feat. A.MON, JUNGMATO) - NieN [857]/Preview/eternalpromise_preview.webm",
                    "hasMv": true
                }
            }))
            .unwrap(),
        ),
        // LocalAssets Gears & Skins & Themes
        (
            "djmax/Assets/LocalAssets/RespectV/gears/GearAlice/manifest.json",
            br##"{"id":"GearAlice","displayName":"Alice","accentColor":"#C79855","fileCount":2}"##.to_vec(),
        ),
        (
            "djmax/Assets/LocalAssets/RespectV/gears/GearAlice/gear_bg_solid.png",
            tiny_png.clone(),
        ),
        (
            "djmax/Assets/LocalAssets/RespectV/notes/_common/note.png",
            tiny_png.clone(),
        ),
        (
            "djmax/Assets/LocalAssets/RespectV_Technika1/note.png",
            tiny_png.clone(),
        ),
        (
            "djmax/Assets/LocalAssets/TechnikaThemes/Technika1/theme.json",
            br#"{"id":"Technika1","displayName":"Technika 1"}"#.to_vec(),
        ),
        (
            "djmax/Assets/LocalAssets/TechnikaThemes/Technika1/preview.png",
            tiny_png,
        ),
        (
            "djmax/Assets/LocalAssets/index.json",
            serde_json::to_vec_pretty(&serde_json::json!({
                "gears": [
                    {
                        "id": "GearAlice",
                        "displayName": "Alice",
                        "category": "RespectV Gears",
                        "accentColor": "#C79855",
                        "fileCount": 2,
                        "prefix": "Assets/LocalAssets/RespectV/gears/GearAlice/",
                        "previewLayerKey": "Assets/LocalAssets/RespectV/gears/GearAlice/gear_bg_solid.png"
                    }
                ],
                "notes": [
                    {
                        "id": "RespectV_Notes",
                        "displayName": "RespectV Common Notes",
                        "category": "Notes",
                        "accentColor": "#A78BFA",
                        "fileCount": 1,
                        "prefix": "Assets/LocalAssets/RespectV/notes/_common/",
                        "previewLayerKey": "Assets/LocalAssets/RespectV/notes/_common/note.png"
                    }
                ],
                "technikaSkins": [
                    {
                        "id": "RespectV_Technika1",
                        "displayName": "RespectV Technika 1",
                        "category": "Technika Skins",
                        "accentColor": "#F59E0B",
                        "fileCount": 1,
                        "prefix": "Assets/LocalAssets/RespectV_Technika1/",
                        "previewLayerKey": "Assets/LocalAssets/RespectV_Technika1/note.png"
                    }
                ],
                "technikaThemes": [
                    {
                        "id": "Technika1",
                        "displayName": "Technika 1 (Techlook)",
                        "category": "Technika Themes",
                        "accentColor": "#38BDF8",
                        "fileCount": 2,
                        "prefix": "Assets/LocalAssets/TechnikaThemes/Technika1/",
                        "previewLayerKey": "Assets/LocalAssets/TechnikaThemes/Technika1/preview.png"
                    }
                ]
            }))
            .unwrap(),
        ),
    ];

    for (k, v) in extra {
        map.insert(k.to_string(), make_obj(v));
    }
    map
}

/// Start an in-process mock Worker HTTP server (used by `--demo` and automated tests).
pub async fn spawn_mock_server(
    bind_addr: &str,
    token: &str,
    allowed_prefix: &str,
    objects: BTreeMap<String, DemoObject>,
) -> std::io::Result<MockStashServer> {
    let listener = TcpListener::bind(bind_addr).await?;
    let addr = listener.local_addr()?;
    let url = format!("http://{addr}");
    let token_str = token.to_string();
    let scope = normalise_prefix(allowed_prefix);
    let objects = Arc::new(objects);
    let expected_token = token_str.clone();

    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let objs = objects.clone();
            let tok = expected_token.clone();
            let sc = scope.clone();
            tokio::spawn(async move {
                let _ = handle_conn(stream, objs, tok, sc).await;
            });
        }
    });

    Ok(MockStashServer {
        addr,
        url,
        token: token_str,
    })
}

async fn handle_conn(
    mut stream: TcpStream,
    objects: Arc<BTreeMap<String, DemoObject>>,
    expected_token: String,
    scope: String,
) -> std::io::Result<()> {
    let mut buf = vec![0u8; 16384];
    let n = stream.read(&mut buf).await?;
    if n == 0 {
        return Ok(());
    }
    let req_text = String::from_utf8_lossy(&buf[..n]);
    let mut lines = req_text.lines();
    let first = lines.next().unwrap_or("");
    let mut parts = first.split_whitespace();
    let method = parts.next().unwrap_or("GET");
    let target = parts.next().unwrap_or("/");

    let mut auth = String::new();
    let mut range_hdr = String::new();
    for line in lines {
        if line.is_empty() {
            break;
        }
        if let Some((k, v)) = line.split_once(':') {
            let kl = k.trim().to_ascii_lowercase();
            if kl == "authorization" {
                auth = v.trim().to_string();
            } else if kl == "range" {
                range_hdr = v.trim().to_string();
            }
        }
    }

    if !expected_token.is_empty() {
        let provided = auth
            .strip_prefix("Bearer ")
            .or_else(|| auth.strip_prefix("bearer "))
            .unwrap_or("")
            .trim();
        if provided != expected_token {
            return write_json(
                &mut stream,
                401,
                &serde_json::json!({"error": "Bad or missing token", "status": 401}),
            )
            .await;
        }
    }

    if method != "GET" && method != "HEAD" {
        return write_json(
            &mut stream,
            405,
            &serde_json::json!({"error": "Only GET and HEAD supported", "status": 405}),
        )
        .await;
    }

    let full_url = Url::parse(&format!("http://localhost{target}"))
        .unwrap_or_else(|_| Url::parse("http://localhost/").unwrap());
    let path = full_url.path().trim_end_matches('/');
    let path = if path.is_empty() { "/" } else { path };
    let qp: BTreeMap<String, String> = full_url.query_pairs().into_owned().collect();

    match path {
        "/" | "/api" | "/api/ping" => {
            let sample: Vec<String> = objects
                .keys()
                .filter(|k| scope.is_empty() || k.starts_with(&scope))
                .take(1)
                .cloned()
                .collect();
            write_json(
                &mut stream,
                200,
                &serde_json::json!({
                    "ok": true,
                    "app": "djmax-stash-worker",
                    "version": "2.0.0-mock",
                    "bucket_ok": true,
                    "scope": scope,
                    "sample_keys": sample,
                }),
            )
            .await
        }
        "/api/list" => {
            let prefix = normalise_prefix(qp.get("prefix").map(|s| s.as_str()).unwrap_or(&scope));
            if prefix.contains("..")
                || prefix.contains('\\')
                || (!scope.is_empty() && !prefix.starts_with(&scope))
            {
                return write_json(
                    &mut stream,
                    403,
                    &serde_json::json!({"error": "Prefix is outside the shared folder", "status": 403}),
                )
                .await;
            }
            let delimiter = qp.get("delimiter").map(|s| s.as_str()).unwrap_or("");
            let mut keys = Vec::new();
            let mut prefixes = std::collections::BTreeSet::new();

            for (k, obj) in objects.iter() {
                if !k.starts_with(&prefix) {
                    continue;
                }
                let rest = &k[prefix.len()..];
                if delimiter == "/" {
                    if let Some((folder, _)) = rest.split_once('/') {
                        prefixes.insert(format!("{prefix}{folder}/"));
                    } else if !rest.is_empty() {
                        keys.push(serde_json::json!({
                            "key": k,
                            "size": obj.data.len(),
                            "etag": obj.etag,
                            "uploaded": "2026-12-18T00:00:00Z"
                        }));
                    }
                } else {
                    keys.push(serde_json::json!({
                        "key": k,
                        "size": obj.data.len(),
                        "etag": obj.etag,
                        "uploaded": "2026-12-18T00:00:00Z"
                    }));
                }
            }

            write_json(
                &mut stream,
                200,
                &serde_json::json!({
                    "prefix": prefix,
                    "delimiter": if delimiter.is_empty() { serde_json::Value::Null } else { serde_json::Value::String(delimiter.to_string()) },
                    "keys": keys,
                    "prefixes": prefixes.into_iter().collect::<Vec<_>>(),
                    "cursor": serde_json::Value::Null,
                    "truncated": false
                }),
            )
            .await
        }
        "/api/stats" => {
            let prefix = normalise_prefix(qp.get("prefix").map(|s| s.as_str()).unwrap_or(&scope));
            if !scope.is_empty() && !prefix.starts_with(&scope) {
                return write_json(
                    &mut stream,
                    403,
                    &serde_json::json!({"error": "Prefix outside scope", "status": 403}),
                )
                .await;
            }
            let mut files = 0u64;
            let mut bytes = 0u64;
            for (k, obj) in objects.iter() {
                if k.starts_with(&prefix) {
                    files += 1;
                    bytes += obj.data.len() as u64;
                }
            }
            write_json(
                &mut stream,
                200,
                &serde_json::json!({
                    "prefix": prefix,
                    "files": files,
                    "bytes": bytes,
                    "scanned": files,
                    "capped": false
                }),
            )
            .await
        }
        "/api/file" => {
            let key = qp.get("key").map(|s| s.as_str()).unwrap_or("");
            if key.is_empty()
                || key.contains("..")
                || key.contains('\\')
                || (!scope.is_empty() && !key.starts_with(&scope))
            {
                return write_json(
                    &mut stream,
                    403,
                    &serde_json::json!({"error": "Key outside scope", "status": 403}),
                )
                .await;
            }
            let Some(obj) = objects.get(key) else {
                return write_json(
                    &mut stream,
                    404,
                    &serde_json::json!({"error": "Not found", "status": 404}),
                )
                .await;
            };

            let total = obj.data.len();
            if let Some(rest) = range_hdr.strip_prefix("bytes=") {
                if let Some((start_s, end_s)) = rest.split_once('-') {
                    if let Ok(offset) = start_s.parse::<usize>() {
                        if offset >= total {
                            let hdr = format!(
                                "HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{total}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                            );
                            stream.write_all(hdr.as_bytes()).await?;
                            return Ok(());
                        }
                        let end = if end_s.is_empty() {
                            total - 1
                        } else {
                            end_s.parse::<usize>().unwrap_or(total - 1).min(total - 1)
                        };
                        let slice = &obj.data[offset..=end];
                        let hdr = format!(
                            "HTTP/1.1 206 Partial Content\r\nContent-Type: application/octet-stream\r\nETag: \"{}\"\r\nAccept-Ranges: bytes\r\nContent-Range: bytes {offset}-{end}/{total}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            obj.etag,
                            slice.len()
                        );
                        stream.write_all(hdr.as_bytes()).await?;
                        if method != "HEAD" {
                            stream.write_all(slice).await?;
                        }
                        return Ok(());
                    }
                }
            }

            let hdr = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nETag: \"{}\"\r\nAccept-Ranges: bytes\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                obj.etag, total
            );
            stream.write_all(hdr.as_bytes()).await?;
            if method != "HEAD" {
                stream.write_all(&obj.data).await?;
            }
            Ok(())
        }
        _ => {
            write_json(
                &mut stream,
                404,
                &serde_json::json!({"error": "Unknown route", "status": 404}),
            )
            .await
        }
    }
}

async fn write_json(
    stream: &mut TcpStream,
    status: u16,
    body: &serde_json::Value,
) -> std::io::Result<()> {
    let reason = match status {
        200 => "OK",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        _ => "Error",
    };
    let payload = serde_json::to_vec(body).unwrap_or_default();
    let hdr = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        payload.len()
    );
    stream.write_all(hdr.as_bytes()).await?;
    stream.write_all(&payload).await?;
    Ok(())
}
