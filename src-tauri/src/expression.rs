use serde::Serialize;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Expression {
    #[default]
    Neutral,
    Shy,
    Annoyed,
    Delighted,
}

const MARKERS: [(&str, Expression); 4] = [
    ("[mood:neutral]\n", Expression::Neutral),
    ("[mood:shy]\n", Expression::Shy),
    ("[mood:annoyed]\n", Expression::Annoyed),
    ("[mood:delighted]\n", Expression::Delighted),
];

#[derive(Default)]
pub struct ReplyPrefix {
    pending: String,
    resolved: bool,
    pub expression: Expression,
}

impl ReplyPrefix {
    pub fn read(&mut self, delta: &str) -> String {
        if self.resolved {
            return delta.to_owned();
        }
        self.pending.push_str(delta);
        for (marker, expression) in MARKERS {
            if self.pending.starts_with(marker) {
                self.expression = expression;
                self.resolved = true;
                return std::mem::take(&mut self.pending).split_off(marker.len());
            }
        }
        if MARKERS
            .iter()
            .any(|(marker, _)| marker.starts_with(&self.pending))
        {
            return String::new();
        }
        self.resolved = true;
        self.finish()
    }

    pub fn finish(&mut self) -> String {
        std::mem::take(&mut self.pending)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expression_is_bounded_and_never_leaks_into_a_streamed_reply() {
        let mut prefix = ReplyPrefix::default();
        assert!(prefix.read("[moo").is_empty());
        assert!(prefix.read("d:shy]").is_empty());
        assert_eq!(prefix.read("\nOh."), "Oh.");
        assert_eq!(prefix.expression, Expression::Shy);
        assert_eq!(prefix.read(" Thank you."), " Thank you.");
    }

    #[test]
    fn a_plain_reply_or_unfinished_prefix_keeps_its_text() {
        let mut prefix = ReplyPrefix::default();
        assert_eq!(prefix.read("Hello."), "Hello.");
        assert_eq!(prefix.expression, Expression::Neutral);
        let mut prefix = ReplyPrefix::default();
        assert!(prefix.read("[mood").is_empty());
        assert_eq!(prefix.finish(), "[mood");
    }
}
