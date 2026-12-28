use super::*;

#[test]
fn isolated_runs_use_the_cache() {
    let mut shaper = CoreTextShaper::default();
    let style = FontStyle::default();
    let code = "let x = 0;\r\n\treturn x;\n";
    let font = shaper.fallback(code, &style, Lang(0))[0].1;
    shaper.pairs.insert(font, Lang(0), None);
    assert!(shaper.scratch.utf16.units.is_empty());
    let text = "let y = 1; ".repeat(12);
    let req = ShapeRequest {
        paragraph: &text,
        shared: None,
        context: 0..text.len(),
        target: 0..text.len(),
        font,
        features: style.features,
        level: BidiLevel(0),
        script: exact_layout::Script(0),
        lang: Lang(0),
    };
    let first = shaper.shape(&req);
    let key = WordCacheKey {
        font,
        lang: req.lang,
        level: req.level,
        features: req.features,
    };
    assert!(shaper.word_cache.get(&key, &text).is_some());
    assert_eq!(shaper.try_shape_isolated_run(&req), Some(first.clone()));
    shaper.scratch.utf16.units.clear();
    assert_eq!(shaper.shape(&req), first);
    assert!(shaper.scratch.utf16.units.is_empty());
    assert_eq!(shaper.word_cache.total_glyphs, first.glyphs.len());
    shaper.reset_session_caches();
    assert_eq!(shaper.word_cache.total_glyphs, 0);
}

#[test]
fn glyph_limit_applies_to_oversized_runs() {
    let key = WordCacheKey {
        font: FontId(0),
        lang: Lang(0),
        level: BidiLevel(0),
        features: FeatureSetId(0),
    };
    let glyph = Glyph {
        id: 1,
        advance: 1.,
        x_offset: 0.,
        y_offset: 0.,
        cluster: 0,
    };
    let entry = |len| CachedWord {
        glyphs: vec![glyph; len].into_boxed_slice(),
        cluster_count: 1,
        safe_interior_clusters: Box::default(),
    };
    let mut cache = WordCache::default();
    cache.insert(key, "a", entry(MAX_WORD_CACHE_GLYPHS - 1));
    cache.insert(key, "b", entry(1));
    cache.insert(key, "e", entry(2));
    assert!(cache.total_glyphs <= MAX_WORD_CACHE_GLYPHS);
    cache.insert(key, "c", entry(MAX_WORD_CACHE_GLYPHS + 1));
    assert!(cache.get(&key, "c").is_none());
    cache.insert(key, "d", entry(1));
    assert_eq!((cache.total_glyphs, cache.len()), (3, 2));
}

fn make_ltr_req<'a>(text: &'a str, font: FontId, features: FeatureSetId) -> ShapeRequest<'a> {
    ShapeRequest {
        paragraph: text,
        shared: None,
        context: 0..text.len(),
        target: 0..text.len(),
        font,
        features,
        level: BidiLevel(0),
        script: exact_layout::Script(0),
        lang: Lang(0),
    }
}

#[test]
fn cmap_binary_search_matches_linear_oracle_on_faces_and_synthetic_tables() {
    use crate::certify::cmap_gid;

    // Linear reference decoder for OpenType cmap format 4 and format 12.
    fn linear_cmap_gid(data: &[u8], cp: u32) -> Option<CGGlyph> {
        let u16_be = |o: usize| Some(u16::from_be_bytes([*data.get(o)?, *data.get(o + 1)?]));
        let u32_be = |o: usize| {
            Some(u32::from_be_bytes([
                *data.get(o)?,
                *data.get(o + 1)?,
                *data.get(o + 2)?,
                *data.get(o + 3)?,
            ]))
        };
        let n = u16_be(2)? as usize;
        for i in 0..n {
            let rec = 4 + i * 8;
            let (pid, eid, off) = (u16_be(rec)?, u16_be(rec + 2)?, u32_be(rec + 4)? as usize);
            if pid != 0 && !(pid == 3 && matches!(eid, 1 | 10)) {
                continue;
            }
            let fmt = u16_be(off)?;
            if fmt == 4 && cp <= 0xffff {
                let target = cp as u16;
                let segs = (u16_be(off + 6)? / 2) as usize;
                let ends = off + 14;
                let starts = ends + segs * 2 + 2;
                let deltas = starts + segs * 2;
                let ranges = deltas + segs * 2;
                for s in 0..segs {
                    let end = u16_be(ends + s * 2)?;
                    if end < target {
                        continue;
                    }
                    let start = u16_be(starts + s * 2)?;
                    if start > target {
                        break;
                    }
                    let ro = u16_be(ranges + s * 2)? as usize;
                    let gid = if ro == 0 {
                        target.wrapping_add(u16_be(deltas + s * 2)?)
                    } else {
                        let g = u16_be(ranges + s * 2 + ro + (target - start) as usize * 2)?;
                        if g == 0 {
                            0
                        } else {
                            g.wrapping_add(u16_be(deltas + s * 2)?)
                        }
                    };
                    if gid != 0 {
                        return Some(gid);
                    }
                }
            } else if fmt == 12 {
                let groups = u32_be(off + 12)? as usize;
                for g in 0..groups {
                    let base = off + 16 + g * 12;
                    let (s, e, sg) = (u32_be(base)?, u32_be(base + 4)?, u32_be(base + 8)?);
                    if cp >= s && cp <= e {
                        let gid = sg.checked_add(cp - s)?;
                        return (gid != 0 && gid <= u32::from(u16::MAX)).then_some(gid as u16);
                    }
                }
            }
        }
        None
    }

    let mut fonts = Fonts::new();
    let mut face_ids = vec![FontId(0)];
    for name in ["Georgia", "AppleSDGothicNeo-Regular", "HelveticaNeue"] {
        if let Some(id) = fonts.named(name) {
            face_ids.push(id);
        }
    }
    let probe_cps: Vec<u32> = (0u32..=0x7F)
        .chain([
            0x00A0, 0x00AD, 0x03B1, 0x05D0, 0x0627, 0x0915, 0x2014, 0x3042, 0x4E00, 0xAC00, 0xD7A3,
            0xFFFD, 0xFFFF, 0x1F600, 0x10FFFF,
        ])
        .collect();
    for id in face_ids {
        let table = fonts.font(id).table(*b"cmap").expect("cmap table");
        for &cp in &probe_cps {
            assert_eq!(
                cmap_gid(table.bytes(), cp),
                linear_cmap_gid(table.bytes(), cp),
                "face={id:?} cp=U+{cp:04X}"
            );
        }
    }

    // Synthetic Format 4 table with idRangeOffset == 0, non-zero idRangeOffset, gap, and gid == 0.
    let mut fmt4 = Vec::new();
    fmt4.extend_from_slice(&[0, 0, 0, 1]); // version=0, numTables=1
    fmt4.extend_from_slice(&[0, 3, 0, 1, 0, 0, 0, 12]); // platform=3, encoding=1, offset=12
    fmt4.extend_from_slice(&[0, 4, 0, 44, 0, 0, 0, 6, 0, 4, 0, 1, 0, 2]); // format=4, segCountX2=6 (3 segs)
    for v in [0x0042u16, 0x0052, 0xFFFF] {
        fmt4.extend_from_slice(&v.to_be_bytes()); // endCode
    }
    fmt4.extend_from_slice(&0u16.to_be_bytes()); // reservedPad
    for v in [0x0041u16, 0x0050, 0xFFFF] {
        fmt4.extend_from_slice(&v.to_be_bytes()); // startCode
    }
    for v in [10u16, 0, 1] {
        fmt4.extend_from_slice(&v.to_be_bytes()); // idDelta
    }
    for v in [0u16, 4, 0] {
        fmt4.extend_from_slice(&v.to_be_bytes()); // idRangeOffset (seg 1 points to glyphIdArray)
    }
    for v in [100u16, 0, 102] {
        fmt4.extend_from_slice(&v.to_be_bytes()); // glyphIdArray for 0x50..=0x52 (0x51 -> gid 0)
    }
    for cp in [
        0x0040, 0x0041, 0x0042, 0x0043, 0x0050, 0x0051, 0x0052, 0x0053, 0xFFFF, 0x10000,
    ] {
        assert_eq!(
            cmap_gid(&fmt4, cp),
            linear_cmap_gid(&fmt4, cp),
            "fmt4 cp={cp:#x}"
        );
    }
    assert_eq!(cmap_gid(&fmt4, 0x0041), Some(0x0041 + 10));
    assert_eq!(cmap_gid(&fmt4, 0x0050), Some(100));
    assert_eq!(cmap_gid(&fmt4, 0x0051), None);
    assert_eq!(cmap_gid(&fmt4, 0x0052), Some(102));
    assert_eq!(cmap_gid(&fmt4[..8], 0x0041), None);

    // Synthetic Format 12 table with 2 disjoint groups and astral range.
    let mut fmt12 = Vec::new();
    fmt12.extend_from_slice(&[0, 0, 0, 1]);
    fmt12.extend_from_slice(&[0, 3, 0, 10, 0, 0, 0, 12]);
    fmt12.extend_from_slice(&[0, 12, 0, 0, 0, 0, 0, 40, 0, 0, 0, 0, 0, 0, 0, 2]);
    for v in [0x0020u32, 0x0022, 5, 0x1F600, 0x1F602, 500] {
        fmt12.extend_from_slice(&v.to_be_bytes());
    }
    for cp in [
        0x001F, 0x0020, 0x0022, 0x0023, 0x1F5FF, 0x1F600, 0x1F602, 0x1F603,
    ] {
        assert_eq!(
            cmap_gid(&fmt12, cp),
            linear_cmap_gid(&fmt12, cp),
            "fmt12 cp={cp:#x}"
        );
    }
    assert_eq!(cmap_gid(&fmt12, 0x1F602), Some(502));
    assert_eq!(cmap_gid(&fmt12[..20], 0x0020), None);
}

#[test]
fn post_burst_scratch_trim_exhausted_fallback_drop_and_reset_reclaim_buffers() {
    let mut shaper = CoreTextShaper::default();
    let style = FontStyle {
        font: FontId(0),
        size: 14.0,
        ..Default::default()
    };
    let font = shaper.fallback("init", &style, Lang(0))[0].1;

    let burst = "const layout = computeGeometry(node); ".repeat(120);
    shaper.shape(&make_ltr_req(&burst, font, style.features));
    assert!(
        shaper.scratch.utf16.units.capacity() <= SCRATCH_HIGH_WATER,
        "utf16 scratch should trim after burst, cap={}",
        shaper.scratch.utf16.units.capacity()
    );
    assert!(
        shaper.scratch.glyphs.capacity() <= SCRATCH_HIGH_WATER,
        "glyphs scratch should trim after burst, cap={}",
        shaper.scratch.glyphs.capacity()
    );

    let emoji = "hi 😀";
    let runs = shaper.fallback(emoji, &style, Lang(0));
    assert!(!shaper.fallback_windows.is_empty());
    for (range, run_font) in runs {
        let _ = shaper.shape(&ShapeRequest {
            paragraph: emoji,
            shared: None,
            context: range.clone(),
            target: range,
            font: run_font,
            features: style.features,
            level: BidiLevel(0),
            script: exact_layout::Script(0),
            lang: Lang(0),
        });
    }
    assert!(
        shaper.fallback_windows.is_empty(),
        "exhausted fallback window should be reclaimed immediately"
    );

    shaper.reset_session_caches();
    assert_eq!(shaper.single_char_cache.capacity(), 0);
    assert_eq!(shaper.word_cache.len(), 0);
    assert_eq!(shaper.fallback_windows.capacity(), 0);
    assert_eq!(shaper.scratch.utf16.units.capacity(), 0);
}

#[test]
fn tokenization_releases_the_utf16_offset_table_at_the_limit() {
    let mut shaper = CoreTextShaper::default();
    let text = "é".repeat(SCRATCH_HIGH_WATER / 2);
    shaper.word_boundaries(&text, Lang(0)).unwrap();
    assert!(shaper.scratch.utf16.bytes.capacity() <= SCRATCH_HIGH_WATER);
}

#[test]
fn unavailable_tokenizer_skips_scratch_allocation() {
    let mut shaper = CoreTextShaper::default();
    shaper.tokenizers.insert(Lang(0), None);
    assert!(shaper.word_boundaries(&"a".repeat(4096), Lang(0)).is_none());
    assert_eq!(shaper.scratch.utf16.units.capacity(), 0);
}

#[test]
fn fallback_reuse_releases_large_certification_buffers() {
    let mut shaper = CoreTextShaper::default();
    let style = FontStyle::default();
    let text = "word ".repeat(500) + "😀";
    let runs = shaper.fallback(&text, &style, Lang(0));
    let (range, font) = &runs[0];
    assert!(range.len() > SCRATCH_HIGH_WATER);
    shaper.shape(&make_ltr_req(&text[range.clone()], *font, style.features));
    assert!(shaper.scratch.clusters.capacity() <= SCRATCH_HIGH_WATER);
}

#[test]
fn rollover_keeps_a_reread_word_and_evicts_its_cold_neighbor() {
    let mut shaper = CoreTextShaper::default();
    let req = make_ltr_req("0", FontId(0), FeatureSetId(0));
    let key = WordCacheKey::from_req(&req);
    let word = CachedWord {
        glyphs: Box::default(),
        cluster_count: 0,
        safe_interior_clusters: Box::default(),
    };
    for i in 0..MAX_WORD_CACHE_ENTRIES {
        shaper.word_cache.insert(key, &i.to_string(), word.clone());
    }
    let hit = shaper.try_shape_isolated_run(&req).unwrap();
    shaper.word_cache.insert(key, "next", word);
    assert_eq!(shaper.try_shape_isolated_run(&req), Some(hit));
    assert!(shaper.word_cache.get(&key, "1").is_none());
    assert!(shaper.word_cache.get(&key, "next").is_some());
    assert!(shaper.word_cache.len() <= MAX_WORD_CACHE_ENTRIES);
}

#[test]
fn clear_releases_oversized_word_cache_tables() {
    let mut shaper = CoreTextShaper::default();
    let req = make_ltr_req("0", FontId(0), FeatureSetId(0));
    let key = WordCacheKey::from_req(&req);
    let word = CachedWord {
        glyphs: Box::default(),
        cluster_count: 0,
        safe_interior_clusters: Box::default(),
    };
    let cache = &mut shaper.word_cache;
    for i in 0..512 {
        let face = WordCacheKey {
            font: FontId(i),
            ..key
        };
        cache.insert(face, "a", word.clone());
    }
    cache.rotate();
    assert_eq!(cache.buckets[1].len(), 512);
    cache.insert(key, "b", word.clone());
    cache.rotate();
    assert_eq!(cache.buckets[0].capacity(), 0);
    cache.insert(key, "c", word);
    assert!(cache.buckets.iter().all(|g| !g.is_empty()));
    cache.clear();
    assert_eq!(cache.len(), 0);
    assert!(cache.buckets.iter().all(|g| g.capacity() == 0));
}
