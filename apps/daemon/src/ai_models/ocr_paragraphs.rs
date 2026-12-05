//! Deterministic OCR line and paragraph grouping matching `text-translation` geometry rules
//! so Gateway batch requests preserve exact paragraph IDs and wrapped-line text boundaries.
use serde::Deserialize;
use serde_json::Value;

const MAX_TEXT_CHARS: usize = 16_384;

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct OcrBlock {
    text: String,
    left: f64,
    top: f64,
    width: f64,
    height: f64,
    text_color: String,
    background_color: String,
}

#[derive(Clone, Debug)]
struct GroupedParagraph {
    source: OcrBlock,
    indices: Vec<usize>,
    font_size: f64,
}

pub(super) fn extract_grouped_paragraphs(input: &Value) -> Option<(String, Vec<(usize, String)>)> {
    let target_lang = input.get("targetLanguage")?.as_str()?.trim();
    if !matches!(target_lang, "zh-CN" | "en") {
        return None;
    }
    let raw_blocks = input.get("textBlocks")?.as_array()?;
    if raw_blocks.len() < 2 || raw_blocks.len() > 128 {
        return None;
    }
    let mut blocks = Vec::with_capacity(raw_blocks.len());
    let mut total_chars = input
        .get("text")
        .and_then(Value::as_str)
        .map_or(0, |s| s.chars().count());
    for item in raw_blocks {
        let block: OcrBlock = serde_json::from_value(item.clone()).ok()?;
        let len = block.text.chars().count();
        total_chars = total_chars.saturating_add(len);
        if block.text.trim().is_empty()
            || len > MAX_TEXT_CHARS
            || total_chars > MAX_TEXT_CHARS * 3
            || ![block.left, block.top, block.width, block.height]
                .iter()
                .all(|v| v.is_finite())
            || block.left < 0.0
            || block.top < 0.0
            || block.width <= 0.0
            || block.height <= 0.0
            || !valid_hex_color(&block.text_color)
            || !valid_hex_color(&block.background_color)
        {
            return None;
        }
        blocks.push(block);
    }
    let grouped = group_blocks(&blocks);
    if grouped.len() < 2 {
        return None;
    }
    let pairs = grouped
        .into_iter()
        .map(|p| (p.indices[0], p.source.text))
        .collect();
    Some((target_lang.to_owned(), pairs))
}

fn group_blocks(blocks: &[OcrBlock]) -> Vec<GroupedParagraph> {
    let mut indices: Vec<usize> = (0..blocks.len()).collect();
    indices.sort_by(|&a, &b| {
        blocks[a]
            .top
            .total_cmp(&blocks[b].top)
            .then(blocks[a].left.total_cmp(&blocks[b].left))
            .then(a.cmp(&b))
    });
    let mut rows: Vec<GroupedParagraph> = Vec::new();
    for index in indices {
        let next = make_paragraph(vec![index], blocks);
        let nearest = rows
            .iter()
            .enumerate()
            .filter(|(_, row)| same_row(row, &next) && can_union(row, &next, blocks))
            .min_by(|(_, a), (_, b)| {
                horizontal_gap(&a.source, &next.source)
                    .total_cmp(&horizontal_gap(&b.source, &next.source))
            })
            .map(|(idx, _)| idx);
        if let Some(r) = nearest {
            let mut members = rows[r].indices.clone();
            members.push(index);
            members.sort_by(|&a, &b| blocks[a].left.total_cmp(&blocks[b].left).then(a.cmp(&b)));
            rows[r] = make_paragraph(members, blocks);
        } else {
            rows.push(next);
        }
    }
    loop {
        let pair = (0..rows.len()).find_map(|a| {
            (a + 1..rows.len())
                .find(|&b| same_row(&rows[a], &rows[b]) && can_union(&rows[a], &rows[b], blocks))
                .map(|b| (a, b))
        });
        let Some((a, b)) = pair else { break };
        let mut members = rows[a].indices.clone();
        members.extend(rows.remove(b).indices);
        members.sort_by(|&x, &y| blocks[x].left.total_cmp(&blocks[y].left).then(x.cmp(&y)));
        rows[a] = make_paragraph(members, blocks);
    }
    rows.sort_by(|a, b| {
        a.source
            .top
            .total_cmp(&b.source.top)
            .then(a.source.left.total_cmp(&b.source.left))
    });
    let mut paragraphs: Vec<(GroupedParagraph, GroupedParagraph)> = Vec::new();
    for row in rows {
        let nearest = paragraphs
            .iter()
            .enumerate()
            .filter(|(_, (whole, last))| {
                continues_paragraph(whole, last, &row) && can_union(whole, &row, blocks)
            })
            .min_by(|(_, (_, a)), (_, (_, b))| {
                (row.source.top - bottom(&a.source))
                    .total_cmp(&(row.source.top - bottom(&b.source)))
            })
            .map(|(idx, _)| idx);
        if let Some(idx) = nearest {
            let mut members = paragraphs[idx].0.indices.clone();
            members.extend_from_slice(&row.indices);
            paragraphs[idx] = (make_paragraph(members, blocks), row);
        } else {
            paragraphs.push((row.clone(), row));
        }
    }
    paragraphs.sort_by_key(|(whole, _)| whole.indices.iter().min().copied());
    paragraphs.into_iter().map(|(whole, _)| whole).collect()
}

fn make_paragraph(indices: Vec<usize>, blocks: &[OcrBlock]) -> GroupedParagraph {
    let mut source = blocks[indices[0]].clone();
    let mut fonts = Vec::with_capacity(indices.len());
    source.text.clear();
    for &idx in &indices {
        let b = &blocks[idx];
        let r = right(&source).max(right(b));
        let btm = bottom(&source).max(bottom(b));
        source.left = source.left.min(b.left);
        source.top = source.top.min(b.top);
        source.width = r - source.left;
        source.height = btm - source.top;
        if !source.text.is_empty() {
            source.text.push(' ');
        }
        source.text.push_str(b.text.trim());
        fonts.push(source_font_size(b));
    }
    fonts.sort_by(f64::total_cmp);
    GroupedParagraph {
        source,
        indices,
        font_size: fonts[fonts.len() / 2],
    }
}

fn source_font_size(block: &OcrBlock) -> f64 {
    let units: f64 = block.text.chars().map(glyph_width).sum();
    (block.height * 0.8).min(block.width / units.max(1.0))
}

fn glyph_width(ch: char) -> f64 {
    match ch {
        '\n' | '\r' | '\u{0300}'..='\u{036f}' => 0.0,
        ' ' | '\t' | 'i' | 'l' | 'I' | '.' | ',' | ':' | ';' | '!' | '\'' | '|' => 0.35,
        'm' | 'w' | 'M' | 'W' | '@' => 0.95,
        c if c.is_ascii() => 0.65,
        _ => 1.05,
    }
}

fn same_row(a: &GroupedParagraph, b: &GroupedParagraph) -> bool {
    let (ab, bb) = (&a.source, &b.source);
    let overlap = bottom(ab).min(bottom(bb)) - ab.top.max(bb.top);
    let gap = horizontal_gap(ab, bb);
    compatible(a, b, 1.5)
        && overlap >= ab.height.min(bb.height) * 0.65
        && gap >= 0.0
        && gap <= ab.height.min(bb.height) * 0.6
}

fn continues_paragraph(
    whole: &GroupedParagraph,
    last: &GroupedParagraph,
    next: &GroupedParagraph,
) -> bool {
    let (a, b) = (&last.source, &next.source);
    let gap = b.top - bottom(a);
    let h = a.height.min(b.height);
    let short_ending = a.width < whole.source.width.max(b.width) * 0.8
        && a.text
            .trim_end()
            .ends_with(['.', '!', '?', '。', '！', '？']);
    compatible(whole, next, 1.25)
        && gap >= -h * 0.1
        && gap <= h * 0.65
        && (a.left - b.left).abs() <= h * 0.75
        && right(a).min(right(b)) - a.left.max(b.left) >= a.width.min(b.width) * 0.65
        && !short_ending
        && !list_entry(&b.text)
        && (prose_line(&a.text) || prose_line(&b.text))
        && (a.width >= last.font_size * 8.0 || b.width >= next.font_size * 8.0)
}

fn prose_line(text: &str) -> bool {
    text.chars().filter(|ch| !ch.is_whitespace()).count() >= 12
        || text
            .chars()
            .filter(|ch| !ch.is_ascii() && ch.is_alphabetic())
            .count()
            >= 8
}

fn can_union(a: &GroupedParagraph, b: &GroupedParagraph, blocks: &[OcrBlock]) -> bool {
    if a.source.text.chars().count() + b.source.text.chars().count() + 1 > MAX_TEXT_CHARS {
        return false;
    }
    let left = a.source.left.min(b.source.left);
    let top = a.source.top.min(b.source.top);
    let r = right(&a.source).max(right(&b.source));
    let btm = bottom(&a.source).max(bottom(&b.source));
    !blocks.iter().enumerate().any(|(idx, blk)| {
        !a.indices.contains(&idx)
            && !b.indices.contains(&idx)
            && blk.left < r
            && blk.left + blk.width > left
            && blk.top < btm
            && blk.top + blk.height > top
    })
}

fn compatible(a: &GroupedParagraph, b: &GroupedParagraph, ratio: f64) -> bool {
    a.font_size.max(b.font_size) <= a.font_size.min(b.font_size) * ratio
        && close_color(&a.source.text_color, &b.source.text_color)
        && close_color(&a.source.background_color, &b.source.background_color)
}

fn close_color(a: &str, b: &str) -> bool {
    [1, 3, 5].into_iter().all(|idx| {
        let av = u8::from_str_radix(&a[idx..idx + 2], 16).unwrap_or(0);
        let bv = u8::from_str_radix(&b[idx..idx + 2], 16).unwrap_or(0);
        av.abs_diff(bv) <= 16
    })
}

fn list_entry(text: &str) -> bool {
    let t = text.trim_start();
    let rest = t.trim_start_matches(|ch: char| ch.is_ascii_digit());
    t.starts_with(['-', '*', '•', '●'])
        || (rest.len() < t.len() && (rest.starts_with(". ") || rest.starts_with(") ")))
}

fn valid_hex_color(v: &str) -> bool {
    v.len() == 7 && v.starts_with('#') && v.as_bytes()[1..].iter().all(u8::is_ascii_hexdigit)
}

fn right(b: &OcrBlock) -> f64 {
    b.left + b.width
}
fn bottom(b: &OcrBlock) -> f64 {
    b.top + b.height
}
fn horizontal_gap(a: &OcrBlock, b: &OcrBlock) -> f64 {
    a.left.max(b.left) - right(a).min(right(b))
}
