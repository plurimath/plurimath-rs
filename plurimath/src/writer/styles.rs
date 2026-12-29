//! Source color writers; unsupported style options never silently disappear.
use super::WriterContext;
use super::{attrs, child, present, strict_slot_xml, Xml};
use crate::model::Model;
fn background(m: &Model) -> Result<bool, String> {
    let options = m.field("options");
    if options.is_null() {
        return Ok(false);
    }
    let map = options
        .as_object()
        .ok_or("source_render_error: color options must support lookup")?;
    if map.keys().any(|key| key != "backgroundcolor") {
        return Err("unported source color options".into());
    }
    Ok(map.get("backgroundcolor").is_some_and(present))
}
fn color(m: &Model, ctx: &super::WriterContext) -> Result<String, String> {
    if !m.field("parameter_one").is_object() {
        return Err("source_render_error: color value cannot receive to_asciimath".into());
    }
    Ok(child(m.field("parameter_one"), "asciimath", ctx)?
        .chars()
        .filter(|c| !c.is_ascii_whitespace())
        .collect())
}
pub(super) fn text(m: &Model, f: &str, ctx: &super::WriterContext) -> Result<String, String> {
    let bg = background(m)?;
    let a = m.field("parameter_one");
    let b = m.field("parameter_two");
    Ok(match f {
        "asciimath" => format!(
            "color({})({})",
            if present(a) {
                color(m, ctx)?
            } else {
                String::new()
            },
            if present(b) {
                child(b, f, ctx)?
            } else {
                String::new()
            }
        ),
        "latex" => {
            let first = if present(a) {
                color(m, ctx)?
            } else {
                String::new()
            };
            let second = if present(b) {
                child(b, f, ctx)?
            } else {
                String::new()
            };
            if bg {
                format!("\\colorbox{{{first}}}{{{second}}}")
            } else {
                format!("{{\\color{{{first}}} {second}}}")
            }
        }
        "html" => format!(
            "{}{}",
            if present(a) {
                format!("<i>{}</i>", child(a, f, ctx)?)
            } else {
                String::new()
            },
            if present(b) {
                format!("<i>{}</i>", child(b, f, ctx)?)
            } else {
                String::new()
            }
        ),
        "unicodemath" => {
            if a.is_null() || b.is_null() {
                return Err(
                    "source_render_error: color arguments must receive to_unicodemath".into(),
                );
            }
            // Color#to_unicodemath strips Ruby /\s/ from the colour name.
            let name: String = child(a, f, ctx)?
                .chars()
                .filter(|c| !matches!(*c, ' ' | '\t' | '\n' | '\u{b}' | '\u{c}' | '\r'))
                .collect();
            format!(
                "{}({name}&{})",
                if bg { "☁" } else { "✎" },
                child(b, f, ctx)?
            )
        }
        _ => return Err("unknown source color text format".into()),
    })
}
/// The CSS color names with their OMML RGB values.
const OMML_COLORS: &[(&str, &str)] = &[
    ("black", "000000"),
    ("silver", "C0C0C0"),
    ("gray", "808080"),
    ("white", "FFFFFF"),
    ("maroon", "800000"),
    ("red", "FF0000"),
    ("purple", "800080"),
    ("fuchsia", "FF00FF"),
    ("green", "008000"),
    ("lime", "00FF00"),
    ("olive", "808000"),
    ("yellow", "FFFF00"),
    ("navy", "000080"),
    ("blue", "0000FF"),
    ("teal", "008080"),
    ("aqua", "00FFFF"),
    ("grey", "808080"),
];
fn hex_rgb(value: &str, width: usize) -> bool {
    let digits = value.strip_prefix('#').unwrap_or(value);
    digits.len() == width && digits.chars().all(|c| c.is_ascii_hexdigit())
}
fn omml_color(m: &Model, ctx: &super::WriterContext) -> Result<String, String> {
    if !m.field("parameter_one").is_object() {
        return Err("source_render_error: color value cannot receive to_asciimath".into());
    }
    let value: String = child(m.field("parameter_one"), "asciimath", ctx)?
        .chars()
        .filter(|c| !c.is_ascii_whitespace() && *c != '"')
        .collect();
    if let Some((_, rgb)) = OMML_COLORS
        .iter()
        .find(|(name, _)| *name == value.to_lowercase())
    {
        return Ok((*rgb).into());
    }
    if hex_rgb(&value, 6) {
        return Ok(value.strip_prefix('#').unwrap_or(&value).to_uppercase());
    }
    if hex_rgb(&value, 3) {
        let digits = value.strip_prefix('#').unwrap_or(&value);
        return Ok(digits
            .chars()
            .flat_map(|c| [c, c])
            .collect::<String>()
            .to_uppercase());
    }
    Err(format!(
        "source_render_error: Unsupported OMML color: {:?}",
        value
    ))
}
/// Every run of the expression carries the color; Math run properties
/// precede WordprocessingML run properties, and a property already present
/// is kept.
fn color_runs(node: &mut Xml, color: &str, background: bool) {
    let Xml::El(name, _, children) = node else {
        return;
    };
    if name != "m:r" {
        for child in children {
            color_runs(child, color, background);
        }
        return;
    }
    let index = match children.first() {
        Some(Xml::El(first, _, _)) if first == "m:rPr" => 1,
        _ => 0,
    };
    let existing = children
        .iter()
        .position(|child| matches!(child, Xml::El(name, _, _) if name == "w:rPr"));
    let properties = existing.unwrap_or_else(|| {
        children.insert(index, attrs("w:rPr", vec![], vec![]));
        index
    });
    let tag = if background { "w:shd" } else { "w:color" };
    let Xml::El(_, _, nodes) = &mut children[properties] else {
        return;
    };
    if nodes
        .iter()
        .any(|child| matches!(child, Xml::El(name, _, _) if name == tag))
    {
        return;
    }
    nodes.push(if background {
        attrs(
            tag,
            vec![
                ("w:val".into(), "clear".into()),
                ("w:fill".into(), color.into()),
            ],
            vec![],
        )
    } else {
        attrs(tag, vec![("w:val".into(), color.into())], vec![])
    });
}
pub(super) fn xml(m: &Model, f: &str, ctx: &WriterContext) -> Result<Vec<Xml>, String> {
    let bg = background(m)?;
    let a = m.field("parameter_one");
    let b = m.field("parameter_two");
    if f == "omml" {
        if b.is_null() {
            // plurimath 0.12: a color with no expression writes nothing.
            return Ok(vec![]);
        }
        // OMML requires an RGB value rather than a CSS color spelling: the
        // color rides every run of the expression as WordprocessingML run
        // properties (plurimath 0.12).
        let color = omml_color(m, ctx)?;
        let mut nodes = strict_slot_xml(b, f, ctx, false)?;
        for node in &mut nodes {
            color_runs(node, &color, bg);
        }
        return Ok(nodes);
    }
    let attributes = if present(a) {
        vec![(
            if bg { "mathbackground" } else { "mathcolor" }.into(),
            color(m, ctx)?.replace('"', ""),
        )]
    } else {
        vec![]
    };
    Ok(vec![attrs(
        "mrow",
        attributes,
        strict_slot_xml(b, f, ctx, false)?,
    )])
}
