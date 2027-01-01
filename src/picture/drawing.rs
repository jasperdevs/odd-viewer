//! Drawings made of lines, such as SVG. All cores draw at once, each one a band of its own.

use super::Pixels;
use rayon::prelude::*;
use resvg::tiny_skia::{self, BYTES_PER_PIXEL, FillRule, Paint, PixmapMut, Transform};
use resvg::usvg::{self, Group, Node};

/// It is drawn again when you come closer.
pub struct Drawing {
    pub tree: usvg::Tree,
}

/// One thing to draw, where its group puts it, and between which lines it lies.
struct Thing<'a> {
    node: &'a Node,
    to: Transform,
    top: f32,
    bottom: f32,
}

impl Drawing {
    /// The part that starts at x, y, in a scale, as `w` times `h` points.
    pub fn draw(&self, x: f32, y: f32, scale: f32, w: u32, h: u32) -> Option<Pixels> {
        let (w, h) = (w.max(1), h.max(1));
        let t = Transform::from_scale(scale, scale).post_translate(-x * scale, -y * scale);
        let mut data = tiny_skia::Pixmap::new(w, h)?.take();
        let band = (h as usize).div_ceil(rayon::current_num_threads() * 2).max(64);
        let swap = |c: &mut [u8]| c.chunks_exact_mut(4).for_each(|p| p.swap(0, 2));
        let things = if band < h as usize { self.things(t) } else { None };
        if let Some(things) = things {
            data.par_chunks_mut(w as usize * BYTES_PER_PIXEL * band).enumerate().for_each(|(i, c)| {
                let (top, high) = ((i * band) as f32, (c.len() / (w as usize * BYTES_PER_PIXEL)) as u32);
                let Some(mut to) = PixmapMut::from_bytes(c, w, high) else { return };
                for thing in &things {
                    if thing.bottom > top && thing.top < top + high as f32 {
                        thing.draw(top, &mut to);
                    }
                }
                swap(c);
            });
        } else {
            resvg::render(&self.tree, t, &mut PixmapMut::from_bytes(&mut data, w, h)?);
            data.par_chunks_mut(1 << 16).for_each(swap);
        }
        Some(Pixels { w, h, data })
    }

    /// Everything in its order. Nothing when a band can't be drawn without the others: an effect such as a shadow
    /// looks at what lies around it, and a photo or a pattern would be made anew for each band.
    fn things(&self, t: Transform) -> Option<Vec<Thing<'_>>> {
        let mut out = vec![];
        let plain = self.tree.filters().is_empty() && self.tree.patterns().is_empty() && !has_photo(self.tree.root());
        (plain && list(self.tree.root(), t, t, &mut out).is_some()).then_some(out)
    }
}

fn has_photo(g: &Group) -> bool {
    g.children().iter().any(|n| {
        let mut inside = false;
        n.subroots(|g| inside |= has_photo(g));
        inside
            || match n {
                Node::Image(_) => true,
                Node::Group(g) => has_photo(g),
                Node::Text(t) => has_photo(t.flattened()),
                Node::Path(_) => false,
            }
    })
}

fn list<'a>(g: &'a Group, to: Transform, all: Transform, out: &mut Vec<Thing<'a>>) -> Option<()> {
    for node in g.children() {
        let inner = match node {
            Node::Group(g) if !g.should_isolate() => Some(&**g),
            Node::Text(t) if !t.flattened().should_isolate() => Some(t.flattened()),
            _ => None,
        };
        if let Some(g) = inner {
            list(g, to.pre_concat(g.transform()), all, out)?;
            continue;
        }
        let (top, bottom, reach) = match node {
            Node::Path(p) => {
                if !p.is_visible() {
                    continue;
                }
                if !is_simple(p) {
                    node.abs_layer_bounding_box()?;
                }
                // A line is as thick as it is, and its corners can be longer. To know it better takes as long as drawing.
                let reach = p.stroke().map_or(0.0, |s| {
                    let size = to.sx.hypot(to.kx).hypot(to.sy.hypot(to.ky));
                    s.width().get() / 2.0 * s.miterlimit().get().max(1.5) * size
                });
                let b = p.abs_bounding_box()?;
                (b.top(), b.bottom(), reach)
            }
            _ => {
                // What has no size is not drawn.
                let Some(b) = node.abs_layer_bounding_box() else { continue };
                (b.top(), b.bottom(), 0.0)
            }
        };
        let (top, bottom) = (top * all.sy + all.ty, bottom * all.sy + all.ty);
        // Soft edges reach a little farther.
        let more = reach + 3.0 + top.abs().max(bottom.abs()) * 1e-5;
        out.push(Thing { node, to, top: top - more, bottom: bottom + more });
    }
    Some(())
}

/// Only colors, without gradients.
fn is_simple(p: &usvg::Path) -> bool {
    let plain = |p: &usvg::Paint| matches!(p, usvg::Paint::Color(_));
    p.fill().is_none_or(|f| plain(f.paint())) && p.stroke().is_none_or(|s| plain(s.paint()))
}

impl Thing<'_> {
    fn draw(&self, top: f32, to: &mut PixmapMut) {
        let t = self.to.post_translate(0.0, -top);
        match self.node {
            Node::Path(p) if is_simple(p) => simple(p, t, to),
            _ => {
                // It is moved to its own corner there, so it has to be moved back.
                let Some(b) = self.node.abs_layer_bounding_box() else { return };
                resvg::render_node(self.node, t.pre_translate(b.x(), b.y()), to);
            }
        }
    }
}

/// As resvg does it, but without moving it there and back.
fn simple(p: &usvg::Path, t: Transform, to: &mut PixmapMut) {
    let mut paint = Paint { anti_alias: p.rendering_mode().use_shape_antialiasing(), ..Default::default() };
    let mut fill = |to: &mut PixmapMut| {
        let Some(f) = p.fill() else { return };
        let usvg::Paint::Color(c) = f.paint() else { return };
        let b = p.data().bounds();
        if b.width() == 0.0 || b.height() == 0.0 {
            return;
        }
        let rule = match f.rule() {
            usvg::FillRule::NonZero => FillRule::Winding,
            usvg::FillRule::EvenOdd => FillRule::EvenOdd,
        };
        paint.set_color_rgba8(c.red, c.green, c.blue, f.opacity().to_u8());
        to.fill_path(p.data(), &paint, rule, t, None);
    };
    let first = p.paint_order() == usvg::PaintOrder::FillAndStroke;
    if first {
        fill(to);
    }
    if let Some(s) = p.stroke()
        && let usvg::Paint::Color(c) = s.paint()
    {
        let mut paint = Paint { anti_alias: p.rendering_mode().use_shape_antialiasing(), ..Default::default() };
        paint.set_color_rgba8(c.red, c.green, c.blue, s.opacity().to_u8());
        to.stroke_path(p.data(), &paint, &s.to_tiny_skia(), t, None);
    }
    if !first {
        fill(to);
    }
}
