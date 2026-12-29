//! Texts from outside that people get to see.

/// Whether a character does nothing but show itself. Control characters can
/// rewrite the screen, and direction marks can reorder a line.
#[must_use]
pub fn is_visible(character: char) -> bool {
    let hidden = matches!(
        character,
        '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
    );
    !hidden && !character.is_control()
}

/// The same text for a terminal. Everything that could control it is replaced,
/// except for line breaks.
#[must_use]
pub fn printable(text: &str) -> String {
    let safe = |c: char| {
        if c == '\n' || is_visible(c) {
            c
        } else {
            '\u{fffd}'
        }
    };
    text.chars().map(safe).collect()
}

/// A short text from outside within a sentence. It stays on its line.
#[must_use]
pub fn quoted(text: &str) -> String {
    let short: String = text.chars().take(100).collect();
    printable(&short.escape_debug().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_cannot_control_the_terminal() {
        assert_eq!(printable("a\u{1b}[2Jb\r\nc"), "a\u{fffd}[2Jb\u{fffd}\nc");
        assert_eq!(printable("a\u{202e}b"), "a\u{fffd}b");
        assert_eq!(printable("Größe 1 µm"), "Größe 1 µm");
    }

    #[test]
    fn a_quoted_text_cannot_start_a_line() {
        let text = quoted("x\u{1b}[2J\nImage     signed");
        assert!(text.chars().all(is_visible));
        assert_eq!(quoted(&"x".repeat(1000)).len(), 100);
    }
}
