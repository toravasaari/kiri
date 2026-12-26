//! Block quotes and GitHub alerts in reading mode's page: the blocks of a quote
//! indented past a bar, and an alert with its title in the kind's colour.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::rc::Rc;

use crate::typeset::model::Block;
use crate::typeset::reading::marking::MarkedLook;
use crate::typeset::reading::octicons;
use crate::typeset::reading::page::origins::exact;
use crate::typeset::reading::page::{Flow, Look, PictureAt, Shape};
use crate::typeset::reading::pixels::Pixels;
use crate::typeset::reading::text::{self, Run};
use crate::typeset::style::Origins;

impl Flow<'_> {
    /// Lays a block quote out at `x`: its blocks indented past a bar in the
    /// border colour, in the quote's colour.
    pub(super) fn quote(&mut self, blocks: &[Block], x: f32, width: f32, depth: usize) {
        let look = *self.look;
        let size = look.size;
        let top = self.y;
        let quoted = Look {
            text: look.quote,
            ..look
        };
        let indent = look.spacing.quote_indent * size;
        let mut inner = self.child(&quoted, top);
        inner.blocks(blocks, x + indent, width - indent, depth, false);
        self.take(&mut inner);
        self.y = inner.y;
        let bar = (look.spacing.quote_bar * size).round().max(1.0);
        self.rect(x, top, bar, self.y - top, look.border);
    }

    /// Lays an alert out: a tint over the room, a bar down its left edge,
    /// the title in the kind's colour after the kind's icon, and the blocks
    /// inside, in the room that is left.
    pub(super) fn alert(
        &mut self,
        block: &Block,
        number: Option<usize>,
        x: f32,
        width: f32,
        depth: usize,
    ) {
        let Block::Alert {
            kind,
            title,
            blocks,
        } = block
        else {
            return;
        };
        let kind = *kind;
        let look = *self.look;
        let size = look.size;
        let alert = look.alert(kind);
        let bar = (look.spacing.quote_bar * size).round().max(1.0);
        let pad = look.spacing.alert_padding * size;
        let top = self.y;
        let (inner_x, inner_width) = (x + bar + size, width - bar - 2.0 * size);
        // Inline code in it has a chip of its own, if it has one at all.
        let inside = Look {
            chip: look.chip.and(alert.chip),
            hidden: MarkedLook {
                behind: alert.tint.or(look.hidden.behind),
                ..look.hidden
            },
            ..look
        };
        let mut inner = self.child(&inside, top + pad);
        // The icon is a font size wide and tall, before the title.
        let icon_size = size.round();
        let icon_room = icon_size + look.spacing.icon_gap * size;
        let style = text::Look {
            size,
            line_height: look.spacing.line_height,
            weight: look.spacing.bold,
            color: alert.color,
            ..text::Look::PLAIN
        };
        // The title the author wrote is the document's; the name of the kind
        // is the layout's.
        let written = title.as_deref().zip(number);
        let name = title.as_deref().unwrap_or(kind.name());
        let name = Run {
            from: written.map_or_else(Origins::default, |(title, number)| {
                exact(number as u32, title.len())
            }),
            ..Run::new(name)
        };
        let name = inside.marked_text(vec![name], style.color);
        let title = text::lay_out(self.fonts, &name, &style, inner_width - icon_room);
        let line = title.lines().first().map_or(0.0, |line| line.height);
        let pixels = Rc::new(Pixels::new(octicons::icon(
            kind,
            icon_size as u32,
            alert.color,
        )));
        let mut hasher = DefaultHasher::new();
        (kind as u8, alert.color, icon_size as u32).hash(&mut hasher);
        let id = hasher.finish();
        let y = inner.y + ((line - icon_size) / 2.0).max(0.0);
        inner.ids.push(PictureAt::of(y..y + icon_size, id));
        inner.push(
            y..y + icon_size,
            Shape::Picture {
                x: inner_x,
                y,
                pixels,
            },
        );
        // The child flow starts with its cursor off, so the dispatch's call
        // does not reach it.
        inner.text_is(written.map(|(_, number)| number));
        inner.y += inner.text(title, inner_x + icon_room);
        inner.y += look.spacing.alert_title_gap * size;
        inner.blocks(blocks, inner_x, inner_width, depth, false);
        let bottom = inner.y + pad;
        if let Some(tint) = alert.tint {
            self.rect(x, top, width, bottom - top, tint);
        }
        self.rect(x, top, bar, bottom - top, alert.bar);
        self.take(&mut inner);
        self.y = bottom;
    }
}
