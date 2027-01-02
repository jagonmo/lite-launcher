//! On-screen keyboard state, for typing with a controller or a finger.

use super::Dir;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Key {
    Char(char),
    Shift,
    Symbols,
    Space,
    Delete,
    /// Shows or hides what was typed.
    Show,
    Done,
}

/// Longest WPA passphrase.
const MAX_LEN: usize = 63;

const LETTERS: [&str; 4] = ["1234567890", "qwertyuiop", "asdfghjkl_", "zxcvbnm,.-"];
const SYMBOLS: [&str; 4] = ["1234567890", "!@#$%^&*()", "-_=+[]{}\\|", ";:'\"<>?/`~"];
const LAST: [Key; 6] = [
    Key::Shift,
    Key::Symbols,
    Key::Space,
    Key::Delete,
    Key::Show,
    Key::Done,
];

#[derive(Default)]
pub struct Keyboard {
    pub text: String,
    /// Row and column of the highlighted key.
    pub at: (usize, usize),
    pub shift: bool,
    pub symbols: bool,
    pub show: bool,
}

impl Keyboard {
    pub fn rows(&self) -> Vec<Vec<Key>> {
        let chars = if self.symbols { SYMBOLS } else { LETTERS };
        let mut rows: Vec<Vec<Key>> = chars
            .iter()
            .map(|r| {
                r.chars()
                    .map(|c| {
                        Key::Char(if self.shift {
                            c.to_ascii_uppercase()
                        } else {
                            c
                        })
                    })
                    .collect()
            })
            .collect();
        rows.push(LAST.to_vec());
        rows
    }

    pub fn step(&mut self, d: Dir) {
        let rows = self.rows();
        let (mut r, mut c) = self.at;
        let last = rows.len() - 1;
        // The last row has fewer, wider keys: keep the horizontal position when changing rows.
        let remap = |c: usize, from: usize, to: usize| ((2 * c + 1) * to) / (2 * from);
        match d {
            Dir::Left => c = (c + rows[r].len() - 1) % rows[r].len(),
            Dir::Right => c = (c + 1) % rows[r].len(),
            Dir::Up if r > 0 => {
                c = remap(c, rows[r].len(), rows[r - 1].len());
                r -= 1;
            }
            Dir::Down if r < last => {
                c = remap(c, rows[r].len(), rows[r + 1].len());
                r += 1;
            }
            _ => {}
        }
        self.at = (r, c);
    }

    pub fn type_str(&mut self, s: &str) {
        for ch in s.chars().filter(|c| !c.is_control()) {
            if self.text.chars().count() < MAX_LEN {
                self.text.push(ch);
            }
        }
    }

    pub fn delete(&mut self) {
        self.text.pop();
    }

    /// Presses the highlighted key. Returns true for "done".
    pub fn press(&mut self) -> bool {
        match self.rows()[self.at.0][self.at.1] {
            Key::Char(c) => self.type_str(c.encode_utf8(&mut [0; 4])),
            Key::Shift => self.shift = !self.shift,
            Key::Symbols => self.symbols = !self.symbols,
            Key::Space => self.type_str(" "),
            Key::Delete => self.delete(),
            Key::Show => self.show = !self.show,
            Key::Done => return true,
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing() {
        let mut k = Keyboard {
            at: (1, 0),
            ..Default::default()
        };
        assert!(!k.press());
        k.shift = true;
        k.press();
        assert_eq!(k.text, "qQ");
        k.delete();
        assert_eq!(k.text, "q");
        k.at = (4, 5);
        assert!(k.press());
    }

    #[test]
    fn moving_between_rows_of_different_width() {
        let mut k = Keyboard {
            at: (3, 9),
            ..Default::default()
        };
        k.step(Dir::Down);
        assert_eq!(k.at, (4, 5));
        k.step(Dir::Up);
        assert_eq!(k.at, (3, 9));
        k.step(Dir::Right);
        assert_eq!(k.at, (3, 0));
    }
}
