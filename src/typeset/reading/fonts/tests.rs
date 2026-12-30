//! How reading mode's fonts are registered with parley: a font file by its
//! path, so that the file is mapped only while parley draws with it.

use std::path::Path;

use parley::fontique::{Collection, SourceCache, SourceKind};
use parley::{FontContext, FontFamily, LayoutContext, PositionedLayoutItem, StyleProperty};
use resvg::usvg::fontdb;

use super::collection;
use crate::testing::Scratch;
use crate::typeset::fonts;

/// The fixture fonts' directory.
const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/fonts");

/// Copies the fixture fonts `names` into `dir` and loads each copy into a
/// database, so that every face is a file of its own path there.
fn copies(dir: &Path, names: &[&str]) -> fontdb::Database {
    let mut database = fontdb::Database::new();
    for name in names {
        let copy = dir.join(name);
        std::fs::copy(Path::new(FIXTURES).join(name), &copy).expect("the fixture is copied");
        database.load_font_file(&copy).expect("the copy loads");
    }
    database
}

/// The collection that registers each file's bytes, as `collection` did
/// before the files were registered by path: the reference of the faces.
fn by_bytes(database: &fontdb::Database) -> Collection {
    let mut collection = Collection::new(parley::fontique::CollectionOptions {
        shared: false,
        system_fonts: false,
    });
    let mut database = database.clone();
    let mut files = std::collections::HashSet::new();
    let faces: Vec<_> = database
        .faces()
        .map(|face| (face.id, face.source.clone()))
        .collect();
    for (id, source) in faces {
        if let fontdb::Source::File(path) | fontdb::Source::SharedFile(path, _) = source
            && !files.insert(path)
        {
            continue;
        }
        if let Some((data, _)) = fonts::face_data(&mut database, id) {
            collection.register_fonts(parley::fontique::Blob::new(data), None);
        }
    }
    collection
}

/// A TrueType collection of the fonts `faces`: its header and their table
/// directories with each table's offset moved past what comes before its
/// font.
fn collection_file(faces: &[&[u8]]) -> Vec<u8> {
    let header = 12 + 4 * faces.len();
    let mut offsets = Vec::new();
    let mut body = Vec::new();
    for face in faces {
        let start = header + body.len();
        offsets.push(start as u32);
        let mut face = face.to_vec();
        let tables = usize::from(u16::from_be_bytes([face[4], face[5]]));
        for table in 0..tables {
            let at = 12 + 16 * table + 8;
            let offset = u32::from_be_bytes(face[at..at + 4].try_into().unwrap());
            face[at..at + 4].copy_from_slice(&(offset + start as u32).to_be_bytes());
        }
        body.extend(face);
        body.resize(body.len().next_multiple_of(4), 0);
    }
    let mut file = b"ttcf\0\x01\0\0".to_vec();
    file.extend((faces.len() as u32).to_be_bytes());
    for offset in offsets {
        file.extend(offset.to_be_bytes());
    }
    file.extend(body);
    file
}

/// Whether the process maps the file at `path`, as `/proc/self/maps` lists it.
#[cfg(target_os = "linux")]
fn mapped(path: &Path) -> bool {
    let maps = std::fs::read_to_string("/proc/self/maps").expect("the maps are read");
    maps.lines()
        .any(|line| line.split_whitespace().last() == path.to_str())
}

#[cfg(target_os = "linux")]
#[test]
fn the_collection_does_not_keep_the_font_files_mapped() {
    let dir = Scratch::new("fonts-by-path");
    let names = ["DejaVuSans.ttf", "NotoSansMono.ttf"];
    let database = copies(&dir, &names);
    let _collection = collection(&database);
    for name in names {
        let path = dir.join(name);
        assert!(
            !mapped(&path),
            "{} is still mapped once the collection is built",
            path.display()
        );
    }
}

#[test]
fn the_faces_of_a_family_are_in_the_same_order_as_when_registered_by_bytes() {
    // The face a family's query finds is the first registered of those that
    // match, so the order of the faces, and which file each is, must not
    // change with the way they are registered. Two files of one face differ
    // only by a byte after the font, which tells them apart.
    let dir = Scratch::new("fonts-same-order");
    let mut database = copies(
        &dir,
        &[
            "DejaVuSans.ttf",
            "DejaVuSans-Bold.ttf",
            "DejaVuSans-Oblique.ttf",
            "NotoSansMono.ttf",
        ],
    );
    let mut twin = std::fs::read(Path::new(FIXTURES).join("DejaVuSans.ttf")).expect("read");
    twin.push(0);
    let path = dir.join("Twin.ttf");
    std::fs::write(&path, twin).expect("written");
    database.load_font_file(&path).expect("the twin loads");
    let mut by_path = collection(&database);
    let mut bytes = by_bytes(&database);
    let names: Vec<String> = by_path.family_names().map(str::to_owned).collect();
    assert!(names.len() >= 2, "the families: {names:?}");
    let faces = |collection: &mut Collection, name: &str| {
        let id = collection.family_id(name)?;
        let family = collection.family(id)?;
        let faces: Vec<_> = family
            .fonts()
            .iter()
            .map(|font| {
                let file = match font.source().kind() {
                    SourceKind::Memory(data) => data.data().to_vec(),
                    SourceKind::Path(path) => std::fs::read(path).expect("the file reads"),
                };
                (
                    font.index(),
                    font.weight(),
                    font.style(),
                    font.width(),
                    file,
                )
            })
            .collect();
        Some(faces)
    };
    for name in &names {
        assert!(
            faces(&mut by_path, name) == faces(&mut bytes, name),
            "the faces of {name}"
        );
    }
}

/// The files' bytes of the fonts that the glyphs of `text` come from, laid
/// out in DejaVu Sans and then Noto Sans Mono.
fn drawn_from(fonts: &mut FontContext, text: &str) -> Vec<Vec<u8>> {
    let mut layout: LayoutContext<crate::typeset::reading::text::Brush> = LayoutContext::new();
    let mut builder = layout.ranged_builder(fonts, text, 1.0, true);
    builder.push_default(StyleProperty::FontFamily(FontFamily::Source(
        "'DejaVu Sans', 'Noto Sans Mono'".into(),
    )));
    builder.push_default(StyleProperty::FontSize(16.0));
    let mut built = builder.build(text);
    built.break_all_lines(None);
    let mut files = Vec::new();
    for line in built.lines() {
        for item in line.items() {
            if let PositionedLayoutItem::GlyphRun(run) = item {
                files.push(run.run().font().data.data().to_vec());
            }
        }
    }
    files
}

/// The fonts of the copies of DejaVu Sans and Noto Sans Mono in `dir`.
fn two_fonts(dir: &Path) -> FontContext {
    let database = copies(dir, &["DejaVuSans.ttf", "NotoSansMono.ttf"]);
    FontContext {
        collection: collection(&database),
        source_cache: SourceCache::default(),
    }
}

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(Path::new(FIXTURES).join(name)).expect("the fixture reads")
}

#[test]
fn a_font_file_removed_after_the_collection_is_built_does_not_panic() {
    // A file that is gone when parley first tries it is not read, and the
    // text is drawn from the next font.
    let text = "Hello, world, code: let x = 1;";
    let present = Scratch::new("fonts-present");
    let drawn = drawn_from(&mut two_fonts(&present), text);
    assert!(
        drawn == [fixture("DejaVuSans.ttf")],
        "drawn from the first font"
    );
    let dir = Scratch::new("fonts-removed");
    let mut fonts = two_fonts(&dir);
    std::fs::remove_file(dir.join("DejaVuSans.ttf")).expect("the copy is removed");
    let drawn = drawn_from(&mut fonts, text);
    assert!(
        drawn == [fixture("NotoSansMono.ttf")],
        "drawn from the second font"
    );
}

#[test]
#[ignore = "kiri panics: whether to accept, keep the maps or catch the panic is the maintainer's decision"]
fn a_font_file_that_is_no_font_after_the_collection_is_built_does_not_panic__known_bug() {
    let dir = Scratch::new("fonts-broken");
    let mut fonts = two_fonts(&dir);
    let broken = dir.join("broken");
    std::fs::write(&broken, b"not a font").expect("written");
    std::fs::rename(&broken, dir.join("DejaVuSans.ttf")).expect("renamed");
    drawn_from(&mut fonts, "Hello, world");
}

#[test]
fn the_faces_of_a_collection_file_alike_in_style_are_in_the_same_order_as_by_bytes() {
    // Two faces of one file with one family, weight, style and width: the
    // first of them in the list wins the query.
    let dir = Scratch::new("fonts-twins");
    let regular = std::fs::read(Path::new(FIXTURES).join("DejaVuSans.ttf")).expect("read");
    let path = dir.join("twins.ttc");
    std::fs::write(&path, collection_file(&[&regular, &regular])).expect("written");
    let mut database = fontdb::Database::new();
    database
        .load_font_file(&path)
        .expect("the collection loads");
    assert_eq!(database.len(), 2, "both faces");
    let indices = |mut collection: Collection| -> Vec<u32> {
        let id = collection.family_id("DejaVu Sans").expect("the family");
        let family = collection.family(id).expect("the family");
        family.fonts().iter().map(|font| font.index()).collect()
    };
    assert_eq!(indices(collection(&database)), indices(by_bytes(&database)));
}
