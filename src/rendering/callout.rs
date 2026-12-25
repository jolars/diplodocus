use crate::ir::{Attributes, Block, Inline};

pub(super) fn option<'a>(attributes: &'a Attributes, key: &str) -> Option<&'a str> {
    attributes
        .key_values
        .iter()
        .find(|pair| pair.key.value == key)
        .map(|pair| pair.value.value.as_str())
}

pub(super) enum Title<'a> {
    Text(&'a str),
    Heading(&'a Attributes, &'a [Inline]),
}

pub(super) fn split<'a>(
    attributes: &'a Attributes,
    blocks: &'a [Block],
) -> (Option<Title<'a>>, &'a [Block]) {
    if !is_quarto(attributes) {
        return (None, blocks);
    }
    if let Some(title) = option(attributes, "title") {
        return (Some(Title::Text(title)), blocks);
    }
    if let [
        Block::Heading {
            attributes,
            inlines,
            ..
        },
        body @ ..,
    ] = blocks
    {
        return (Some(Title::Heading(attributes, inlines)), body);
    }
    (None, blocks)
}

pub(super) fn is_quarto(attributes: &Attributes) -> bool {
    attributes
        .classes
        .iter()
        .any(|class| class.value.starts_with("callout-"))
}
