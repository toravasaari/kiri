# Module map

This page is made from the `//!` documents of `src/` by `scripts/module-map.py`. Do not edit it: change the document of the file and run `make module-map`. A file that is only test code has no row; it is named as "Tests:" on the row of the file that declares it.

## The base

### [`src/base/`](../src/base/mod.rs)

Pieces of code about nothing of kiri's own, which every part may use: they use no part and do no I/O.

| File | What it does |
|---|---|
| [`budget.rs`](../src/base/budget.rs) | The rule that picks what to let go of when a budget of bytes is over: the least recently used first. Tests: `tests.rs`. |
| [`lock.rs`](../src/base/lock.rs) | The lock of a mutex, taken also after a thread panicked while it held it. |

## The typesetting engine

### [`src/typeset/`](../src/typeset/mod.rs)

The typesetting engine: the document model, parsing, themes, the look, both layout engines and the images and diagrams drawn from given data. Tests: `measured.rs`, `measured/`, `notation.rs`, `parity.rs`, `parity/`.

| File | What it does |
|---|---|
| [`align.rs`](../src/typeset/align.rs) | `Align`: the one way from a place in one version of a document to the place in the next, worked out from how the two versions compared. |
| [`anchors.rs`](../src/typeset/anchors.rs) | The ids of headings, as GitHub makes them, so that `[a](#installation)` goes where it does there. |
| [`block.rs`](../src/typeset/block.rs) | The table of the blocks of the shown documents, which gives each laid-out line the block it comes from. |
| [`caps.rs`](../src/typeset/caps.rs) | What the output terminal can do, as plain data: the renderer and the pager take it as input, and `term` finds it out. |
| [`cells.rs`](../src/typeset/cells.rs) | Which cells pixels cover: the rules by which links, in reading mode and on a PDF's pages, and the pictures that play in reading mode find theirs. Tests: `props.rs`, `tests.rs`. |
| [`color.rs`](../src/typeset/color.rs) | Colours and underline styles: the values the theme and the renderers share, and the page's colours as RGB, which mixing them needs. |
| [`compare.rs`](../src/typeset/compare.rs) | The comparison of two versions of a document: which blocks of one stayed, changed, were added or were removed in the other. Tests: `tests.rs`. |
| [`contents.rs`](../src/typeset/contents.rs) | The contents of the shown documents: their headings, or entries given as a list, as a flat list, and the entry the reader is in. Tests: `tests.rs`. |
| [`controls.rs`](../src/typeset/controls.rs) | Control characters replaced with U+FFFD, the one rule that keeps the text kiri shows from sending escape sequences to the terminal. |
| [`diagnostic.rs`](../src/typeset/diagnostic.rs) | Diagnostics: what kiri found wrong while it read, loaded or drew a document, and shows the reader without stopping. |
| [`driver.rs`](../src/typeset/driver.rs) | The driver of the layout: it walks what is to be laid out, one document or several files, and gives back the lines and the table of their blocks. Tests: `tests.rs`. |
| [`facts.rs`](../src/typeset/facts.rs) | What kiri knows of particular terminals by their name, in one table beside the capabilities. |
| [`fonts.rs`](../src/typeset/fonts.rs) | The one font database that text is drawn with, in SVG images and in reading mode, and the lists of the families kiri falls back to. |
| [`grid.rs`](../src/typeset/grid.rs) | Rows of cells, as a table or a front matter's map has them, built from the document model for both layouts. |
| [`hidden.rs`](../src/typeset/hidden.rs) | Which characters of a paragraph or a line of code turn the text or are replaced by a mark, and the notice a code block shows about them. |
| [`in_place.rs`](../src/typeset/in_place.rs) | Files of a stream laid out again in place: their new lines take the place of the old ones, and the lines of the other files stay. Tests: `props.rs`, `tests.rs`. |
| [`input.rs`](../src/typeset/input.rs) | The table of input formats: what a file given on the command line is, and how it is parsed. |
| [`inputs.rs`](../src/typeset/inputs.rs) | `Inputs`: the options that a layout takes besides the document, such as the images, the capabilities and the theme. Tests: `tests.rs`. |
| [`laid.rs`](../src/typeset/laid.rs) | `Laid`, a layout and the questions that are asked of it. Tests: `tests.rs`. |
| [`layers.rs`](../src/typeset/layers.rs) | Highlights over the lines of a layout: what the state engine wants shown on a range of the document, and how both layouts paint it. |
| [`loading.rs`](../src/typeset/loading.rs) | The pixels of what stands in for an image while it loads: the image the block showed before, dimmed, and a thin moving band below it. |
| [`locate.rs`](../src/typeset/locate.rs) | Where a stretch of the document is shown, and what is at a cell of the screen. Tests: `tests.rs`. |
| [`marking.rs`](../src/typeset/marking.rs) | The marks of hidden characters put into styled text: where a text is cut, what becomes of each part, and the settings that decide it. Tests: `paths.rs`, `tests.rs`. |
| [`model.rs`](../src/typeset/model.rs) | Document model shared by all input formats and backends. Tests: `props.rs`. |
| [`near.rs`](../src/typeset/near.rs) | What a layout in steps lays out near the view and lets go of far from it: the stretches of a large block and the pages of reading mode. Tests: `tests.rs`. |
| [`placements.rs`](../src/typeset/placements.rs) | The walk over laid lines that gives each image placed once, in view first and then by distance. Tests: `tests.rs`. |
| [`position.rs`](../src/typeset/position.rs) | A place in a document: which file, which block, and where in the block. |
| [`progress.rs`](../src/typeset/progress.rs) | A layout made in steps: what it keeps between two steps, and the steps that lay out the next pieces from where it stopped. Tests: `tests.rs`. |
| [`rendition.rs`](../src/typeset/rendition.rs) | The renditions of an embed: the ways it can be shown, in the order it prefers them, which of them a terminal shows, and the choice between them. |
| [`size.rs`](../src/typeset/size.rs) | Text sizes: the values the theme and the renderers share, as kitty's text sizing protocol takes them. Tests: `props.rs`, `tests.rs`. |
| [`source_lines.rs`](../src/typeset/source_lines.rs) | The lines of a source: where each ends, how many there are and where one is in its document, counted one way for every reader of a source. |
| [`source_rows.rs`](../src/typeset/source_rows.rs) | `SourceRows`: the rows of a CSV or TSV file as a table of the document model holds them, with the source held once and where each row starts. |
| [`stretch.rs`](../src/typeset/stretch.rs) | Where a large block is cut: its lines in stretches, each a range of whole lines that the layout lays out on its own. |
| [`style.rs`](../src/typeset/style.rs) | Styled text: the unit between layout and output. |
| [`targets.rs`](../src/typeset/targets.rs) | What a document has that can be followed, drawn or copied: its links, its embeds and its blocks of code, as stretches of its text. Tests: `tests.rs`. |
| [`text.rs`](../src/typeset/text.rs) | The text of a document: the texts of each block, and the text of the shown documents as a whole. Tests: `props.rs`, `tests.rs`. |
| [`top_row.rs`](../src/typeset/top_row.rs) | What the top row of a code block's box holds, decided once for both layouts, each of which places it in one function of its own. |
| [`walk.rs`](../src/typeset/walk.rs) | The walk over the pieces of a file, as a place that can be kept, so that a walk that stops can go on where it stopped. |
| [`wrap.rs`](../src/typeset/wrap.rs) | Word wrapping for styled text. Tests: `props.rs`, `tests.rs`. |

### [`src/typeset/diagrams/`](../src/typeset/diagrams/mod.rs)

The diagram languages that kiri draws itself: each has a file here, and one entry in `language.rs`.

| File | What it does |
|---|---|
| [`error.rs`](../src/typeset/diagrams/error.rs) | `DiagramError`: why a diagram could not be drawn, such as `no output file` or a renderer's own message. |
| [`language.rs`](../src/typeset/diagrams/language.rs) | The languages kiri draws diagrams in, and what it knows about each: plain data, with a function where languages differ in what they do. |
| [`math.rs`](../src/typeset/diagrams/math.rs) | Formulas in LaTeX, as ` ```math ` blocks and `$$…$$` give them, drawn by RaTeX inside kiri. |
| [`names.rs`](../src/typeset/diagrams/names.rs) | What kiri looks up for a diagram language by its name: its theme names, its name in messages, and the page its source chooses. |
| [`output.rs`](../src/typeset/diagrams/output.rs) | `Output`: what an external command writes, which a language's configuration file's text depends on. |
| [`renderer.rs`](../src/typeset/diagrams/renderer.rs) | The `Renderer` trait, the renderers built into kiri, and the stand-in for no renderer at all. |
| [`request.rs`](../src/typeset/diagrams/request.rs) | The types for a request to a diagram renderer and its reply: the page's theme, a request to draw, and the drawing that comes back. |

### [`src/typeset/diagrams/mermaid/`](../src/typeset/diagrams/mermaid/mod.rs)

What kiri knows about Mermaid, whichever renderer draws it: its directives and front matter, the settings kiri gives a diagram, and mermaid-cli's command line.

| File | What it does |
|---|---|
| [`merman.rs`](../src/typeset/diagrams/mermaid/merman.rs) | Mermaid diagrams, drawn by merman inside kiri. |

### [`src/typeset/images/`](../src/typeset/images/mod.rs)

The pure parts of loading images, with the store of what was loaded.

| File | What it does |
|---|---|
| [`animation.rs`](../src/typeset/images/animation.rs) | The frames of an animated GIF, WebP or APNG, composed to full frames. Tests: `tests.rs`. |
| [`bookmarks.rs`](../src/typeset/images/bookmarks.rs) | The outline of a PDF, its bookmarks, as it is read a slice at a time. |
| [`build.rs`](../src/typeset/images/build.rs) | Pictures laid on the canvas of their cells, and the frames of an animated picture built off the loop. Tests: `tests.rs`. |
| [`decode.rs`](../src/typeset/images/decode.rs) | Decoding image files, raster and SVG, each within a size limit. Tests: `tests.rs`. |
| [`drawn.rs`](../src/typeset/images/drawn.rs) | Diagrams made into images as their renderer drew them. Tests: `tests.rs`. |
| [`error.rs`](../src/typeset/images/error.rs) | `ImageError`: why an image could not be loaded, in words for a warning. |
| [`heading.rs`](../src/typeset/images/heading.rs) | Headings drawn as images of their text, for a terminal that draws images but cannot draw large text. Tests: `tests.rs`. |
| [`key.rs`](../src/typeset/images/key.rs) | `ImageKey`, `ReadingKey` and `PlacedKey`: the key into `Images`, the key of a part of a reading mode page, and the key of what a placement shows. |
| [`marks.rs`](../src/typeset/images/marks.rs) | The marks drawn into an animated picture: a play button over its first frame when stopped, and a replay icon in the corner of its last frame once it has played. Tests: `tests.rs`. |
| [`options.rs`](../src/typeset/images/options.rs) | How the images of a document are loaded, and its diagrams drawn, and the documents shown together whose images are loaded with each other's. |
| [`page_links.rs`](../src/typeset/images/page_links.rs) | The links of a PDF's page: where each is on the page, where it goes, and the frame the PDF asks for around it. Tests: `props.rs`. |
| [`page_text.rs`](../src/typeset/images/page_text.rs) | The text of a PDF's page: its lines, and where each character of them is on the page, so that a part of the text can be boxed. Tests: `testing.rs`, `tests.rs`. |
| [`pdf.rs`](../src/typeset/images/pdf.rs) | PDF pages: a document opened from its bytes, the size of each page, and a page drawn at the width it is shown, by hayro. Tests: `tests.rs`. |
| [`plan.rs`](../src/typeset/images/plan.rs) | The plan of which images a document wants: its lone images, the code blocks a renderer draws, and, when asked for, headings and images in text. Tests: `tests.rs`. |
| [`size.rs`](../src/typeset/images/size.rs) | How large an image is shown, in pixels and in terminal cells. Tests: `props.rs`, `tests.rs`. |
| [`store.rs`](../src/typeset/images/store.rs) | The store of loaded images that layout reads: every image of a document by its key, loaded or not, with what stands in for the ones still loading. Tests: `props.rs`, `tests.rs`. |
| [`svg.rs`](../src/typeset/images/svg.rs) | SVG images: parsing, and drawing at the size they are shown. |
| [`url.rs`](../src/typeset/images/url.rs) | What an image URL means: the bytes in a `data:` URL, the local file that a `file:` URL or a path names, and its scheme. |
| [`warnings.rs`](../src/typeset/images/warnings.rs) | The warnings about images and diagrams that did not load: the `Diagnostic`s made from an `ImageKey` and an `ImageError`. |

### `src/typeset/images/page_text/`

| File | What it does |
|---|---|
| [`matching.rs`](../src/typeset/images/page_text/matching.rs) | Where a search term is in the text of a PDF's page, which is cut into lines as the page draws them. Tests: `tests.rs`. |

### `src/typeset/images/pdf/`

| File | What it does |
|---|---|
| [`destinations.rs`](../src/typeset/images/pdf/destinations.rs) | Where a link or a bookmark of a PDF goes: a page of the document, found from a destination or its name, or an address. Tests: `tests.rs`. |
| [`links.rs`](../src/typeset/images/pdf/links.rs) | The links of a PDF's page, read from its annotations: the parts of the page as drawn that each covers, where it goes, and the frame it asks for. Tests: `tests.rs`. |
| [`outline.rs`](../src/typeset/images/pdf/outline.rs) | The outline of a PDF, its bookmarks, read a slice at a time. Tests: `tests.rs`. |
| [`page_text.rs`](../src/typeset/images/pdf/page_text.rs) | The text of a PDF's page, read from the glyphs hayro gives. Tests: `tests.rs`. |
| [`text.rs`](../src/typeset/images/pdf/text.rs) | The text strings of a PDF as text: UTF-16, UTF-8 or the encoding PDF has of its own. Tests: `tests.rs`. |

### `src/typeset/images/store/`

| File | What it does |
|---|---|
| [`links.rs`](../src/typeset/images/store/links.rs) | The links of the drawn pages of PDFs that the store keeps, by document and page number, within a limit. |

### [`src/typeset/layout/`](../src/typeset/layout/mod.rs)

Document model to styled lines of a fixed width. Tests: `summary.rs`, `tests.rs`.

| File | What it does |
|---|---|
| [`centred.rs`](../src/typeset/layout/centred.rs) | A centred wrapper such as `<p align="center">` in the cell layout: its paragraphs, headings and pictures centred in its room. |
| [`code.rs`](../src/typeset/layout/code.rs) | Code blocks and the colours code takes from its highlighting theme. |
| [`definition.rs`](../src/typeset/layout/definition.rs) | Definition lists in text mode: a term in bold, and its definitions indented as a list's items are. |
| [`embed.rs`](../src/typeset/layout/embed.rs) | Images and formulas inside running text: made into spans that are the cells of an image, and placed in the lines the wrapper made of them. |
| [`front_matter.rs`](../src/typeset/layout/front_matter.rs) | Front matter, as a table of its keys and values or as a code block. |
| [`header.rs`](../src/typeset/layout/header.rs) | The header of a file among several: its rows, and the one row of it that stays at the top of the pager when the rows are scrolled past. |
| [`heading.rs`](../src/typeset/layout/heading.rs) | A heading: its sized or plain text lines, or the rows of its image, and the rule under it. |
| [`highlight.rs`](../src/typeset/layout/highlight.rs) | Syntax highlighting for code blocks, with the grammars and the themes of two-face. |
| [`image_block.rs`](../src/typeset/layout/image_block.rs) | An image block: a paragraph of only an image, or of only a link around one, laid out as the rendition its offers resolve to. |
| [`image_file.rs`](../src/typeset/layout/image_file.rs) | An image file shown on its own, as one of several files is. |
| [`inlines.rs`](../src/typeset/layout/inlines.rs) | The layout of inline content: text, emphasis, code, links, scripts, and the images and formulas that are drawn in the text. Tests: `tests.rs`. |
| [`layers.rs`](../src/typeset/layout/layers.rs) | The text layout's painter for the state engine's highlights (`typeset/layers.rs`). Tests: `tests.rs`. |
| [`list.rs`](../src/typeset/layout/list.rs) | Bullet, numbered and task lists. |
| [`marking.rs`](../src/typeset/layout/marking.rs) | The marks of hidden characters in the cell layout: their colours in code and in running text, and the message below a code block that has some. Tests: `tests.rs`. |
| [`page_boxes.rs`](../src/typeset/layout/page_boxes.rs) | The boxes over the picture of a page of a PDF: those of the matches of a search and of the selected link, in pixels, cut into bands of a few rows. Tests: `tests.rs`. |
| [`pdf_page.rs`](../src/typeset/layout/pdf_page.rs) | A page of a PDF, at its natural size at the run's zoom. Tests: `tests.rs`. |
| [`quote.rs`](../src/typeset/layout/quote.rs) | Block quotes and GitHub alerts. |
| [`rows.rs`](../src/typeset/layout/rows.rs) | Long tables in the pager's cell layout, laid out a stretch of rows at a time. |
| [`script.rs`](../src/typeset/layout/script.rs) | Unicode's superscript and subscript characters, for `<sup>` and `<sub>` where text cannot be drawn smaller. |
| [`table.rs`](../src/typeset/layout/table.rs) | Tables drawn with box-drawing characters, or stacked when too narrow. Tests: `tests.rs`. |

### `src/typeset/layout/highlight/`

| File | What it does |
|---|---|
| [`languages.rs`](../src/typeset/layout/highlight/languages.rs) | The names a fence may give a language, and the grammar each one gets. Tests: `tests.rs`. |

### `src/typeset/locate/`

| File | What it does |
|---|---|
| [`page.rs`](../src/typeset/locate/page.rs) | What is kept of a page of reading mode that is let go far from the view: a record of what its rows show, and the lines that stand in their place. Tests: `tests.rs`. |
| [`page_links.rs`](../src/typeset/locate/page_links.rs) | The links of a PDF's page in the map: each is a stretch of its own of the page's block, on the lines that carry it. |

### [`src/typeset/parse/`](../src/typeset/parse/mod.rs)

Markdown source to document model, through comrak's syntax tree. Tests: `inline_places.rs`, `tests.rs`.

| File | What it does |
|---|---|
| [`csv.rs`](../src/typeset/parse/csv.rs) | CSV and TSV source to document model: one table, the first row as its header, as GitHub shows such a file. Tests: `grown.rs`, `props.rs`, `tests.rs`. |
| [`definitions.rs`](../src/typeset/parse/definitions.rs) | Definition lists in Markdown, as comrak's `description_lists` reads them: `Term` over one or more `: definition` lines. |
| [`depth.rs`](../src/typeset/parse/depth.rs) | How deep the blocks and the inlines of a document may nest, and what is read of the nesting past that. Tests: `tests.rs`. |
| [`footnotes.rs`](../src/typeset/parse/footnotes.rs) | Footnotes: a reference in the text and the notes after the document, built from the anchors, links and lists that the document model already has. Tests: `tests.rs`. |
| [`front_matter.rs`](../src/typeset/parse/front_matter.rs) | Front matter: a block of metadata at the very start of a file, between two delimiter lines, as Jekyll, Hugo and GitLab read it. Tests: `tests.rs`. |
| [`html.rs`](../src/typeset/parse/html.rs) | The HTML in Markdown: its tokens, attributes and entities, and the tree and the table by which kiri reads it. Tests: `tests.rs`. |
| [`unknown.rs`](../src/typeset/parse/unknown.rs) | Markdown elements that the parser leaves out of the document. |

### `src/typeset/parse/html/`

| File | What it does |
|---|---|
| [`blocks.rs`](../src/typeset/parse/html/blocks.rs) | The tree of the HTML in a container read as the blocks of the model, by the table of elements and the level of HTML. |
| [`elements.rs`](../src/typeset/parse/html/elements.rs) | The table of HTML elements that kiri knows: one row for each, with its kind, the level of HTML it belongs to, what it holds and how it is treated. |
| [`inline.rs`](../src/typeset/parse/html/inline.rs) | Tags of HTML in running text joined into the inlines they make. |
| [`lists.rs`](../src/typeset/parse/html/lists.rs) | The `<ul>`, `<ol>` and `<dl>` of a container read as lists of the model, each `<li>` an item whose blocks are read as a `<details>` reads its own. |
| [`tables.rs`](../src/typeset/parse/html/tables.rs) | The `<table>` of a container read as a table of the model, each cell the blocks that its `<td>` or `<th>` holds. |
| [`tree.rs`](../src/typeset/parse/html/tree.rs) | The tree of the block elements in the HTML blocks of a document and the Markdown blocks between them, built once from their tokens. Tests: `tests.rs`. |

### [`src/typeset/reading/`](../src/typeset/reading/mod.rs)

Reading mode: the document's text laid out in a proportional font and drawn as pixels, as a browser shows it. Tests: `testing.rs`.

| File | What it does |
|---|---|
| [`animated.rs`](../src/typeset/reading/animated.rs) | Animated pictures in reading mode: a hole on the page where a picture goes, carrying its id, and the drawing of parts with the pictures in their states. |
| [`colr.rs`](../src/typeset/reading/colr.rs) | Colour glyphs, as emoji fonts such as Noto Color Emoji draw them with the COLR table, painted with tiny-skia. |
| [`copies.rs`](../src/typeset/reading/copies.rs) | Images scaled to the size a layout shows them at, kept between layouts, so that a layout does not scale every picture again. Tests: `tests.rs`. |
| [`engine.rs`](../src/typeset/reading/engine.rs) | Reading mode's pages shown in the terminal, through kitty's Unicode placeholders. Tests: `tests.rs`. |
| [`fonts.rs`](../src/typeset/reading/fonts.rs) | The fonts reading mode lays text out in: the shared fontdb database that SVG images use (`typeset::fonts::Fonts`), handed to parley. Tests: `tests.rs`. |
| [`gallery.rs`](../src/typeset/reading/gallery.rs) | The pictures of a page in reading mode, found in the images that were loaded for the document. Tests: `tests.rs`. |
| [`glyph_cache.rs`](../src/typeset/reading/glyph_cache.rs) | Glyphs drawn once, in a cache, since drawing a glyph's outline is most of what drawing text costs and the same glyph comes again and again. Tests: `tests.rs`. |
| [`hashes.rs`](../src/typeset/reading/hashes.rs) | The hashes that name a reading-mode page's pixels to the terminal: the inputs its parts share, the page's id made from them, and each part's own. Tests: `tests.rs`. |
| [`inlines.rs`](../src/typeset/reading/inlines.rs) | The inline layout of reading mode: the runs of styled text that a paragraph's inlines make, with the pictures that stand in them. Tests: `tests.rs`. |
| [`layers.rs`](../src/typeset/reading/layers.rs) | Reading mode's painter for the state engine's highlights: an overlay on the page, with the boxes of matches and a frame round what is selected. |
| [`look.rs`](../src/typeset/reading/look.rs) | Reading mode's brushes: the one look, resolved into the colours the page is drawn with (`page_look`). |
| [`marking.rs`](../src/typeset/reading/marking.rs) | The marks of hidden characters in reading mode: their colours, and the runs that they cut. Tests: `tests.rs`. |
| [`octicons.rs`](../src/typeset/reading/octicons.rs) | The icons GitHub shows on its alerts and on a block of code to copy, drawn as pictures: reading mode's text has no symbols font to take them from. |
| [`page.rs`](../src/typeset/reading/page.rs) | A run of a document's text blocks laid out as a page, as GitHub sets them, with their margins collapsing between blocks as in CSS. Tests: `finds.rs`, `summary.rs`, `tests.rs`. |
| [`paint.rs`](../src/typeset/reading/paint.rs) | Laid-out text drawn as pixels: its glyphs' outlines, through skrifa, filled with tiny-skia. Tests: `tests.rs`. |
| [`parts_draw.rs`](../src/typeset/reading/parts_draw.rs) | Drawing the parts of a reading-mode page: the pixels of a part, and of a slice of a band, through the glyphs every part shares. |
| [`pen.rs`](../src/typeset/reading/pen.rs) | Reading mode's pen for the driver, which holds the pieces that reading mode lays out as one stream of pixels. Tests: `tests.rs`. |
| [`pixels.rs`](../src/typeset/reading/pixels.rs) | The pixels of a picture on a reading-mode page, premultiplied once when the picture is made, so that drawing it is a blit and not a copy. |
| [`places.rs`](../src/typeset/reading/places.rs) | Which block and which text a row of a reading page shows, and what of the document each text on the page shows. Tests: `tests.rs`. |
| [`text.rs`](../src/typeset/reading/text.rs) | Text laid out in a proportional font with parley: runs of styled text in, lines with their baselines and the boxes of any part of the text out. Tests: `tests.rs`. |

### `src/typeset/reading/page/`

| File | What it does |
|---|---|
| [`centred.rs`](../src/typeset/reading/page/centred.rs) | A centred wrapper such as `<p align="center">` in reading mode's page: its paragraphs, headings and pictures centred in its room. |
| [`code.rs`](../src/typeset/reading/page/code.rs) | Code blocks and diagrams in reading mode's page, and the bands that a long one is cut into. |
| [`definition.rs`](../src/typeset/reading/page/definition.rs) | Definition lists in reading mode's page: a term in bold, and its definitions indented as a list's items are. |
| [`details.rs`](../src/typeset/reading/page/details.rs) | `<details>` blocks and their summary in reading mode's page: the summary, and the blocks under it. |
| [`front_matter.rs`](../src/typeset/reading/page/front_matter.rs) | Front matter in reading mode's page: its keys and values as a grid, with the source in a code block when it is shown as source. |
| [`heading.rs`](../src/typeset/reading/page/heading.rs) | Headings in reading mode's page: their text in the heading's size and colour, with a rule below the first two levels. |
| [`html.rs`](../src/typeset/reading/page/html.rs) | Raw HTML in reading mode's page, which is shown as its source until there is an HTML backend. |
| [`list.rs`](../src/typeset/reading/page/list.rs) | Lists in reading mode's page: their items, markers and task boxes. |
| [`origins.rs`](../src/typeset/reading/page/origins.rs) | What of the document a page's texts and pictures show: the bookkeeping of the flow that the map in `places.rs` reads. |
| [`overlay.rs`](../src/typeset/reading/page/overlay.rs) | What is drawn over a reading-mode page without laying it out again: the marks of a search and what shows the selected link or block of code. |
| [`picture.rs`](../src/typeset/reading/page/picture.rs) | Pictures in reading mode's flow: images, diagrams and formulas, placed at the left or centred, and what a picture that is not ready shows instead. |
| [`quote.rs`](../src/typeset/reading/page/quote.rs) | Block quotes and GitHub alerts in reading mode's page: the blocks of a quote indented past a bar, and an alert with its title in the kind's colour. |
| [`reach.rs`](../src/typeset/reading/page/reach.rs) | How far right a reading-mode page draws, part by part (30 rows each). |
| [`table.rs`](../src/typeset/reading/page/table.rs) | Tables in reading mode's flow: how their columns share the room, and how their cells, nested grids and the rows of a table are laid out. |

### `src/typeset/size/`

| File | What it does |
|---|---|
| [`pack.rs`](../src/typeset/size/pack.rs) | The packing of text at a fraction into groups of at most seven cells, chosen for the smallest and most even gaps between words. |

### [`src/typeset/theme/`](../src/typeset/theme/mod.rs)

Colours and sizes the renderer uses, and the theme file that changes them.

| File | What it does |
|---|---|
| [`file.rs`](../src/typeset/theme/file.rs) | The theme file: TOML that changes the defaults. Tests: `tests.rs`. |
| [`look.rs`](../src/typeset/theme/look.rs) | The one look: what the theme and the terminal's capabilities decide about how a document looks, resolved once, for both layouts to read. |
| [`paper.rs`](../src/typeset/theme/paper.rs) | The paper themes: the document as a page of fixed greys. |

## The terminal layer

### [`src/present/`](../src/present/mod.rs)

The terminal layer: the bytes kiri sends to a terminal and the decoding of what the terminal sends back. Tests: `seen.rs`.

| File | What it does |
|---|---|
| [`adapter.rs`](../src/present/adapter.rs) | The contract between the encoder and a terminal's way of showing images: the sending facts and the two parts every adapter and every held adapter implements. Tests: `tests.rs`. |
| [`answers.rs`](../src/present/answers.rs) | The terminal's answers to the probe's queries, read without I/O. Tests: `props.rs`. |
| [`cache.rs`](../src/present/cache.rs) | `Lru`, a least-recently-used cache with a budget in bytes, for the slices kiri has encoded and the pictures it prepared them from. |
| [`cell_query.rs`](../src/present/cell_query.rs) | Asking the terminal for the size of its cells: the query bytes and the reading of the answer. |
| [`cells.rs`](../src/present/cells.rs) | Hyperlinks over a run of cells, written in one place, and the cells themselves: their colours, and the grid of characters a picture is cut into. |
| [`chosen.rs`](../src/present/chosen.rs) | The adapter of the terminal kiri draws on, chosen once by its graphics. Tests: `tests.rs`. |
| [`clipboard.rs`](../src/present/clipboard.rs) | Copying text to the terminal's clipboard with OSC 52: it builds the bytes and writes them to an `impl Write`. |
| [`encoder.rs`](../src/present/encoder.rs) | Scales the images a layout shows and sends them through the adapter contract, keeping what the terminal holds of them in the ledger. Tests: `tests.rs`. |
| [`keys.rs`](../src/present/keys.rs) | Keys read from the terminal, and the `Decoder` that turns the bytes the terminal sends into `Key` values. Tests: `props.rs`, `tests.rs`. |
| [`ledger.rs`](../src/present/ledger.rs) | What the terminal holds of the images kiri sent it, kept from what kiri sends and from the terminal's answers. Tests: `tests.rs`. |
| [`output.rs`](../src/present/output.rs) | Styled lines to bytes: SGR attributes, OSC 8 hyperlinks, cursor movement, scaled text and images. Tests: `tests.rs`. |
| [`presenter.rs`](../src/present/presenter.rs) | Writes a `Scene` to an `impl Write` through the `Writer` as one synchronized update: the lines row by row, then the bars in the order of the scene. Tests: `area_tests.rs`, `pieces_tests.rs`, `pieces_tests/`, `placed_tests.rs`, `sixel_tests.rs`, `tests.rs`. |
| [`profile.rs`](../src/present/profile.rs) | The profile of a run: what the terminal answered and what carries it, put together in one place, as the pair that layout and the encoder are given. Tests: `tests.rs`. |
| [`question.rs`](../src/present/question.rs) | When a question to the terminal behind tmux is asked, and asked again: its answer may never come, and it may have to wait until it can be asked. |
| [`render.rs`](../src/present/render.rs) | The entry points that lay a document out and write it, one for each kind of thing shown. |
| [`scene.rs`](../src/present/scene.rs) | What a frame of the pager shows, as data: a `Scene` made of surfaces, bottom first, and `flatten`, which lays the lines of a scene on the rows of the window. |
| [`sgr.rs`](../src/present/sgr.rs) | The SGR code of a colour and the 256-colour palette it is written in, for text and for block pictures alike. Tests: `tests.rs`. |
| [`tmux.rs`](../src/present/tmux.rs) | Running inside tmux: graphics sequences reach the terminal only wrapped in tmux's passthrough, `ESC P tmux ; … ESC \` with every ESC inside doubled. Tests: `tests.rs`. |

### [`src/present/blocks/`](../src/present/blocks/mod.rs)

Block characters as an image: a picture cut into cells, each drawn with a character of a set and two colours, pure and with no terminal in it. Tests: `tests.rs`, `tests_tables.rs`.

| File | What it does |
|---|---|
| [`adapter.rs`](../src/present/blocks/adapter.rs) | Block characters behind the adapter contract, in the Inline model: a row of a picture is its cells' characters in their colours. Tests: `tests.rs`. |
| [`colour.rs`](../src/present/blocks/colour.rs) | Colours of the block encoder: sRGB bytes, their linear light and Oklab, the palettes, and the colour a cell is written with. |
| [`encode.rs`](../src/present/blocks/encode.rs) | The encoders of a picture into cells: true colour, and its cells mapped to 256 colours, grey, black and white or the 16 colours. |
| [`prepare.rs`](../src/present/blocks/prepare.rs) | A picture made ready for the block adapter, and the preparing part of blocks. Tests: `tests.rs`. |
| [`quant.rs`](../src/present/blocks/quant.rs) | The 16-colour encoder: each character and pair of palette colours is judged by its pixels and by the colour the cell shows from a distance. |
| [`symbols.rs`](../src/present/blocks/symbols.rs) | Block characters as coverage masks: each character draws the pixels of an 8 x 16 cell that its mask marks, grouped by the sets a caller may allow. |
| [`tone.rs`](../src/present/blocks/tone.rs) | The tone step of the 16-colour preset: the picture's light end lifted and its faint colours made stronger, before the palette sees it. |

### `src/present/encoder/`

| File | What it does |
|---|---|
| [`boxes.rs`](../src/present/encoder/boxes.rs) | The boxes over a page of a PDF, of the matches of a search and of the selected link: an inset for each band of the page's rows that has some. Tests: `tests.rs`. |
| [`frames.rs`](../src/present/encoder/frames.rs) | The frames of an animation that an encoder sends, for an animated image and for a picture that plays in a part of a page of reading mode. |
| [`held.rs`](../src/present/encoder/held.rs) | The encoder's side of a terminal that holds its images: what is deleted when no longer shown, sent again when lost, and answered. |
| [`inline.rs`](../src/present/encoder/inline.rs) | The encoder's side of an Inline adapter: the identity of the image a row shows, and the pixels the adapter asks for to draw the row itself. Tests: `tests.rs`. |
| [`pages.rs`](../src/present/encoder/pages.rs) | The pages of reading mode as the encoder sends them: a part of a page as an image, the overlay drawn over it and the bands of a picture that is loading. |
| [`scaled.rs`](../src/present/encoder/scaled.rs) | An image scaled to the cells it covers, as the encoder sends it: its id, its pixels, and for an animation the frames and how long each stays. |
| [`stills.rs`](../src/present/encoder/stills.rs) | The stills prepared off the loop, as the encoder lists, takes and lets go of them: a draw sends a placement's still as it was prepared. Tests: `tests.rs`. |

### [`src/present/kitty/`](../src/present/kitty/mod.rs)

kitty's escape sequences: the graphics protocol, the text sizing protocol, and the queries that show whether a terminal supports them.

| File | What it does |
|---|---|
| [`adapter.rs`](../src/present/kitty/adapter.rs) | kitty's graphics protocol behind the adapter contract, in the Held model. Tests: `tests.rs`. |
| [`graphics.rs`](../src/present/kitty/graphics.rs) | kitty's graphics protocol: sending images and showing them with Unicode placeholders, or placed one row at a time. Tests: `tests.rs`. |
| [`placed.rs`](../src/present/kitty/placed.rs) | kitty's graphics protocol behind the adapter contract without Unicode placeholders: each row of an image is placed over blank cells. Tests: `tests.rs`. |
| [`query.rs`](../src/present/kitty/query.rs) | Queries that show whether a terminal supports kitty's protocols, and how to read the answers. |
| [`still.rs`](../src/present/kitty/still.rs) | What kitty's adapters make of a still ahead of its sending: its payload, compressed, and whether it is opaque. |
| [`text.rs`](../src/present/kitty/text.rs) | kitty's text sizing protocol (OSC 66). |

### `src/present/presenter/`

| File | What it does |
|---|---|
| [`placed.rs`](../src/present/presenter/placed.rs) | The pieces of pictures kept back from a frame's cells, placed where the carrier takes them. |

### [`src/present/sixel/`](../src/present/sixel/mod.rs)

Sixel: the bytes of a picture for terminals that draw pixels written at the cursor, pure: pixels in, `DCS ... ST` sequences out, no system calls. Tests: `tests.rs`.

| File | What it does |
|---|---|
| [`adapter.rs`](../src/present/sixel/adapter.rs) | Sixel behind the adapter contract, in the Inline model: each row of an image is a sixel one cell high over blank cells, written each time it is drawn. Tests: `tests.rs`. |
| [`encode.rs`](../src/present/sixel/encode.rs) | The sixel encoder: a picture made ready once and cut into slices of one cell's height, each written as one sixel sequence. |
| [`palette.rs`](../src/present/sixel/palette.rs) | Colours for the sixel encoder: flattening a picture onto a colour, counting colours and reducing them to a palette. |
| [`prepare.rs`](../src/present/sixel/prepare.rs) | Slicing the rows of a frame ahead, off the loop: sixel's side of the contract's preparing part (`crate::present::adapter::Prepare`). |
| [`row.rs`](../src/present/sixel/row.rs) | The row writer: the bytes that put a sixel in the cells of a text row. |

## The state engine

### [`src/session/`](../src/session/mod.rs)

The state engine: the pager's state, its decisions, and the components and panels that it is made of. Tests: `unlaid.rs`.

| File | What it does |
|---|---|
| [`animation.rs`](../src/session/animation.rs) | When which frame of an animated image shows: the state of each animation of the document, as the pager decides it, on the clock it is given. Tests: `tests.rs`. |
| [`areas.rs`](../src/session/areas.rs) | The map of the window's areas: the one place that drawing and the mouse both ask which part of the window is what, and the order a key goes in. Tests: `tests.rs`. |
| [`arrivals.rs`](../src/session/arrivals.rs) | Documents that come for files of the stream while the pager shows it, as the pages of a PDF that had not opened when the pager did: when they are taken in. Tests: `tests.rs`. |
| [`bands.rs`](../src/session/bands.rs) | Reading mode's bands in the pager: the code blocks and tables that scroll sideways. Tests: `tests.rs`. |
| [`changes.rs`](../src/session/changes.rs) | Where a reload changed the document, as ranges of the new version, and which of the changes auto-follow moves the view to. |
| [`commands.rs`](../src/session/commands.rs) | The pager's commands as data: each has its topic, its keys, its text in the help panel and the action it sends. |
| [`contents_bar.rs`](../src/session/contents_bar.rs) | The contents bar's side of the state: its keys, what its entries do, the place that its selection previews and goes back to, and its scrolling and dragging. |
| [`copy_code.rs`](../src/session/copy_code.rs) | Copying with `c`, Enter and a click. |
| [`deck.rs`](../src/session/deck.rs) | The deck of cards over the document: which is on top, where a key and the pointer go, what Escape closes and what the status line shows. Tests: `tests.rs`. |
| [`document.rs`](../src/session/document.rs) | The state of one document, which each view has of its own: its edition, its search, the selected stop, its bands, its warnings and its animations. |
| [`edit.rs`](../src/session/edit.rs) | What `E` opens: the line of the place at the top of the view, in the file that the status line names, as `:12` takes a line. |
| [`edition.rs`](../src/session/edition.rs) | The documents shown, as a version of them: the versions of their files and what is worked out of the documents once for each version. |
| [`eviction.rs`](../src/session/eviction.rs) | Which decoded pictures and their scaled copies the pager lets go of when it holds more than its budget of them, and which pictures it reads again. Tests: `tests.rs`. |
| [`fade.rs`](../src/session/fade.rs) | A style that fades into another over a moment. |
| [`far_pages.rs`](../src/session/far_pages.rs) | Which pages of a PDF are laid out as their rows, and when the view comes near a page that is not. Tests: `props.rs`. |
| [`files.rs`](../src/session/files.rs) | The files the pager shows as one stream: where each starts, which one a line is in, where `:n` and `:p` go, and the lines of each file's header. |
| [`follow.rs`](../src/session/follow.rs) | What Enter on a link does, worked out from the link and the paths of the files shown: no file system is asked. |
| [`frame.rs`](../src/session/frame.rs) | What the screen shows of one layout of the document: its lines, the view of them, the status line and the panels, as a frame to draw. |
| [`go_to.rs`](../src/session/go_to.rs) | Going to a number typed after a colon: page 12 of a PDF, or line 12 of a file. |
| [`history.rs`](../src/session/history.rs) | The places to go back to, as in a browser: where the reader was before they jumped, by a link or a typed number, so that Backspace brings them back. |
| [`layers.rs`](../src/session/layers.rs) | The highlights over the document as one list of ranges. |
| [`links.rs`](../src/session/links.rs) | What Tab stops at: the links of the document, the pictures that play and the blocks of code, as ranges of its text in the order of the document. Tests: `tests.rs`. |
| [`loading.rs`](../src/session/loading.rs) | What stands in for the images of a reloaded document, or for the pages of a PDF at a new width, while they load in the background. |
| [`look.rs`](../src/session/look.rs) | How one version of a document is distinguished from another without reading it: its `Look`, and `Change`, how a new look differs from the one read. |
| [`outline.rs`](../src/session/outline.rs) | The outline of a PDF as the pager reads on in it: which slice is wanted next, and what one that came does to the contents. Tests: `tests.rs`. |
| [`page_texts.rs`](../src/session/page_texts.rs) | Reading on in the texts of the pages of PDFs while a search looks in them. Tests: `tests.rs`. |
| [`pages.rs`](../src/session/pages.rs) | The pages of a PDF in the pager: the page turns, the number of the page in view and `v`'s zoom to a page. Tests: `tests.rs`. |
| [`plan.rs`](../src/session/plan.rs) | The startup plan: the decisions a run makes before it shows anything, such as whether a document is paged, and when its images load. Tests: `tests.rs`. |
| [`polls.rs`](../src/session/polls.rs) | What the looks at the session's watches have seen, so that a file caught half written is not read. |
| [`prompt.rs`](../src/session/prompt.rs) | The search prompt and the number after a colon: the term as the reader types it on the status line. |
| [`reader_place.rs`](../src/session/reader_place.rs) | The reader's place in a document: where the reader is, kept from one layout to the next for as long as they do not move. |
| [`replaced.rs`](../src/session/replaced.rs) | Files of a stream that get other documents while the reader looks at it, as a PDF that opened late gets its pages in the place of the note that stood for it. Tests: `tests.rs`. |
| [`rest.rs`](../src/session/rest.rs) | When the reader has rested, and what the terminal is then asked about. |
| [`reveal.rs`](../src/session/reveal.rs) | Bringing a range of the document into view: the lines that show it, the band it is in, and why it is not shown when it is not. |
| [`search.rs`](../src/session/search.rs) | Where a search term is in the document, and where that is shown. Tests: `tests.rs`. |
| [`settings.rs`](../src/session/settings.rs) | The types of the settings that decide how the pager works. |
| [`settings_change.rs`](../src/session/settings_change.rs) | What the pager does with the settings that a changed configuration file chooses otherwise than those in effect, by what a change of each needs. |
| [`sidebar.rs`](../src/session/sidebar.rs) | The contents bar at the left of the window: whether it is shown, how wide it is, which of its entries are folded, and what it draws. Tests: `tests.rs`, `tests_coloured.rs`, `tests_files.rs`, `tests_folds.rs`, `tests_scrollbar.rs`, `tests_unread.rs`. |
| [`sources.rs`](../src/session/sources.rs) | The session: what the state engine knows of what the reader is looking at. Tests: `tests.rs`. |
| [`state.rs`](../src/session/state.rs) | What the reader does in the pager besides scrolling, which stays when the window changes size: the state, and its answers to keys and to the passing of time. |
| [`status.rs`](../src/session/status.rs) | The status line at the bottom of the pager. Tests: `tests.rs`. |
| [`step.rs`](../src/session/step.rs) | The pager's step: one message in, the effects it asks for out. Tests: `harness.rs`, `tests.rs`. |
| [`view.rs`](../src/session/view.rs) | Which lines of a document fill the window, how scrolling moves them, and the rows at its top that a sticky file header covers. Tests: `tests.rs`. |
| [`warnings.rs`](../src/session/warnings.rs) | The warning line: one line just above the status line that shows the first of the document's warnings, right-aligned. |

### [`src/session/panels/`](../src/session/panels/mod.rs)

A panel as a document: its look, its frame and its scroll.

| File | What it does |
|---|---|
| [`help.rs`](../src/session/panels/help.rs) | The help as rows of keys and what they do, made from the command table by topic. |
| [`scrollbar.rs`](../src/session/panels/scrollbar.rs) | One scroll bar's arithmetic and the sorting of its half rows, which the help's bar and the contents bar both use, each with its own glyphs and colours. |

### `src/session/search/`

| File | What it does |
|---|---|
| [`moves.rs`](../src/session/search/moves.rs) | Going from match to match: the first one of a search, `n` and `N`, over the matches of the text and of the pages of PDFs in one order. |
| [`pages.rs`](../src/session/search/pages.rs) | The matches of a search on the pages of PDFs, kept by page. Tests: `tests.rs`. |

### `src/session/sidebar/`

| File | What it does |
|---|---|
| [`colors.rs`](../src/session/sidebar/colors.rs) | The colours of the contents bar, taken from the theme's `[contents]` table or derived from the rest of the theme. Tests: `tests.rs`. |

### `src/session/status/`

| File | What it does |
|---|---|
| [`content.rs`](../src/session/status/content.rs) | What the document's status line is made from: its name, place, position, search and tags, without any styles. |
| [`line.rs`](../src/session/status/line.rs) | The layout of the status line: what fits a window of a given width, which pieces give way first as it narrows, and the drawing of the pill. |
| [`look.rs`](../src/session/status/look.rs) | How the status line looks: the styles it is drawn with under a theme on a terminal. |
| [`path.rs`](../src/session/status/path.rs) | The path of the views on the status line: the names of the views on the deck, `start.md › other.md › third.md`, with the last one in bold. |

## The platform

| File | What it does |
|---|---|
| [`child.rs`](../src/child.rs) | Programs kiri starts and watches: waiting for one, stopping it, what it prints, and the directories it works in. Tests: `tests.rs`. |
| [`cli.rs`](../src/cli.rs) | The command line: the clap definition of kiri's options, and what each of them asks for, as `Options`, with the flag it comes from. |
| [`doctor.rs`](../src/doctor.rs) | `kiri --doctor`: a report, in Markdown, of what kiri found out about the terminal and which settings it uses. |
| [`heap.rs`](../src/heap.rs) | The heap limit of a kiri process: its global allocator, which counts the live heap and refuses an allocation that would pass a limit. Tests: `tests.rs`. |
| [`lib.rs`](../src/lib.rs) | kiri renders Markdown documents for the terminal. Tests: `testing.rs`. |
| [`list.rs`](../src/list.rs) | The lists that the `--list-` options show: the values a setting or a format takes, from the data kiri itself uses. |
| [`main.rs`](../src/main.rs) | The kiri binary: the platform's entry point. |
| [`panics.rs`](../src/panics.rs) | Panics that kiri catches on purpose, kept apart from the others. |
| [`reports.rs`](../src/reports.rs) | The reports that kiri writes itself instead of reading them from a file: `--doctor` and the `--list-` lists. |

### [`src/config/`](../src/config/mod.rs)

Settings from the command line, the environment and the configuration file, read at start-up and again when the file changes while the pager is open. Tests: `tests.rs`.

| File | What it does |
|---|---|
| [`environment.rs`](../src/config/environment.rs) | The process's environment: the variables kiri reads, from one table, and the directories that `HOME` and the XDG variables give. |
| [`file.rs`](../src/config/file.rs) | The configuration file: where it is, what it may set, and reading it. |
| [`owners.rs`](../src/config/owners.rs) | What each owner's settings are, built from the resolved settings. |
| [`registry.rs`](../src/config/registry.rs) | The registry of settings, each declared once below with its configuration-file key, what a change needs and its medium. |
| [`resolve.rs`](../src/config/resolve.rs) | Resolving: the setting that the flags, the environment, the file and the default choose between them. |
| [`types.rs`](../src/config/types.rs) | The setting types: where a value comes from, the names its values have, and the types of the settings that are not the pager's. |

### [`src/diagrams/`](../src/diagrams/mod.rs)

Diagrams written as code, such as Mermaid, drawn as images.

| File | What it does |
|---|---|
| [`external.rs`](../src/diagrams/external.rs) | Diagrams drawn by a program outside kiri, such as mermaid-cli's `mmdc`. Tests: `tests.rs`. |
| [`find.rs`](../src/diagrams/find.rs) | Finding the program that draws a language's diagrams, when the configuration file names none. |

### [`src/frontend/`](../src/frontend/mod.rs)

The frontends: what shows the files that kiri is given, in the pager or printed. Tests: `sim/`, `tests/`.

| File | What it does |
|---|---|
| [`adjusted.rs`](../src/frontend/adjusted.rs) | The settings that the route adjusts for its files, which are not what the files are shown with: `paging`, `diagrams` and `reading`. |
| [`given.rs`](../src/frontend/given.rs) | A file among several, ready to show: what it is shown as (`Shown`), the messages after it (`Drawn`), and the loading of the images of the documents among them. |
| [`loads.rs`](../src/frontend/loads.rs) | The frontends' loading of a document's images and diagrams, and the reloading of its file for the pager. Tests: `tests.rs`. |
| [`open.rs`](../src/frontend/open.rs) | Opening a file at a path, the README of a directory or standard input. |
| [`pager.rs`](../src/frontend/pager.rs) | Showing the files in the pager as one stream: `page_files` runs the stages in order. |
| [`pdf.rs`](../src/frontend/pdf.rs) | A PDF shown in the pager: the open of its worker, the document of its pages and the handle that draws them. |
| [`print.rs`](../src/frontend/print.rs) | Printing the files, for output that is not a terminal's pager. |
| [`resolve.rs`](../src/frontend/resolve.rs) | How the frontends resolve the settings: through the platform, which reads the configuration file and the theme, at the start and again when the file changes. |
| [`route.rs`](../src/frontend/route.rs) | The route: how the files that kiri is given are shown. |

### `src/frontend/pager/`

| File | What it does |
|---|---|
| [`fallback.rs`](../src/frontend/pager/fallback.rs) | Printing the files after all, where the pager does not open. |
| [`gather.rs`](../src/frontend/pager/gather.rs) | Gathering the files given into the stream of the pager and of printing after all (`print_files` does not use it): their documents, messages and pictures. |

### `src/frontend/pdf/`

| File | What it does |
|---|---|
| [`late.rs`](../src/frontend/pdf/late.rs) | The PDFs of a run in the pager: the workers of those that have opened, and the opens that the pager does not wait for. |
| [`opens.rs`](../src/frontend/pdf/opens.rs) | The opens of a run's PDFs: a handle for each, with a seat in the run's pool of workers, asked side by side and waited for together. |
| [`slices.rs`](../src/frontend/pdf/slices.rs) | What the pager reads of a PDF a slice at a time while it is shown. |

### [`src/images/`](../src/images/mod.rs)

The images a document refers to, and what is loaded of them.

| File | What it does |
|---|---|
| [`pipeline.rs`](../src/images/pipeline.rs) | The jobs that load the images of a run's documents, and the bringing of the images up to date for a reload. Tests: `tests.rs`. |
| [`stamps.rs`](../src/images/stamps.rs) | How the files behind a document's images looked when they were loaded, so that a reload loads again an image whose file has changed. |

### `src/list/`

| File | What it does |
|---|---|
| [`code_themes.rs`](../src/list/code_themes.rs) | `kiri --list-code-themes`: the code block themes that the theme file may name. |
| [`emoji.rs`](../src/list/emoji.rs) | `kiri --list-emojis`: the emoji shortcodes kiri shows as emoji, from the same data the parser uses, so the list matches what this build renders. |
| [`formats.rs`](../src/list/formats.rs) | `kiri --list-formats`: the values of `--format`. |
| [`languages.rs`](../src/list/languages.rs) | `kiri --list-languages`: the languages of code blocks, with the names a fence can give each and the file extensions of each. |

### [`src/load/`](../src/load/mod.rs)

Loading: the platform's work of reading files and running the programs that draw, for the engines to draw from the data it gives them. Tests: `testing.rs`, `tests.rs`.

| File | What it does |
|---|---|
| [`builds.rs`](../src/load/builds.rs) | The builds of the frames of animated pictures: a build is a job for each place the picture is shown, and comes as one result or a piece at a time. |
| [`editor.rs`](../src/load/editor.rs) | Starting the reader's editor: the table of editors and how each one is told a line, and the run of the editor's command. |
| [`fonts.rs`](../src/load/fonts.rs) | The system's fonts: the one place that scans them. |
| [`jobs.rs`](../src/load/jobs.rs) | The kinds of work the loads do: what is fetched, what is computed from it, and how an image is loaded from a job. |
| [`lane.rs`](../src/load/lane.rs) | The CPU lane: the work that takes the processor and waits for no file or program, such as the frames of an animated picture and the stills prepared ahead. Tests: `tests.rs`. |
| [`loads.rs`](../src/load/loads.rs) | The loads in the background: the document shows at once, and each image comes as it is ready. Tests: `tests.rs`. |
| [`order.rs`](../src/load/order.rs) | The order of the images that the loads prefer, and taking the next of what waits by it: the loads' queue and the CPU lane both wait in it. |
| [`renderers.rs`](../src/load/renderers.rs) | The renderers a run draws with, and the threads that draw several diagrams at once. |
| [`runner.rs`](../src/load/runner.rs) | The runner of the loads: where the jobs that `Loads::reconcile` starts run. |
| [`stills.rs`](../src/load/stills.rs) | The stills prepared off the loop: a raster picture near the view laid on its canvas, given its id and made ready to send on the CPU lane. Tests: `tests.rs`. |
| [`theme.rs`](../src/load/theme.rs) | Reading a theme file: the file's text is read here, and turned into a theme by `typeset::theme::parse`, which does no I/O. |
| [`threads.rs`](../src/load/threads.rs) | Starting the threads that the loads' queue and the CPU lane work on, with the stack of the main thread. |
| [`url.rs`](../src/load/url.rs) | Loading the image at a URL: the local file a path or a `file:` URL names, opened and read up to a size limit, and a `data:` URL decoded. |
| [`watch.rs`](../src/load/watch.rs) | What the pager asks of the file behind a document: to read it again, to look at it, and when to look. |
| [`worker.rs`](../src/load/worker.rs) | kiri's worker: kiri started again as a child, `kiri --worker`, to do work on a file that cannot be bounded before it is done. Tests: `tests.rs`. |

### `src/load/lane/`

| File | What it does |
|---|---|
| [`consumer.rs`](../src/load/lane/consumer.rs) | A second consumer of the lane's queue: one thread that lives as long as its owner and waits while the queue is empty, where a thread of the lane ends. |

### `src/load/worker/`

| File | What it does |
|---|---|
| [`client.rs`](../src/load/worker/client.rs) | The pager's side of the conversation with kiri's worker: a request written and its answer read, within a time limit. Tests: `tests.rs`. |
| [`failure.rs`](../src/load/worker/failure.rs) | Why a request to kiri's worker came to nothing, as the pager shows it: one function turns how the worker ended or what it answered into a reason. Tests: `tests.rs`. |
| [`handle.rs`](../src/load/worker/handle.rs) | The pager's handle of the worker of one document: its queue of requests, asked one at a time, and a new worker when one ends, up to a limit. Tests: `tests.rs`. |
| [`limits.rs`](../src/load/worker/limits.rs) | The limits kiri's worker sets on itself: no core file, a CPU time limit armed again before each request, and the heap limit of `src/heap.rs`. Tests: `tests.rs`. |
| [`pdf.rs`](../src/load/worker/pdf.rs) | The worker's work on a PDF: the document opened, its pages drawn, with their links, and their texts read. Tests: `tests.rs`. |
| [`pool.rs`](../src/load/worker/pool.rs) | The pool of a run's workers: the places, of which each worker that lives holds one, the idle workers, and the requests that wait for one. Tests: `tests.rs`. |
| [`protocol.rs`](../src/load/worker/protocol.rs) | The worker's protocol: the requests the pager writes to the worker and the answers it writes back, written and read on both sides. Tests: `tests.rs`. |
| [`running.rs`](../src/load/worker/running.rs) | A worker that lives, with the pages it opened and what it has drawn since. |
| [`serve.rs`](../src/load/worker/serve.rs) | The worker's loop: one request at a time read, done by the work and answered, until the input ends or a request breaks the protocol. Tests: `tests.rs`. |
| [`share.rs`](../src/load/worker/share.rs) | A share of the handle of a document's worker, which the jobs of its pages hold: the last share dropped ends the handle on a thread of its own. |
| [`spawn.rs`](../src/load/worker/spawn.rs) | Starting kiri's worker: kiri itself, `kiri --worker` with the protocol and the limits as arguments. |
| [`workers.rs`](../src/load/worker/workers.rs) | The workers of a run's PDFs, found by the number of the document each draws. |

### `src/load/worker/handle/`

| File | What it does |
|---|---|
| [`text.rs`](../src/load/worker/handle/text.rs) | The texts of pages that a handle asks its worker for: behind all else, a slice of pages at a time, and what a page that ends its worker costs. |

### [`src/pager/`](../src/pager/mod.rs)

The interactive pager: the document on a screen of its own, scrolled with keys. Tests: `tests/`.

| File | What it does |
|---|---|
| [`animate.rs`](../src/pager/animate.rs) | The pager's side of animated images and of the pictures built off the loop: what the loop does with the animations the state engine decided on. |
| [`away.rs`](../src/pager/away.rs) | What the loop asks the terminal, and the images it lost, as when tmux hid the pane: the encoder's ledger is told, and the frame drawn again. |
| [`copies.rs`](../src/pager/copies.rs) | The pager's handle on reading mode's scaled copies: their weights for the budget, and the copies it lets go of. |
| [`extend.rs`](../src/pager/extend.rs) | How a layout goes on after it was made: near the view, in idle time, and to a place. |
| [`idle.rs`](../src/pager/idle.rs) | The idle work of a layout: what the loop does while no key waits. |
| [`layouts.rs`](../src/pager/layouts.rs) | What the loop keeps by the sheet of the deck: the layouts, and for each view what it shows and where its view was. |
| [`lend.rs`](../src/pager/lend.rs) | Giving the terminal away and taking it back: what the pager does when a layout ends with `Effect::Lend`. |
| [`options.rs`](../src/pager/options.rs) | What the pager is told besides the document: its options, and the types of what it asks the frontend for, such as the jobs of the images. |
| [`ready.rs`](../src/pager/ready.rs) | Making a layout ready to show, and what the effects that end it do before the next one. |
| [`reread.rs`](../src/pager/reread.rs) | Reading the document again: what the pager does when a layout ends with `Effect::Reload`. |
| [`terminal.rs`](../src/pager/terminal.rs) | What the pager needs of the terminal it shows a document on, and the screen's side of it. |
| [`watching.rs`](../src/pager/watching.rs) | The pager's side of what the session watches: the loop looks at the watched files and passes the step what it found. |

### `src/pager/layouts/`

| File | What it does |
|---|---|
| [`again.rs`](../src/pager/layouts/again.rs) | A stream's layout kept to have files of it laid out again in place. Tests: `tests.rs`. |
| [`replace.rs`](../src/pager/layouts/replace.rs) | Files of the stream that get other documents between two rounds: what the loop shows, their versions and the layout kept are brought to them. Tests: `tests.rs`. |

### [`src/term/`](../src/term/mod.rs)

The terminal itself: finding out what it can do, its window and the pager's screen. Tests: `pty.rs`, `testing.rs`.

| File | What it does |
|---|---|
| [`check.rs`](../src/term/check.rs) | Asking kitty, behind tmux, whether it holds the images kiri sent: tmux drops output for a client that cannot keep up, and the images in it with it. Tests: `props.rs`. |
| [`detect.rs`](../src/term/detect.rs) | What the output terminal can do: from the mode, the environment, the window and the probe. Tests: `tests.rs`. |
| [`interrupt.rs`](../src/term/interrupt.rs) | Signals that would end kiri while programs outside kiri draw diagrams: Ctrl-C (SIGINT), Ctrl-\ (SIGQUIT), SIGTERM and SIGHUP. |
| [`keys.rs`](../src/term/keys.rs) | The keys read while kiri waits for a document's images before the pager opens: Space or Enter opens it at once. |
| [`printable.rs`](../src/term/printable.rs) | Control characters of a document replaced, so that text printed on standard error cannot act on the terminal: done before a warning is written. |
| [`probe.rs`](../src/term/probe.rs) | Sending escape-sequence queries to the terminal and reading its answers. Tests: `tests.rs`. |
| [`progress.rs`](../src/term/progress.rs) | The line that shows how far loading a document's images has got, such as `kiri: loading images 2/5…`. |
| [`screen.rs`](../src/term/screen.rs) | The pager's screen: the alternate screen, and raw mode for keys. Tests: `tests.rs`. |
| [`stop.rs`](../src/term/stop.rs) | Stopping kiri as Ctrl+Z stops a program, and learning whether it stopped. |
| [`tmux.rs`](../src/term/tmux.rs) | Running `tmux` and reading what it reports about the pane kiri runs in, its place on the screen among it: the platform side of running inside tmux. Tests: `tests.rs`. |
| [`window.rs`](../src/term/window.rs) | The size of a terminal window. |
