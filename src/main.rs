use std::collections::HashSet;

use clap::Parser;
use scraper::{ElementRef, Html, Node, Selector};

#[derive(Parser)]
#[command(version, about)]
struct Args {
    query: Vec<String>,

    #[arg(short, long, default_value_t = 60)]
    max_hops: usize,

    #[arg(short, long, default_value = "Philosophy")]
    target: String,
}

const USER_AGENT: &str =
    "wikiosophy/0.1 (https://github.com/; getting-to-philosophy CLI; audeygodfrey@gmail.com)";

fn main() {
    let args = Args::parse();
    let query = args.query.join(" ");
    if query.trim().is_empty() {
        eprintln!("usage: wikiosophy <thing to look up>");
        std::process::exit(2);
    }

    let client = reqwest::blocking::Client::builder()
        .user_agent(USER_AGENT)
        .build()
        .expect("failed to build HTTP client");

    if let Err(e) = run(&client, &query, &args) {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

fn run(client: &reqwest::blocking::Client, query: &str, args: &Args) -> Result<(), String> {
    let mut title = search_title(client, query)?
        .ok_or_else(|| format!("no Wikipedia article found for {query:?}"))?;

    let target_norm = normalize(&args.target);
    let mut visited: HashSet<String> = HashSet::new();
    let mut step = 0usize;

    loop {
        println!("{:>3}. {}", step, title);

        if normalize(&title) == target_norm {
            println!("\nReached {} in {} hop(s). 🎉", args.target, step);
            return Ok(());
        }

        if step >= args.max_hops {
            return Err(format!(
                "gave up after {} hops without reaching {}",
                args.max_hops, args.target
            ));
        }

        if !visited.insert(normalize(&title)) {
            return Err(format!(
                "entered a loop at {title:?} — never reaches {}",
                args.target
            ));
        }

        let page = fetch_article(client, &title)?;
        title = page.resolved_title;

        let next = first_body_link(&page.html)
            .ok_or_else(|| format!("dead end: {title:?} has no usable body link"))?;

        title = next;
        step += 1;
    }
}

fn search_title(client: &reqwest::blocking::Client, query: &str) -> Result<Option<String>, String> {
    let url = "https://en.wikipedia.org/w/api.php";
    let resp = client
        .get(url)
        .query(&[
            ("action", "opensearch"),
            ("search", query),
            ("limit", "1"),
            ("namespace", "0"),
            ("format", "json"),
        ])
        .send()
        .map_err(|e| format!("search request failed: {e}"))?
        .error_for_status()
        .map_err(|e| format!("search request failed: {e}"))?;

    // opensearch returns: [query, [titles], [descriptions], [urls]]
    let json: serde_json::Value = resp.json().map_err(|e| format!("bad search response: {e}"))?;
    Ok(json
        .get(1)
        .and_then(|t| t.get(0))
        .and_then(|t| t.as_str())
        .map(|s| s.to_string()))
}

struct Article {
    resolved_title: String,
    html: Html,
}

fn fetch_article(client: &reqwest::blocking::Client, title: &str) -> Result<Article, String> {
    let url = "https://en.wikipedia.org/w/api.php";
    let resp = client
        .get(url)
        .query(&[
            ("action", "parse"),
            ("page", title),
            ("prop", "text"),
            ("redirects", "1"),
            ("format", "json"),
            ("formatversion", "2"),
        ])
        .send()
        .map_err(|e| format!("fetch failed: {e}"))?
        .error_for_status()
        .map_err(|e| format!("fetch failed for {title:?}: {e}"))?;

    let json: serde_json::Value = resp.json().map_err(|e| format!("bad article response: {e}"))?;

    if let Some(err) = json.get("error") {
        let info = err
            .get("info")
            .and_then(|v| v.as_str())
            .unwrap_or("unknown error");
        return Err(format!("Wikipedia API: {info}"));
    }

    let parse = json
        .get("parse")
        .ok_or("unexpected API response (no `parse`)")?;
    let resolved_title = parse
        .get("title")
        .and_then(|v| v.as_str())
        .unwrap_or(title)
        .to_string();
    let text = parse
        .get("text")
        .and_then(|v| v.as_str())
        .ok_or("article HTML missing")?;

    Ok(Article {
        resolved_title,
        html: Html::parse_fragment(text),
    })
}

fn first_body_link(html: &Html) -> Option<String> {
    let p_sel = Selector::parse("p, ul > li").unwrap();
    for el in html.select(&p_sel) {
        if in_excluded_container(&el) {
            continue;
        }
        let mut paren: i32 = 0;
        if let Some(title) = walk(*el, &mut paren, false) {
            return Some(title);
        }
    }
    None
}

fn walk<'a>(node: ego_tree::NodeRef<'a, Node>, paren: &mut i32, italic: bool) -> Option<String> {
    for child in node.children() {
        match child.value() {
            Node::Text(text) => {
                for c in text.chars() {
                    match c {
                        '(' => *paren += 1,
                        ')' => *paren = (*paren - 1).max(0),
                        _ => {}
                    }
                }
            }
            Node::Element(el) => {
                let name = el.name();

                if name == "sup" || name == "style" || name == "sub" {
                    continue;
                }
                if let Some(class) = el.attr("class") {
                    if class_excluded(class) {
                        continue;
                    }
                }

                let child_italic = italic
                    || name == "i"
                    || name == "em"
                    || el
                        .attr("style")
                        .map(|s| s.contains("italic"))
                        .unwrap_or(false);

                if name == "a" {
                    if *paren == 0 && !child_italic {
                        if let Some(title) = link_target(&el) {
                            return Some(title);
                        }
                    }
                    continue;
                }

                if let Some(found) = walk(child, paren, child_italic) {
                    return Some(found);
                }
            }
            _ => {}
        }
    }
    None
}

fn link_target(a: &scraper::node::Element) -> Option<String> {
    let href = a.attr("href")?;

    if let Some(class) = a.attr("class") {
        if class.split_whitespace().any(|c| c == "new" || c == "external") {
            return None;
        }
    }

    let rest = href.strip_prefix("/wiki/")?;
    if rest.contains(':') || rest.starts_with('#') {
        return None;
    }

    let title = a
        .attr("title")
        .map(|t| t.to_string())
        .unwrap_or_else(|| decode_slug(rest));

    if title.is_empty() {
        None
    } else {
        Some(title)
    }
}

fn in_excluded_container(el: &ElementRef) -> bool {
    for anc in el.ancestors() {
        if let Some(e) = anc.value().as_element() {
            if e.name() == "table" {
                return true;
            }
            if let Some(class) = e.attr("class") {
                if class_excluded(class) {
                    return true;
                }
            }
        }
    }
    false
}

fn class_excluded(class: &str) -> bool {
    const BAD: &[&str] = &[
        "infobox",
        "hatnote",
        "navbox",
        "thumb",
        "gallery",
        "sidebar",
        "metadata",
        "ambox",
        "navigation-box",
        "toc",
        "reference",
        "mw-editsection",
        "noprint",
        "shortdescription",
        "mw-empty-elt",
        "error",
    ];
    class.split_whitespace().any(|c| BAD.contains(&c))
}

fn decode_slug(slug: &str) -> String {
    let stripped = slug.split(['#', '?']).next().unwrap_or(slug);
    percent_decode(stripped).replace('_', " ")
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(h), Some(l)) = (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                out.push(h * 16 + l);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn normalize(title: &str) -> String {
    title.trim().replace('_', " ").to_lowercase()
}
