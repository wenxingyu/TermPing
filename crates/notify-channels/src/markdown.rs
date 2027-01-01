//! Parse once per view. Only text and known formatting nodes cross into the UI.
//! Never pass through HTML, link destinations, or image sources.
use pulldown_cmark::{Event, Options, Parser, Tag};
use serde::{Deserialize, Serialize};

#[derive(Serialize)]
#[serde(untagged)]
pub enum Node {
    Text(String),
    Block {
        tag: &'static str,
        #[serde(skip_serializing_if = "Option::is_none")]
        start: Option<u64>,
        children: Vec<Node>,
    },
}

pub fn document(source: &str) -> Vec<Node> {
    let options =
        Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    let mut stack = Vec::new();
    let mut nodes = Vec::new();
    for event in Parser::new_ext(source, options) {
        let node = match event {
            Event::Start(tag) => {
                // Limit recursive rendering and serialization on untrusted replies.
                if stack.len() >= 32 {
                    return vec![Node::Text(source.to_owned())];
                }
                let mut start = None;
                let name = match tag {
                    Tag::Heading { .. } => "h4",
                    Tag::Paragraph => "p",
                    Tag::BlockQuote(_) => "blockquote",
                    Tag::CodeBlock(_) => "pre",
                    Tag::List(Some(n)) => {
                        start = Some(n);
                        "ol"
                    }
                    Tag::List(None) => "ul",
                    Tag::Item => "li",
                    Tag::Emphasis => "em",
                    Tag::Strong => "strong",
                    Tag::Strikethrough => "del",
                    Tag::Table(_) => "table",
                    Tag::TableHead => "thead",
                    Tag::TableRow => "tr",
                    Tag::TableCell => "td",
                    Tag::Link { .. } => "label",
                    _ => "span",
                };
                stack.push((name, start, std::mem::take(&mut nodes)));
                continue;
            }
            Event::End(_) => {
                let (tag, start, parent) = stack.pop().expect("balanced markdown");
                Node::Block {
                    tag,
                    start,
                    children: std::mem::replace(&mut nodes, parent),
                }
            }
            Event::Text(s) | Event::Html(s) | Event::InlineHtml(s) => Node::Text(s.into_string()),
            Event::HardBreak | Event::SoftBreak => Node::Text("\n".into()),
            Event::Code(s) => Node::Block {
                tag: "code",
                start: None,
                children: vec![Node::Text(s.into_string())],
            },
            Event::Rule => Node::Block {
                tag: "hr",
                start: None,
                children: vec![],
            },
            Event::TaskListMarker(done) => Node::Text(if done { "☑ " } else { "☐ " }.into()),
            _ => continue,
        };
        nodes.push(node);
    }
    nodes
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub(crate) enum Style {
    #[default]
    Body,
    Strong,
    Code,
    Muted,
}

const LIMIT: usize = 320;

#[derive(Default)]
struct Preview {
    text: String,
    // UTF-8 offsets so a plain-text consumer can ignore styles.
    styles: Vec<(usize, Style)>,
    space: bool,
}

impl Preview {
    fn newline(&mut self) {
        if !self.text.is_empty() && !self.text.ends_with('\n') {
            self.text.push('\n');
        }
        self.space = false;
    }

    fn push(&mut self, s: &str, style: Style) {
        for ch in s.chars() {
            if self.text.len() > LIMIT * 3 {
                break;
            }
            if ch == '\n' {
                self.newline();
                continue;
            }
            if ch.is_whitespace() || ch.is_control() {
                self.space = true;
                continue;
            }
            if self.space && !self.text.is_empty() && !self.text.ends_with('\n') {
                self.text.push(' ');
            }
            self.space = false;
            if self.styles.last().map(|(_, s)| *s).unwrap_or_default() != style {
                self.styles.push((self.text.len(), style));
            }
            self.text.push(ch);
        }
    }

    fn render(&mut self, nodes: &[Node], style: Style, mut number: Option<u64>) {
        for node in nodes {
            if self.text.len() > LIMIT * 3 {
                break;
            }
            match node {
                Node::Text(text) => self.push(text, style),
                Node::Block {
                    tag,
                    start,
                    children,
                } => {
                    let block = matches!(
                        *tag,
                        "h4" | "blockquote" | "pre" | "ul" | "ol" | "li" | "thead" | "tr" | "hr"
                    );
                    if block {
                        self.newline();
                    }
                    match *tag {
                        "li" => {
                            if let Some(n) = &mut number {
                                self.push(&format!("{n}. "), style);
                                *n += 1;
                            } else if !matches!(children.first(),Some(Node::Text(s)) if s.starts_with(['☑','☐']))
                            {
                                self.push("• ", style);
                            }
                        }
                        "blockquote" => self.push("▎", Style::Muted),
                        "td" if !self.text.is_empty() && !self.text.ends_with('\n') => {
                            self.push(" · ", Style::Muted)
                        }
                        _ => {}
                    }
                    let child_style = match *tag {
                        "strong" | "h4" | "thead" | "em" => Style::Strong,
                        "pre" | "code" => Style::Code,
                        "blockquote" | "del" => Style::Muted,
                        _ => style,
                    };
                    self.render(children, child_style, *start);
                    if block || *tag == "p" {
                        self.newline();
                    }
                }
            }
        }
    }
}

pub(crate) fn preview(source: &str) -> (String, Vec<(usize, Style)>) {
    let bounded: String = source.chars().take(16384).collect();
    let mut p = Preview::default();
    p.render(&document(&bounded), Style::Body, None);
    let text = super::truncate(p.text.trim_end(), LIMIT, "…");
    p.styles
        .retain(|(at, _)| *at < text.len() && text.is_char_boundary(*at));
    (text, p.styles)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_code_and_structure_without_destinations() {
        let body = "## 完成\n- **通过** `cargo test`\n- [说明](https://example.org/a_(b))\n\n```sh\n# literal **code**\n```";
        let (text, styles) = preview(body);
        assert_eq!(text, "完成\n• 通过 cargo test\n• 说明\n# literal **code**");
        assert!(styles.contains(&(0, Style::Strong)));
        assert!(styles.contains(&(text.find("cargo").unwrap(), Style::Code)));
        assert!(!serde_json::to_string(&document(body))
            .unwrap()
            .contains("example.org"));
    }

    #[test]
    fn tables_quotes_tasks_and_ordered_lists() {
        assert_eq!(
            preview("3. one\n4. two\n\n> note").0,
            "3. one\n4. two\n▎note"
        );
        assert_eq!(preview("| A | B |\n|---|---|\n| 1 | 2 |").0, "A · B\n1 · 2");
        assert_eq!(
            preview("- [x] checked\n- [ ] pending").0,
            "☑ checked\n☐ pending"
        );
    }

    #[test]
    fn html_is_literal_and_long_unicode_is_bounded() {
        assert_eq!(preview(&"好".repeat(300)).0.chars().count(), 300);
        let nodes = document("<script>literal</script>");
        assert!(serde_json::to_string(&nodes)
            .unwrap()
            .contains("<script>literal</script>"));
        let (text, styles) = preview(&format!("**{}**", "🚀好".repeat(500)));
        assert!(text.encode_utf16().count() <= LIMIT && text.ends_with('…'));
        assert!(styles.iter().all(|(at, _)| text.is_char_boundary(*at)));
        assert_eq!(
            preview("foo_bar.rs\nC:\\Users\\demo").0,
            "foo_bar.rs\nC:\\Users\\demo"
        );
    }
}
