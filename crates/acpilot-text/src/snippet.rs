//! Snippet templates: the text to insert and the tab stops it creates.
//!
//! The grammar is the one editors already use: `$1`, `${1}`, `${1:name}`,
//! `${1|one,two|}` and `$0`. A placeholder with a default inserts that default
//! and selects it. A choice inserts its first option and keeps the rest for the
//! editor to offer. `$0` is the final caret and always sorts last. A template
//! with no `$0` ends after its last character.

use std::collections::BTreeMap;
use std::ops::Range;

/// One stop in a snippet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SnippetStop {
    /// The characters the stop selects, in the expanded text.
    pub range: Range<usize>,
    /// The alternatives a `${1|one,two|}` stop offers, including the one the
    /// expansion inserted. Empty for an ordinary stop.
    pub choices: Vec<String>,
}

/// One snippet ready for insertion.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SnippetTemplate {
    /// The text the editor inserts.
    pub text: String,
    /// The stops in visit order, counted in characters.
    pub stops: Vec<SnippetStop>,
}

/// Expand one snippet body.
///
/// A repeated stop keeps its first position. That is the same rule the common
/// editors use for a linked placeholder, and it keeps the tab order stable.
#[must_use]
pub fn expand(body: &str) -> SnippetTemplate {
    let mut text = String::new();
    let mut stops: BTreeMap<usize, SnippetStop> = BTreeMap::new();
    let mut chars = body.chars().peekable();

    while let Some(character) = chars.next() {
        if character != '$' {
            text.push(character);
            continue;
        }
        match chars.peek().copied() {
            Some('$') | Some('\\') => {
                chars.next();
                text.push('$');
            }
            Some(next) if next.is_ascii_digit() => {
                let number = digits(&mut chars);
                let at = text.chars().count();
                stops.entry(number).or_insert(SnippetStop {
                    range: at..at,
                    choices: Vec::new(),
                });
            }
            Some('{') => {
                chars.next();
                let number = digits(&mut chars);
                let start = text.chars().count();
                match chars.peek().copied() {
                    Some('}') => {
                        chars.next();
                        stops.entry(number).or_insert(SnippetStop {
                            range: start..start,
                            choices: Vec::new(),
                        });
                    }
                    Some(':') => {
                        chars.next();
                        let mut default = String::new();
                        for character in chars.by_ref() {
                            if character == '}' {
                                break;
                            }
                            default.push(character);
                        }
                        text.push_str(&default);
                        let end = text.chars().count();
                        stops.entry(number).or_insert(SnippetStop {
                            range: start..end,
                            choices: Vec::new(),
                        });
                    }
                    // A choice is only a choice when it closes. An unterminated
                    // one is text, because guessing would move text a person
                    // wrote into a stop they did not ask for.
                    Some('|') if closes(&chars) => {
                        chars.next();
                        let choices = options(&mut chars);
                        let first = choices.first().cloned().unwrap_or_default();
                        text.push_str(&first);
                        let end = text.chars().count();
                        stops.entry(number).or_insert(SnippetStop {
                            range: start..end,
                            choices,
                        });
                    }
                    _ => {
                        text.push_str("${");
                        text.push_str(&number.to_string());
                    }
                }
            }
            _ => text.push('$'),
        }
    }

    let last = stops.remove(&0);
    let mut ordered: Vec<SnippetStop> = stops.into_values().collect();
    let end = text.chars().count();
    ordered.push(last.unwrap_or(SnippetStop {
        range: end..end,
        choices: Vec::new(),
    }));
    SnippetTemplate {
        text,
        stops: ordered,
    }
}

/// Whether the characters ahead hold the `|}` that ends a choice.
///
/// A backslash escapes the character after it, so `\|}` is text rather than the
/// end of the placeholder.
fn closes(chars: &std::iter::Peekable<std::str::Chars<'_>>) -> bool {
    let mut probe = chars.clone();
    while let Some(character) = probe.next() {
        match character {
            '\\' => {
                probe.next();
            }
            '|' if probe.peek() == Some(&'}') => return true,
            '}' => return false,
            _ => {}
        }
    }
    false
}

/// Read the options of a choice, to the closing `|}`.
///
/// A backslash takes the next character literally, so a comma or a pipe can be
/// part of an option. A comma separates options, and the first option is the
/// text the expansion inserts.
fn options(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) -> Vec<String> {
    let mut options = Vec::new();
    let mut current = String::new();
    while let Some(character) = chars.next() {
        match character {
            '\\' => {
                if let Some(escaped) = chars.next() {
                    current.push(escaped);
                }
            }
            ',' => options.push(std::mem::take(&mut current)),
            '|' if chars.peek() == Some(&'}') => {
                chars.next();
                options.push(current);
                break;
            }
            other => current.push(other),
        }
    }
    options
}

/// Read a run of digits, saturating rather than wrapping on a huge index.
fn digits(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) -> usize {
    let mut number = 0usize;
    while let Some(character) = chars.peek().copied() {
        if !character.is_ascii_digit() {
            break;
        }
        number = number
            .saturating_mul(10)
            .saturating_add(character as usize - '0' as usize);
        chars.next();
    }
    number
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ranges(template: &SnippetTemplate) -> Vec<Range<usize>> {
        template
            .stops
            .iter()
            .map(|stop| stop.range.clone())
            .collect()
    }

    #[test]
    fn a_default_is_text_and_the_selected_stop() {
        let template = expand("fn ${1:name}() {\n    $0\n}");
        assert_eq!(template.text, "fn name() {\n    \n}");
        assert_eq!(ranges(&template), vec![3..7, 16..16]);
    }

    #[test]
    fn numbered_stops_sort_before_the_final_caret() {
        let template = expand("$2 ${1:one} $0");
        assert_eq!(template.text, " one ");
        assert_eq!(ranges(&template), vec![1..4, 0..0, 5..5]);
    }

    #[test]
    fn a_template_without_a_final_caret_ends_at_the_end() {
        let template = expand("plain");
        assert_eq!(template.text, "plain");
        assert_eq!(ranges(&template), vec![5..5]);
    }

    #[test]
    fn a_dollar_not_followed_by_a_stop_stays_literal() {
        let template = expand("cost $x and $$5");
        assert_eq!(template.text, "cost $x and $5");
        assert_eq!(ranges(&template), vec![14..14]);
    }

    #[test]
    fn a_choice_inserts_its_first_option_and_keeps_the_rest() {
        let template = expand("${1|let,const|}");
        assert_eq!(template.text, "let");
        assert_eq!(ranges(&template), vec![0..3, 3..3]);
        assert_eq!(template.stops[0].choices, vec!["let", "const"]);
        assert!(
            template.stops[1].choices.is_empty(),
            "the caret is not a choice"
        );
    }

    #[test]
    fn a_choice_can_hold_the_characters_that_separate_it() {
        let template = expand(r"${1|a\,b,c\|d|}");
        assert_eq!(template.text, "a,b");
        assert_eq!(template.stops[0].choices, vec!["a,b", "c|d"]);
    }

    #[test]
    fn an_unterminated_choice_stays_literal() {
        let template = expand("${1|let,const");
        assert_eq!(template.text, "${1|let,const");
        assert_eq!(ranges(&template), vec![13..13]);
    }
}
