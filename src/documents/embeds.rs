//! Standalone Quarto shortcodes and safe selection of stored notebook outputs.

use crate::ir::{Block, EmbedKind, NotebookCell, NotebookOutput, SourceSpan};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::Value;

pub(super) fn parse(
    text: &str,
    span: SourceSpan,
    resource: &dyn Fn(&str, SourceSpan) -> String,
) -> Option<Result<Block, &'static str>> {
    let inner = text.strip_prefix("{{<")?.strip_suffix(">}}")?;
    let args = panache_parser::syntax::split_shortcode_args(inner);
    let name = args.first()?.as_str();
    if !matches!(name, "video" | "embed") {
        return None;
    }
    Some(shortcode(&args).map(|(target, kind)| Block::Embed {
        target: resource(target, span),
        kind: Box::new(kind),
        span,
    }))
}

fn shortcode(args: &[String]) -> Result<(&str, EmbedKind), &'static str> {
    let [name, target, rest @ ..] = args else {
        return Err("An embed requires a target.");
    };
    let mut options = std::collections::BTreeMap::new();
    for arg in rest {
        let (key, value) = arg.split_once('=').ok_or("Expected a key=value option.")?;
        if options.insert(key, value).is_some() {
            return Err("Duplicate embed option.");
        }
    }
    let kind = if name == "video" {
        if video(target).is_none() {
            return Err("Expected a video file or a supported HTTPS player URL.");
        }
        let title = options.remove("title").unwrap_or("Video");
        let label = options.remove("aria-label").unwrap_or(title);
        let dimension = |s: &str| {
            s.parse::<u32>()
                .ok()
                .filter(|n| *n > 0)
                .ok_or("Expected a positive video dimension.")
        };
        let width = options.remove("width").map(dimension).transpose()?;
        let height = options.remove("height").map(dimension).transpose()?;
        let aspect = match options.remove("aspect-ratio") {
            Some(value) => {
                let (w, h) = value
                    .split_once('x')
                    .ok_or("Expected a video aspect ratio such as 16x9.")?;
                (dimension(w)?, dimension(h)?)
            }
            None => width.zip(height).unwrap_or((16, 9)),
        };
        let start = options
            .remove("start")
            .map(str::parse)
            .transpose()
            .map_err(|_| "Video start must be seconds.")?;
        EmbedKind::Video {
            title: title.into(),
            label: label.into(),
            width,
            height,
            aspect,
            start,
        }
    } else {
        let (file, id) = target
            .rsplit_once('#')
            .ok_or("An embed requires a file and #cell identifier.")?;
        if id.is_empty()
            || !(file.ends_with(".ipynb") || file.ends_with(".qmd"))
            || url::Url::parse(file).is_ok()
        {
            return Err("Select a local .ipynb or .qmd cell with #id.");
        }
        let boolean = |value: &str| {
            value
                .parse::<bool>()
                .map_err(|_| "Expected true or false for echo or output.")
        };
        let echo = options.remove("echo").map(boolean).transpose()?;
        let output = options
            .remove("output")
            .map(boolean)
            .transpose()?
            .unwrap_or(true);
        if !output && echo == Some(false) {
            return Err("An embed must include source or output.");
        }
        EmbedKind::Cell { echo, output }
    };
    if !options.is_empty() {
        return Err("Unsupported embed option.");
    }
    Ok((target, kind))
}

pub(crate) enum Video {
    File,
    Player(String),
}

/// Construct player URLs from approved hosts and identifiers only.
pub(crate) fn video(target: &str) -> Option<Video> {
    let file = |path: &str| {
        matches!(
            path.rsplit('.').next()?.to_ascii_lowercase().as_str(),
            "mp4" | "m4v" | "webm" | "ogv"
        )
        .then_some(Video::File)
    };
    let Ok(url) = url::Url::parse(target) else {
        return (!target.starts_with('/') && !target.contains([':', '?', '#', '\\']))
            .then(|| file(target))?;
    };
    if url.scheme() != "https"
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    let path = url.path().trim_matches('/');
    let numeric = |s: &str| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit());
    let id = match url.host_str()? {
        "youtu.be" => path.to_owned(),
        "youtube.com" | "www.youtube.com" | "www.youtube-nocookie.com" | "m.youtube.com" => {
            if path == "watch" {
                url.query_pairs().find(|(k, _)| k == "v")?.1.into_owned()
            } else {
                path.strip_prefix("embed/")
                    .or_else(|| path.strip_prefix("shorts/"))?
                    .into()
            }
        }
        "vimeo.com" | "www.vimeo.com" | "player.vimeo.com" => {
            let id = path.strip_prefix("video/").unwrap_or(path);
            return numeric(id)
                .then(|| Video::Player(format!("https://player.vimeo.com/video/{id}")));
        }
        "players.brightcove.net" => {
            let [account, player, "index.html"] = path.split('/').collect::<Vec<_>>()[..] else {
                return None;
            };
            let id = url.query_pairs().find(|(k, _)| k == "videoId")?.1;
            return (numeric(account) && identifier(player) && numeric(&id)).then(|| {
                Video::Player(format!(
                    "https://players.brightcove.net/{account}/{player}/index.html?videoId={id}"
                ))
            });
        }
        _ => return file(path),
    };
    identifier(&id).then(|| Video::Player(format!("https://www.youtube-nocookie.com/embed/{id}")))
}

fn identifier(value: &str) -> bool {
    !value.is_empty()
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

fn text(value: &Value) -> Option<String> {
    if let Some(s) = value.as_str() {
        return Some(s.to_owned());
    }
    value.as_array()?.iter().map(Value::as_str).collect()
}

fn raster(media_type: &str, data: &str) -> Option<Vec<u8>> {
    if !matches!(media_type, "image/png" | "image/jpeg") {
        return None;
    }
    let bytes = STANDARD.decode(data).ok()?;
    crate::execution::assets::validate_authored_image_bytes(media_type, &bytes).ok()?;
    Some(bytes)
}

pub(crate) fn valid_cell(cell: &NotebookCell) -> bool {
    identifier(&cell.language)
        && cell.outputs.iter().all(|output| match output {
            NotebookOutput::Text { .. } => true,
            NotebookOutput::Image { media_type, data } => raster(media_type, data).is_some(),
        })
}

fn output(value: &Value) -> Option<NotebookOutput> {
    let data = &value["data"];
    for media_type in ["image/png", "image/jpeg"] {
        if let Some(bytes) = text(&data[media_type]) {
            let encoded = bytes.split_whitespace().collect::<String>();
            if raster(media_type, &encoded).is_some() {
                return Some(NotebookOutput::Image {
                    media_type: media_type.into(),
                    data: encoded,
                });
            }
        }
    }
    let text = text(&value["text"])
        .or_else(|| text(&data["text/plain"]))
        .or_else(|| text(&data["text/markdown"]))
        .or_else(|| text(&value["evalue"]))?;
    Some(NotebookOutput::Text { text })
}

pub(crate) fn notebook(bytes: &[u8], selector: &str) -> Option<Vec<NotebookCell>> {
    let book: Value = serde_json::from_slice(bytes).ok()?;
    let language = book
        .pointer("/metadata/kernelspec/language")
        .or_else(|| book.pointer("/metadata/language_info/name"))
        .and_then(Value::as_str)
        .filter(|s| identifier(s))
        .unwrap_or("text");
    let mut best = 0;
    let mut selected = Vec::new();
    for cell in book["cells"].as_array()? {
        if cell["cell_type"] != "code" {
            continue;
        }
        let source = text(&cell["source"])?;
        let mut lines = source.split_inclusive('\n').peekable();
        let mut label = cell["metadata"]["label"].as_str();
        while let Some(option) = lines
            .peek()
            .and_then(|line| line.trim_start().strip_prefix("#|"))
        {
            if let Some(value) = option.trim().strip_prefix("label:") {
                label = Some(value.trim().trim_matches(['\'', '"']));
            }
            lines.next();
        }
        let rank = if cell["id"] == selector || cell["metadata"]["id"] == selector {
            3
        } else if label == Some(selector) {
            2
        } else if cell["metadata"]["tags"]
            .as_array()
            .is_some_and(|tags| tags.iter().any(|tag| tag == selector))
        {
            1
        } else {
            continue;
        };
        if rank < best {
            continue;
        }
        if rank > best {
            selected.clear();
            best = rank;
        }
        let saved = cell["outputs"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        let mut outputs: Vec<_> = saved.iter().filter_map(output).collect();
        // An unsupported display must not cause an output-only embed to reveal code.
        if !saved.is_empty() && outputs.is_empty() {
            outputs.push(NotebookOutput::Text {
                text: "No supported notebook output.".into(),
            });
        }
        selected.push(NotebookCell {
            language: language.into(),
            source: lines.collect(),
            outputs,
        });
    }
    (!selected.is_empty() && (best == 1 || selected.len() == 1)).then_some(selected)
}
