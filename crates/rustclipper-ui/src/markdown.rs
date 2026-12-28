//! Notas de versão em Markdown. O texto vem da internet: HTML é ignorado,
//! imagens viram texto e links só abrem com um clique, mostrando o destino.

use crate::theme;
use eframe::egui::*;
use pulldown_cmark::{Event, HeadingLevel, Options, Parser, Tag, TagEnd};

#[derive(Clone, Default, PartialEq, Debug)]
struct Span {
    text: String,
    bold: bool,
    italic: bool,
    code: bool,
    link: Option<String>,
}

#[derive(PartialEq, Debug)]
enum Block {
    Heading(u8, Vec<Span>),
    Text(Vec<Span>),
    /// Recuo e marcador.
    Item(usize, String, Vec<Span>),
    Code(String),
    Rule,
}

fn parse(text: &str) -> Vec<Block> {
    let mut out = vec![];
    let mut spans: Vec<Span> = vec![];
    let mut now = Span::default();
    // Numeração de cada lista aberta; `None` para marcadores.
    let mut lists: Vec<Option<u64>> = vec![];
    let mut mark: Option<(usize, String)> = None;
    let mut code: Option<String> = None;
    let flush = |spans: &mut Vec<Span>, mark: &mut Option<(usize, String)>, out: &mut Vec<Block>| {
        let v = std::mem::take(spans);
        if v.is_empty() {
            return;
        }
        out.push(match mark.take() {
            Some((depth, m)) => Block::Item(depth, m, v),
            None => Block::Text(v),
        });
    };
    for e in Parser::new_ext(text, Options::ENABLE_STRIKETHROUGH) {
        match e {
            Event::Text(t) => match &mut code {
                Some(c) => c.push_str(&t),
                None => spans.push(Span { text: t.to_string(), ..now.clone() }),
            },
            Event::Code(t) => spans.push(Span { text: t.to_string(), code: true, ..now.clone() }),
            Event::SoftBreak => spans.push(Span { text: " ".into(), ..Default::default() }),
            Event::HardBreak => spans.push(Span { text: "\n".into(), ..Default::default() }),
            Event::Rule => out.push(Block::Rule),
            Event::Start(t) => match t {
                Tag::Strong => now.bold = true,
                Tag::Emphasis => now.italic = true,
                Tag::Link { dest_url, .. } => now.link = Some(dest_url.to_string()),
                Tag::List(n) => {
                    // Uma lista dentro de um item: o texto do item vem antes.
                    flush(&mut spans, &mut mark, &mut out);
                    lists.push(n);
                }
                Tag::Item => {
                    let label = match lists.last_mut() {
                        Some(Some(n)) => {
                            *n += 1;
                            format!("{}.", *n - 1)
                        }
                        _ => "•".into(),
                    };
                    mark = Some((lists.len().saturating_sub(1), label));
                }
                Tag::CodeBlock(_) => code = Some(String::new()),
                _ => {}
            },
            Event::End(t) => match t {
                TagEnd::Strong => now.bold = false,
                TagEnd::Emphasis => now.italic = false,
                TagEnd::Link => now.link = None,
                TagEnd::Heading(l) => out.push(Block::Heading(l as u8, std::mem::take(&mut spans))),
                TagEnd::Paragraph | TagEnd::Item => flush(&mut spans, &mut mark, &mut out),
                TagEnd::List(_) => {
                    lists.pop();
                }
                TagEnd::CodeBlock => out.extend(code.take().map(Block::Code)),
                _ => {}
            },
            _ => {}
        }
    }
    flush(&mut spans, &mut mark, &mut out);
    out
}

fn line(ui: &mut Ui, spans: &[Span], size: f32) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        for s in spans {
            let mut t = if s.bold { theme::bold(&s.text, size) } else { RichText::new(&s.text).size(size) };
            if s.italic {
                t = t.italics();
            }
            if s.code {
                t = t.monospace().background_color(theme::HOVER);
            }
            match &s.link {
                Some(url) if url.starts_with("https://") => {
                    ui.hyperlink_to(t, url).on_hover_text(url);
                }
                _ => {
                    ui.label(t);
                }
            }
        }
    });
}

pub fn show(ui: &mut Ui, text: &str) {
    for b in parse(text) {
        match b {
            Block::Heading(level, s) => {
                ui.add_space(4.0);
                let bold: Vec<_> = s.into_iter().map(|s| Span { bold: true, ..s }).collect();
                line(ui, &bold, if level <= HeadingLevel::H2 as u8 { 16.0 } else { 14.0 });
            }
            Block::Text(s) => line(ui, &s, 13.5),
            Block::Item(depth, mark, s) => {
                ui.horizontal_top(|ui| {
                    ui.add_space(6.0 + depth as f32 * 16.0);
                    ui.label(theme::muted(mark));
                    ui.vertical(|ui| line(ui, &s, 13.5));
                });
            }
            Block::Code(t) => {
                Frame::new().fill(theme::BG2).corner_radius(6.0).inner_margin(8.0).show(ui, |ui| {
                    ui.add(Label::new(RichText::new(t.trim_end()).monospace()).wrap());
                });
            }
            Block::Rule => {
                ui.separator();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(b: &Block) -> String {
        match b {
            Block::Heading(_, s) | Block::Text(s) | Block::Item(_, _, s) => {
                s.iter().map(|s| s.text.as_str()).collect()
            }
            Block::Code(t) => t.clone(),
            Block::Rule => "---".into(),
        }
    }

    #[test]
    fn active_content_is_dropped() {
        let b = parse(
            "<script>alert(1)</script>\n\nolá <img src=x onerror=y> ![foto](https://x/y.png)\n\n<b>oi</b>",
        );
        let all: String = b.iter().map(plain).collect::<Vec<_>>().join("|");
        assert!(!all.contains('<') && !all.contains("alert") && !all.contains("onerror"), "{all}");
        assert!(all.contains("olá") && all.contains("foto") && all.contains("oi"), "{all}");
    }

    #[test]
    fn structure_is_kept() {
        let b = parse(
            "## Novidades\n- **um** e [dois](https://a.b)\n  - sub\n- três\n\n1. a\n2. b\n\n---\n```\nx\n```",
        );
        assert!(matches!(&b[0], Block::Heading(2, _)));
        assert!(matches!(&b[1], Block::Item(0, m, s) if m == "•" && s[0].bold && s[2].link.is_some()));
        assert!(matches!(&b[2], Block::Item(1, _, _)));
        assert!(matches!(&b[5], Block::Item(0, m, _) if m == "2."));
        assert_eq!(b[6..].iter().map(plain).collect::<Vec<_>>(), ["---", "x\n"]);
    }
}
