//! The text fields: the text a box takes from the keyboard. A field has its text, whether the text is selected (the
//! next typed text then replaces it), its length limit and the characters it allows. The crafting search, the request's
//! two numbers and the group's name and multiplier are all of them. The keyboard's own part (which keys type text) is
//! `typed_chars`.

use winit::keyboard::ModifiersState;

use crate::crafting;

/// Which characters a field takes: any (not control characters), digits, digits and one point, or a whole number:
/// digits, and a minus sign only as the first character.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Allowed {
    Any,
    Digits,
    DigitsAndPoint,
    Signed,
}

/// How a field's limit counts its text: in characters, or in bytes (a group's name is at most 200 bytes).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Count {
    Chars,
    Bytes,
}

/// A text field's state: its text, whether it is selected, and what it takes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextField {
    pub text: String,
    /// Whether the whole text is selected: the next typed character replaces it, and Backspace clears it.
    pub selected: bool,
    /// The most the text may hold, counted as `count` says.
    pub max: usize,
    pub count: Count,
    pub allowed: Allowed,
}

impl TextField {
    /// A field holding `text` (kept whole, even past its limit), not selected.
    pub fn with_text(text: String, max: usize, count: Count, allowed: Allowed) -> Self {
        Self { text, selected: false, max, count, allowed }
    }

    /// The keyboard goes into the field with its text selected (a click on it).
    pub fn focus(&mut self) {
        self.selected = true;
    }

    /// Types `typed` into the field: its characters that are allowed and not control characters, up to its limit. A
    /// selected text is replaced by the first one. Nothing is typed when no character is allowed, and then the
    /// selection stays. True when the text changed.
    pub fn type_text(&mut self, typed: &str) -> bool {
        let mut next = if self.selected { String::new() } else { self.text.clone() };
        let mut accepted = false;
        for c in typed.chars().filter(|c| !c.is_control()) {
            if !self.allows(c, &next) || self.measure(&next) + self.unit(c) > self.max {
                continue;
            }
            next.push(c);
            accepted = true;
        }
        if !accepted {
            return false;
        }
        let changed = next != self.text;
        self.text = next;
        self.selected = false;
        changed
    }

    /// Takes the last character off the text, or clears a selected text. True when the text changed.
    pub fn backspace(&mut self) -> bool {
        if self.selected {
            self.selected = false;
            let changed = !self.text.is_empty();
            self.text.clear();
            return changed;
        }
        self.text.pop().is_some()
    }

    /// Whether `c` may follow `text` in the field: digits, or a point when `text` has none yet, or any.
    fn allows(&self, c: char, text: &str) -> bool {
        match self.allowed {
            Allowed::Any => true,
            Allowed::Digits => c.is_ascii_digit(),
            Allowed::DigitsAndPoint => c.is_ascii_digit() || (c == '.' && !text.contains('.')),
            Allowed::Signed => c.is_ascii_digit() || (c == '-' && text.is_empty()),
        }
    }

    /// The length of `text` in the field's count.
    fn measure(&self, text: &str) -> usize {
        match self.count {
            Count::Chars => text.chars().count(),
            Count::Bytes => text.len(),
        }
    }

    /// How much one character adds to the length in the field's count: a character, or its bytes.
    fn unit(&self, c: char) -> usize {
        match self.count {
            Count::Chars => 1,
            Count::Bytes => c.len_utf8(),
        }
    }
}

/// The text a key press types: none while Ctrl, Alt or Super is held (the press is still the field's).
pub fn typed_chars(text: Option<&str>, held: ModifiersState) -> Option<&str> {
    if held.intersects(ModifiersState::CONTROL | ModifiersState::ALT | ModifiersState::SUPER) { None } else { text }
}

/// The search text with what was typed added: its characters that aren't control characters, up to the most a
/// search takes (`crafting::SEARCH_MAX`). What is already there is kept.
pub fn with_typed(text: &str, typed: &str) -> String {
    let mut field = TextField::with_text(text.to_string(), crafting::SEARCH_MAX, Count::Chars, Allowed::Any);
    field.type_text(typed);
    field.text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn digits(text: &str, max: usize) -> TextField {
        TextField::with_text(text.into(), max, Count::Chars, Allowed::Digits)
    }

    #[test]
    fn a_number_field_takes_digits_only_up_to_its_limit() {
        let mut f = digits("", 9);
        assert!(f.type_text("12a3"));
        assert_eq!(f.text, "123", "a letter is not typed");
        f.type_text("4567890123");
        assert_eq!(f.text, "123456789", "at most nine");
    }

    #[test]
    fn a_whole_number_takes_digits_and_a_minus_sign_only_first() {
        let mut f = TextField::with_text(String::new(), 5, Count::Chars, Allowed::Signed);
        f.type_text("-1a2-3");
        assert_eq!(f.text, "-123", "a minus sign only as the first character, and no letters");
        f.type_text("4567");
        assert_eq!(f.text, "-1234", "five characters at most, the sign included");
    }

    #[test]
    fn a_selected_text_is_replaced_by_the_first_typed_character() {
        let mut f = digits("inf", 9);
        f.focus();
        f.type_text("7");
        assert_eq!(f.text, "7", "the first key replaces the selection");
        assert!(!f.selected, "and the selection is gone");
        f.type_text("8");
        assert_eq!(f.text, "78");
    }

    #[test]
    fn a_rejected_key_keeps_the_selection() {
        let mut f = digits("50", 9);
        f.focus();
        assert!(!f.type_text("e"), "a letter in a number field changes nothing");
        assert!(f.selected && f.text == "50", "the text stays selected");
    }

    #[test]
    fn backspace_clears_a_selection_and_takes_one_character_otherwise() {
        let mut f = digits("120", 9);
        f.focus();
        assert!(f.backspace());
        assert_eq!(f.text, "", "the selection goes at once");
        f.type_text("45");
        assert!(f.backspace());
        assert_eq!(f.text, "4");
        let mut empty = digits("", 9);
        assert!(!empty.backspace(), "nothing to take off");
    }

    #[test]
    fn a_multiplier_takes_one_point_and_digits_up_to_six_characters() {
        let mut f = TextField::with_text(String::new(), 6, Count::Chars, Allowed::DigitsAndPoint);
        f.type_text("1.5.2");
        assert_eq!(f.text, "1.52", "a second point is not typed");
        f.type_text("3456");
        assert_eq!(f.text, "1.5234", "six characters at most");
    }

    #[test]
    fn a_name_is_at_most_200_bytes_not_characters() {
        let mut f = TextField::with_text(String::new(), 200, Count::Bytes, Allowed::Any);
        // "é" is two bytes: 100 of them are the limit.
        f.type_text(&"é".repeat(150));
        assert_eq!(f.text.len(), 200, "the limit counts bytes");
        assert_eq!(f.text.chars().count(), 100);
    }

    #[test]
    fn control_characters_are_never_typed() {
        let mut f = TextField::with_text(String::new(), 10, Count::Chars, Allowed::Any);
        f.type_text("ar\u{7}");
        assert_eq!(f.text, "ar");
    }

    #[test]
    fn the_search_adds_typed_text_without_control_characters_and_up_to_the_limit() {
        assert_eq!(with_typed("ge", "ar\u{7}"), "gear", "a bell is not a character");
        assert_eq!(with_typed("", "\u{8}"), "", "nothing typed: nothing added");
        let long = "x".repeat(crafting::SEARCH_MAX - 1);
        assert_eq!(with_typed(&long, "yz").chars().count(), crafting::SEARCH_MAX, "at most the limit");
        assert_eq!(with_typed(&"x".repeat(crafting::SEARCH_MAX), "y").len(), crafting::SEARCH_MAX);
    }

    #[test]
    fn typed_text_is_not_read_with_ctrl_alt_or_super_held() {
        assert_eq!(typed_chars(Some("e"), ModifiersState::empty()), Some("e"));
        assert_eq!(typed_chars(Some("e"), ModifiersState::SHIFT), Some("e"), "shift types capitals");
        assert_eq!(typed_chars(Some("e"), ModifiersState::CONTROL), None);
        assert_eq!(typed_chars(Some("e"), ModifiersState::ALT), None);
        assert_eq!(typed_chars(Some("e"), ModifiersState::SUPER), None);
    }
}
