//! Factsheet text uses an embedded, unmodified OFL TrueType font (see fonts/).
//! CID assignment, objects and Unicode maps are ordered; no host font lookup.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;
use std::io::Write as _;

use flate2::{write::ZlibEncoder, Compression};

const FONT: &[u8] = include_bytes!("fonts/NanumGothic-Regular.ttf");

fn stream(data: &[u8], extra: &str) -> Vec<u8> {
    let mut out = format!("<< /Length {} {extra} >>\nstream\n", data.len()).into_bytes();
    out.extend_from_slice(data);
    out.extend_from_slice(b"\nendstream");
    out
}

pub(super) fn render(lines: &[String]) -> Vec<u8> {
    let font = ttf_parser::Face::parse(FONT, 0).expect("bundled NanumGothic font");
    let scale = |value: i32| value * 1000 / i32::from(font.units_per_em());
    // Separate character codes from glyph IDs: aliases such as space/NBSP
    // must retain their own Unicode mapping when copied out of the PDF.
    let chars: BTreeSet<char> = lines
        .iter()
        .flat_map(|line| line.chars())
        .filter(|ch| !matches!(ch, '\n' | '\r'))
        .collect();
    let mut codes = BTreeMap::new();
    let mut gids = vec![0, 0]; // CID 0 is reserved.
    let mut widths = String::new();
    let mut unicode = Vec::new();
    for (index, ch) in chars.into_iter().enumerate() {
        let cid = u16::try_from(index + 1).expect("factsheet CID count");
        let gid = font.glyph_index(ch).unwrap_or(ttf_parser::GlyphId(0));
        let width = scale(i32::from(font.glyph_hor_advance(gid).unwrap_or(1000)));
        codes.insert(ch, (cid, width));
        gids.extend_from_slice(&gid.0.to_be_bytes());
        write!(widths, "{width} ").unwrap();
        let mut utf16 = [0; 2];
        let mut destination = String::new();
        for unit in ch.encode_utf16(&mut utf16) {
            write!(destination, "{unit:04X}").unwrap();
        }
        unicode.push(format!("<{cid:04X}> <{destination}>\n"));
    }
    let mut cmap = String::from("/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n/CMapName /FactsheetUnicode def\n/CMapType 2 def\n1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n");
    for chunk in unicode.chunks(100) {
        writeln!(cmap, "{} beginbfchar", chunk.len()).unwrap();
        for entry in chunk {
            cmap.push_str(entry);
        }
        cmap.push_str("endbfchar\n");
    }
    cmap.push_str("endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend");

    // Use actual glyph advances to wrap Korean and Latin within the existing
    // letter-size page. Continue on a new page instead of clipping long names.
    let mut rows = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        let size = if index == 0 { 16 } else { 12 };
        for part in line.split(['\n', '\r']) {
            let mut row = String::new();
            let mut width = 0;
            for ch in part.chars() {
                let (cid, advance) = codes[&ch];
                if width + advance * size > 504_000 && !row.is_empty() {
                    rows.push((size, std::mem::take(&mut row)));
                    width = 0;
                }
                write!(row, "{cid:04X}").unwrap();
                width += advance * size;
            }
            rows.push((size, row));
        }
    }
    // Zlib has no timestamp or filename metadata, so identical font bytes
    // produce identical FlateDecode streams.
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(FONT).expect("compress bundled font");
    let compressed_font = encoder.finish().expect("finish bundled font compression");
    let bbox = font.global_bounding_box();
    let mut objects = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        Vec::new(), // Pages, filled after page/content objects are assigned.
        b"<< /Type /Font /Subtype /Type0 /BaseFont /NanumGothic /Encoding /Identity-H /DescendantFonts [4 0 R] /ToUnicode 7 0 R >>".to_vec(),
        format!("<< /Type /Font /Subtype /CIDFontType2 /BaseFont /NanumGothic /CIDSystemInfo << /Registry (Adobe) /Ordering (Identity) /Supplement 0 >> /FontDescriptor 5 0 R /CIDToGIDMap 8 0 R /W [1 [{widths}]] >>").into_bytes(),
        format!("<< /Type /FontDescriptor /FontName /NanumGothic /Flags 4 /FontBBox [{} {} {} {}] /ItalicAngle 0 /Ascent {} /Descent {} /CapHeight {} /StemV 80 /FontFile2 6 0 R >>",
            scale(i32::from(bbox.x_min)), scale(i32::from(bbox.y_min)),
            scale(i32::from(bbox.x_max)), scale(i32::from(bbox.y_max)),
            scale(i32::from(font.ascender())), scale(i32::from(font.descender())),
            scale(i32::from(font.capital_height().unwrap_or(font.ascender())))).into_bytes(),
        stream(&compressed_font, &format!("/Filter /FlateDecode /Length1 {}", FONT.len())),
        stream(cmap.as_bytes(), ""),
        stream(&gids, ""),
    ];
    let mut kids = String::new();
    for page in rows.chunks(30) {
        let page_id = objects.len() + 1;
        write!(kids, "{page_id} 0 R ").unwrap();
        objects.push(format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 3 0 R >> >> /Contents {} 0 R >>", page_id + 1).into_bytes());
        let mut content = String::from("BT\n");
        for (index, (size, row)) in page.iter().enumerate() {
            writeln!(
                content,
                "/F1 {size} Tf 1 0 0 1 54 {} Tm <{row}> Tj",
                752 - index * 24
            )
            .unwrap();
        }
        content.push_str("ET");
        objects.push(stream(content.as_bytes(), ""));
    }
    objects[1] = format!(
        "<< /Type /Pages /Kids [{kids}] /Count {} >>",
        rows.chunks(30).len()
    )
    .into_bytes();
    let mut out = b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut offsets = Vec::new();
    for (index, object) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", index + 1).as_bytes());
        out.extend_from_slice(object);
        out.extend_from_slice(b"\nendobj\n");
    }
    let xref = out.len();
    out.extend_from_slice(
        format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes(),
    );
    for offset in offsets {
        out.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            objects.len() + 1
        )
        .as_bytes(),
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_font_covers_korean_and_factsheet_text() {
        let font = ttf_parser::Face::parse(FONT, 0).unwrap();
        for ch in (0xAC00..=0xD7A3)
            .filter_map(char::from_u32)
            .chain("한글 전략 삼성전자 AAPL 005930 12.34% ()\\ ₩ — · ㄱㅏ".chars())
        {
            assert!(font.glyph_index(ch).is_some(), "missing glyph: {ch}");
        }
    }
}
