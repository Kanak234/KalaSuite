//! pdf.rs — the real PDF work: opening files, and building a new PDF from chosen pages.
//! WHY objects are copied, not pictures: text stays selectable and sharp, and files stay small.
use lopdf::{dictionary, Dictionary, Document, Object, ObjectId, Stream};
use std::collections::BTreeMap;

pub struct Source {
    pub name: String,
    pub doc: Document,
    pub bytes: Vec<u8>,
    pub pages: Vec<ObjectId>,
}

/// One page of the new document: which file, which page of it, and how far it is turned.
#[derive(Clone, PartialEq, Debug)]
pub struct Page {
    pub src: usize,
    pub num: usize,
    pub turn: i64,
}

#[derive(Clone, PartialEq, Default, Debug)]
pub struct Marks {
    pub watermark: String,
    pub numbers: bool,
}

pub fn open(name: &str, bytes: Vec<u8>) -> Result<Source, String> {
    let doc = Document::load_mem(&bytes).map_err(|_| format!("{name}: this PDF is damaged or not a PDF"))?;
    if doc.is_encrypted() || doc.was_encrypted() {
        return Err(format!("{name} is locked with a password. Unlock it first, then open it here."));
    }
    let pages: Vec<ObjectId> = doc.get_pages().into_values().collect();
    if pages.is_empty() {
        return Err(format!("{name} has no pages"));
    }
    Ok(Source { name: name.into(), doc, bytes, pages })
}

/// A page may take its size, fonts or rotation from the page tree above it. The copy loses that tree, so
/// such values are written into the page itself.
fn inherited(doc: &Document, page: ObjectId, key: &[u8]) -> Option<Object> {
    let mut id = page;
    for _ in 0..64 {
        let d = doc.get_dictionary(id).ok()?;
        if let Ok(v) = d.get(key) {
            return Some(v.clone());
        }
        id = d.get(b"Parent").ok()?.as_reference().ok()?;
    }
    None
}

fn number(o: &Object) -> Option<f32> {
    o.as_float().ok().or_else(|| o.as_i64().ok().map(|v| v as f32))
}

fn media_box(doc: &Document, page: &Dictionary) -> [f32; 4] {
    let read = |k: &[u8]| -> Option<[f32; 4]> {
        let (_, o) = doc.dereference(page.get(k).ok()?).ok()?;
        let v: Vec<f32> = o.as_array().ok()?.iter().filter_map(|x| number(doc.dereference(x).ok()?.1)).collect();
        let [a, b, c, d] = v[..] else { return None };
        Some([a.min(c), b.min(d), a.max(c), b.max(d)])
    };
    read(b"CropBox").or_else(|| read(b"MediaBox")).unwrap_or([0.0, 0.0, 595.0, 842.0])
}

/// Text for the built-in Helvetica font. Letters it does not have (Hindi, for example) are refused by `check_mark`.
fn pdf_text(s: &str) -> String {
    s.chars().flat_map(|c| if matches!(c, '(' | ')' | '\\') { vec!['\\', c] } else { vec![c] }).collect()
}

pub fn check_mark(s: &str) -> Result<(), String> {
    if s.chars().all(|c| (' '..='~').contains(&c)) { Ok(()) } else { Err("The watermark can use English letters, numbers and signs only.".into()) }
}

/// Rough width of Helvetica text (average letter = 0.52 of the size); good enough to centre it.
fn width(s: &str, size: f32) -> f32 {
    s.chars().count() as f32 * size * 0.52
}

fn overlay(b: [f32; 4], turn: i64, marks: &Marks, no: usize, total: usize) -> String {
    let turned = turn.rem_euclid(180) == 90;
    let (w, h) = if turned { (b[3] - b[1], b[2] - b[0]) } else { (b[2] - b[0], b[3] - b[1]) };
    // Makes (0,0) the bottom left corner as the reader sees it, whichever way the page is turned.
    let m = match turn.rem_euclid(360) {
        90 => format!("0 1 -1 0 {} {} cm", b[2], b[1]),
        180 => format!("-1 0 0 -1 {} {} cm", b[2], b[3]),
        270 => format!("0 -1 1 0 {} {} cm", b[0], b[3]),
        _ => format!("1 0 0 1 {} {} cm", b[0], b[1]),
    };
    let mut o = format!("q {m}\n");
    if !marks.watermark.trim().is_empty() {
        let t = marks.watermark.trim();
        // as large as fits along the diagonal
        let (sin, cos) = (h / w.hypot(h), w / w.hypot(h));
        let size = (w.hypot(h) * 0.72 / width(t, 1.0)).min(w.min(h) * 0.22);
        let (tw, th) = (width(t, size) / 2.0, size * 0.35);
        let (x, y) = (w / 2.0 - tw * cos + th * sin, h / 2.0 - tw * sin - th * cos);
        o += &format!("q /KalaFade gs 0.5 g BT /KalaFont {size:.2} Tf {cos:.4} {sin:.4} {:.4} {cos:.4} {x:.2} {y:.2} Tm ({}) Tj ET Q\n", -sin, pdf_text(t));
    }
    if marks.numbers {
        let t = format!("{no} / {total}");
        o += &format!("0.25 g BT /KalaFont 10 Tf {:.2} 20 Td ({t}) Tj ET\n", w / 2.0 - width(&t, 10.0) / 2.0);
    }
    o + "Q\n"
}

/// Adds our font and see-through setting to a page's resources, keeping everything that was there.
fn add_resources(doc: &Document, res: Option<Object>, font: ObjectId, fade: ObjectId) -> Dictionary {
    let dict = |o: &Object| doc.dereference(o).ok().and_then(|(_, o)| o.as_dict().ok().cloned());
    let mut r = res.as_ref().and_then(dict).unwrap_or_default();
    for (kind, name, id) in [("Font", "KalaFont", font), ("ExtGState", "KalaFade", fade)] {
        let mut d = r.get(kind.as_bytes()).ok().and_then(dict).unwrap_or_default();
        d.set(name, Object::Reference(id));
        r.set(kind, Object::Dictionary(d));
    }
    r
}

/// Builds the new PDF.
pub fn build(sources: &[Source], pages: &[Page], marks: &Marks) -> Result<Vec<u8>, String> {
    build_part(sources, pages, marks, 1, pages.len())
}

/// Builds some pages with the page numbers they have in the whole document. The preview needs one page only,
/// so it stays quick even when the whole PDF has hundreds.
pub fn build_part(sources: &[Source], pages: &[Page], marks: &Marks, first: usize, total: usize) -> Result<Vec<u8>, String> {
    if pages.is_empty() {
        return Err("There are no pages to save.".into());
    }
    check_mark(&marks.watermark)?;
    let mut out = Document::with_version("1.7");
    // 1. Copy the objects of every used file. Each file gets its own number range, so nothing clashes.
    let mut maps: BTreeMap<usize, Vec<ObjectId>> = BTreeMap::new();
    for p in pages {
        let s = sources.get(p.src).ok_or("a file is missing")?;
        if p.num >= s.pages.len() {
            return Err("a page is missing".into());
        }
        if maps.contains_key(&p.src) {
            continue;
        }
        let mut d = s.doc.clone();
        for id in &s.pages {
            for k in [&b"Resources"[..], b"MediaBox", b"CropBox", b"Rotate"] {
                if let Some(v) = inherited(&s.doc, *id, k) {
                    if let Ok(page) = d.get_dictionary_mut(*id) {
                        page.set(k, v);
                    }
                }
            }
        }
        d.renumber_objects_with(out.max_id + 1);
        maps.insert(p.src, d.get_pages().into_values().collect());
        out.max_id = out.max_id.max(d.max_id);
        out.objects.extend(d.objects);
    }
    let tree = out.new_object_id();
    let font = out.add_object(dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica-Bold", "Encoding" => "WinAnsiEncoding" });
    let fade = out.add_object(dictionary! { "Type" => "ExtGState", "ca" => 0.28f32, "CA" => 0.28f32 });
    // 2. Every chosen page becomes a fresh page object, so the same page can be used twice.
    let mut kids = Vec::new();
    for (i, p) in pages.iter().enumerate() {
        let mut d = out.get_dictionary(maps[&p.src][p.num]).map_err(|e| e.to_string())?.clone();
        let turn = (d.get(b"Rotate").ok().and_then(|r| out.dereference(r).ok()).and_then(|(_, r)| r.as_i64().ok()).unwrap_or(0) + p.turn).rem_euclid(360);
        d.set("Parent", Object::Reference(tree));
        d.set("Rotate", turn);
        d.remove(b"StructParents");
        if *marks != Marks::default() {
            let text = overlay(media_box(&out, &d), turn, marks, first + i, total);
            let mut c = vec![Object::Reference(out.add_object(Stream::new(dictionary! {}, b"q\n".to_vec())))];
            match d.get(b"Contents").ok().and_then(|c| out.dereference(c).ok().map(|(id, o)| (id, o.clone()))) {
                Some((_, Object::Array(a))) => c.extend(a),
                Some((Some(id), _)) => c.push(Object::Reference(id)),
                _ => {}
            }
            c.push(Object::Reference(out.add_object(Stream::new(dictionary! {}, format!("\nQ\n{text}").into_bytes()))));
            d.set("Contents", c);
            let r = add_resources(&out, d.get(b"Resources").ok().cloned(), font, fade);
            d.set("Resources", r);
        }
        kids.push(Object::Reference(out.add_object(d)));
    }
    // 3. A new page tree and catalog; old ones are not reachable any more and are removed.
    let n = kids.len() as i64;
    out.objects.insert(tree, Object::Dictionary(dictionary! { "Type" => "Pages", "Kids" => kids, "Count" => n }));
    let root = out.add_object(dictionary! { "Type" => "Catalog", "Pages" => tree });
    out.trailer = dictionary! { "Root" => root };
    out.prune_objects();
    out.compress();
    let mut v = Vec::new();
    out.save_to(&mut v).map_err(|e| e.to_string())?;
    Ok(v)
}

/// Draws one page as RGBA for the screen. A broken page gives None, never a crash.
pub fn picture(bytes: &[u8], page: usize, longest: f32) -> Option<([usize; 2], Vec<u8>)> {
    let bytes = bytes.to_vec();
    std::panic::catch_unwind(move || {
        use hayro::{hayro_interpret::InterpreterSettings, hayro_syntax::Pdf, vello_cpu::color::palette::css::WHITE, *};
        let pdf = Pdf::new(bytes).ok()?;
        let p = pdf.pages().get(page)?;
        let (w, h) = p.render_dimensions();
        let k = longest / w.max(h).max(1.0);
        let set = PixmapSettings { x_scale: k, y_scale: k, bg_color: WHITE };
        let m = render(p, &RenderCache::new(), &InterpreterSettings::default(), &RenderSettings::default(), &set);
        let size = [m.width() as usize, m.height() as usize];
        (size[0] > 0 && size[1] > 0).then(|| (size, m.data_as_u8_slice().to_vec()))
    })
    .ok()
    .flatten()
}

/// The words on a page, for the AI. Scanned pages have none.
pub fn words(s: &Source, num: usize, max: usize) -> String {
    let t = s.doc.extract_text(&[num as u32 + 1]).unwrap_or_default();
    t.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(max).collect()
}

#[cfg(test)]
pub mod tests {
    use super::*;
    /// A small PDF whose size and font sit on the page tree, as many real files do.
    pub fn sample(tag: &str, n: usize) -> Vec<u8> {
        let mut d = Document::with_version("1.5");
        let tree = d.new_object_id();
        let f = d.add_object(dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica" });
        let kids: Vec<Object> = (1..=n)
            .map(|i| {
                let c = d.add_object(Stream::new(dictionary! {}, format!("BT /F1 40 Tf 60 700 Td ({tag} page {i}) Tj ET").into_bytes()));
                Object::Reference(d.add_object(dictionary! { "Type" => "Page", "Parent" => tree, "Contents" => c }))
            })
            .collect();
        d.objects.insert(tree, Object::Dictionary(dictionary! { "Type" => "Pages", "Kids" => kids, "Count" => n as i64, "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()], "Resources" => dictionary! { "Font" => dictionary! { "F1" => f } } }));
        let root = d.add_object(dictionary! { "Type" => "Catalog", "Pages" => tree });
        d.trailer.set("Root", root);
        let mut v = Vec::new();
        d.save_to(&mut v).unwrap();
        v
    }
    #[test]
    fn merges_reorders_and_turns_real_pages() {
        let s = vec![open("a", sample("Alpha", 3)).unwrap(), open("b", sample("Beta", 2)).unwrap()];
        let p = |src, num, turn| Page { src, num, turn };
        let list = [p(1, 1, 0), p(0, 0, 90), p(1, 1, 0), p(0, 2, -90)];
        let out = open("out", build(&s, &list, &Marks::default()).unwrap()).unwrap();
        let text: Vec<String> = (0..4).map(|i| words(&out, i, 50)).collect();
        assert_eq!(text, ["Beta page 2", "Alpha page 1", "Beta page 2", "Alpha page 3"]);
        let turn = |i: usize| out.doc.get_dictionary(out.pages[i]).unwrap().get(b"Rotate").unwrap().as_i64().unwrap();
        assert_eq!((turn(0), turn(1), turn(3)), (0, 90, 270));
        assert!(!String::from_utf8_lossy(&out.bytes).contains("Alpha page 2")); // a removed page is really gone
    }
    #[test]
    fn marks_are_drawn_on_every_turn() {
        let s = vec![open("a", sample("Alpha", 1)).unwrap()];
        let ink = |v: &[u8]| v.chunks(4).filter(|p| p[0] < 250).count();
        for turn in [0, 90, 180, 270] {
            let l = [Page { src: 0, num: 0, turn }];
            let (sz, a) = picture(&build(&s, &l, &Marks::default()).unwrap(), 0, 400.0).unwrap();
            let m = build(&s, &l, &Marks { watermark: "DRAFT (1)".into(), numbers: true }).unwrap();
            let (_, b) = picture(&m, 0, 400.0).unwrap();
            assert!(ink(&a) > 50 && ink(&b) > ink(&a) + 1000, "{turn}: {} {}", ink(&a), ink(&b));
            assert_eq!(sz[0] > sz[1], turn % 180 == 90);
            // the page number sits at the bottom middle, as the reader sees it
            let (w, h) = (sz[0], sz[1]);
            let low = (h * 94 / 100..h).any(|y| (w * 45 / 100..w * 55 / 100).any(|x| b[(y * w + x) * 4] < 160));
            assert!(low, "number missing at turn {turn}");
        }
    }
    #[test]
    fn bad_input_is_refused() {
        assert!(open("x", b"hello".to_vec()).is_err());
        assert!(picture(b"hello", 0, 100.0).is_none());
        let s = vec![open("a", sample("A", 1)).unwrap()];
        assert!(build(&s, &[], &Marks::default()).is_err());
        assert!(build(&s, &[Page { src: 0, num: 9, turn: 0 }], &Marks::default()).is_err());
        assert!(check_mark("गोपनीय").is_err());
    }
}
