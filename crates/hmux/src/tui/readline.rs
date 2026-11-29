use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use unicode_width::UnicodeWidthChar;

#[derive(Debug, Clone)]
pub struct TextBuffer {
    text: String,
    cursor_byte: usize,
    kill_ring: String,
    multiline: bool,
}

impl TextBuffer {
    pub fn new(multiline: bool) -> Self {
        Self {
            text: String::new(),
            cursor_byte: 0,
            kill_ring: String::new(),
            multiline,
        }
    }

    pub fn with_text(text: impl Into<String>, multiline: bool) -> Self {
        let mut s = text.into();
        if !multiline {
            s = s.replace(['\r', '\n'], " ");
        } else {
            s = s.replace('\r', "");
        }
        let end = s.len();
        Self {
            text: s,
            cursor_byte: end,
            kill_ring: String::new(),
            multiline,
        }
    }

    pub fn as_str(&self) -> &str {
        &self.text
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    pub fn cursor_byte(&self) -> usize {
        self.cursor_byte
    }

    pub fn set_text(&mut self, text: impl Into<String>) {
        let mut s = text.into();
        if !self.multiline {
            s = s.replace(['\r', '\n'], " ");
        } else {
            s = s.replace('\r', "");
        }
        self.cursor_byte = s.len();
        self.text = s;
    }

    pub fn clear(&mut self) {
        self.text.clear();
        self.cursor_byte = 0;
    }

    pub fn insert_char(&mut self, ch: char) {
        if !self.multiline && (ch == '\n' || ch == '\r') {
            return;
        }
        self.text.insert(self.cursor_byte, ch);
        self.cursor_byte += ch.len_utf8();
    }

    pub fn insert_str(&mut self, raw: &str) {
        let cleaned = if self.multiline {
            raw.replace("\r\n", "\n").replace('\r', "\n")
        } else {
            raw.replace(['\r', '\n'], " ")
        };
        if cleaned.is_empty() {
            return;
        }
        self.text.insert_str(self.cursor_byte, &cleaned);
        self.cursor_byte += cleaned.len();
    }

    fn prev_char_boundary(&self, idx: usize) -> Option<usize> {
        self.text[..idx].char_indices().last().map(|(i, _)| i)
    }

    fn next_char_boundary(&self, idx: usize) -> Option<usize> {
        let mut iter = self.text[idx..].char_indices();
        let _ = iter.next()?;
        match iter.next() {
            Some((offset, _)) => Some(idx + offset),
            None => Some(self.text.len()),
        }
    }

    fn is_word_char(ch: char) -> bool {
        ch.is_alphanumeric() || ch == '_'
    }

    fn prev_word_start(&self) -> usize {
        let prefix = &self.text[..self.cursor_byte];
        let mut chars: Vec<(usize, char)> = prefix.char_indices().collect();
        while let Some((_, ch)) = chars.last() {
            if Self::is_word_char(*ch) {
                break;
            }
            chars.pop();
        }
        while let Some((_, ch)) = chars.last() {
            if !Self::is_word_char(*ch) {
                break;
            }
            chars.pop();
        }
        chars.last().map(|(i, ch)| i + ch.len_utf8()).unwrap_or(0)
    }

    fn next_word_end(&self) -> usize {
        let suffix = &self.text[self.cursor_byte..];
        let mut iter = suffix.char_indices().peekable();
        while let Some(&(_, ch)) = iter.peek() {
            if Self::is_word_char(ch) {
                break;
            }
            iter.next();
        }
        while let Some(&(_, ch)) = iter.peek() {
            if !Self::is_word_char(ch) {
                break;
            }
            iter.next();
        }
        iter.peek()
            .map(|(offset, _)| self.cursor_byte + *offset)
            .unwrap_or(self.text.len())
    }

    fn line_start(&self) -> usize {
        self.text[..self.cursor_byte]
            .rfind('\n')
            .map(|i| i + 1)
            .unwrap_or(0)
    }

    fn line_end(&self) -> usize {
        self.text[self.cursor_byte..]
            .find('\n')
            .map(|off| self.cursor_byte + off)
            .unwrap_or(self.text.len())
    }

    pub fn move_up(&mut self) -> bool {
        if !self.multiline {
            return false;
        }
        let ls = self.line_start();
        if ls == 0 {
            return false;
        }
        let col_chars = self.text[ls..self.cursor_byte].chars().count();
        let prev_line_end = ls - 1;
        let prev_line_start = self.text[..prev_line_end]
            .rfind('\n')
            .map(|i| i + 1)
            .unwrap_or(0);
        let mut byte_idx = prev_line_start;
        for (idx, (_, _)) in self.text[prev_line_start..prev_line_end]
            .char_indices()
            .take(col_chars)
            .enumerate()
        {
            let _ = idx;
            if let Some(next) = self.next_char_boundary(byte_idx) {
                byte_idx = next;
            }
        }
        self.cursor_byte = byte_idx;
        true
    }

    pub fn move_down(&mut self) -> bool {
        if !self.multiline {
            return false;
        }
        let le = self.line_end();
        if le >= self.text.len() {
            return false;
        }
        let ls = self.line_start();
        let col_chars = self.text[ls..self.cursor_byte].chars().count();
        let next_line_start = le + 1;
        let next_line_end = self.text[next_line_start..]
            .find('\n')
            .map(|off| next_line_start + off)
            .unwrap_or(self.text.len());
        let mut byte_idx = next_line_start;
        for _ in self.text[next_line_start..next_line_end]
            .char_indices()
            .take(col_chars)
        {
            if let Some(next) = self.next_char_boundary(byte_idx) {
                byte_idx = next;
            }
        }
        self.cursor_byte = byte_idx;
        true
    }

    pub fn delete_backward_char(&mut self) {
        if let Some(prev) = self.prev_char_boundary(self.cursor_byte) {
            self.text.drain(prev..self.cursor_byte);
            self.cursor_byte = prev;
        }
    }

    pub fn delete_forward_char(&mut self) {
        if let Some(next) = self.next_char_boundary(self.cursor_byte) {
            self.text.drain(self.cursor_byte..next);
        }
    }

    pub fn kill_word_backward(&mut self) {
        let start = self.prev_word_start();
        if start < self.cursor_byte {
            self.kill_ring = self.text[start..self.cursor_byte].to_string();
            self.text.drain(start..self.cursor_byte);
            self.cursor_byte = start;
        }
    }

    pub fn kill_word_forward(&mut self) {
        let end = self.next_word_end();
        if end > self.cursor_byte {
            self.kill_ring = self.text[self.cursor_byte..end].to_string();
            self.text.drain(self.cursor_byte..end);
        }
    }

    pub fn kill_to_line_end(&mut self) {
        let le = self.line_end();
        if self.cursor_byte < le {
            self.kill_ring = self.text[self.cursor_byte..le].to_string();
            self.text.drain(self.cursor_byte..le);
        } else if self.multiline && self.cursor_byte < self.text.len() {
            self.kill_ring = "\n".to_string();
            self.text.drain(self.cursor_byte..self.cursor_byte + 1);
        }
    }

    pub fn kill_to_line_start(&mut self) {
        let ls = self.line_start();
        if ls < self.cursor_byte {
            self.kill_ring = self.text[ls..self.cursor_byte].to_string();
            self.text.drain(ls..self.cursor_byte);
            self.cursor_byte = ls;
        }
    }

    pub fn yank(&mut self) {
        if !self.kill_ring.is_empty() {
            let clip = self.kill_ring.clone();
            self.insert_str(&clip);
        }
    }

    pub fn transpose_chars(&mut self) {
        let ls = self.line_start();
        let le = self.line_end();
        if self.cursor_byte == ls {
            return;
        }
        let chars_in_line: Vec<(usize, char)> = self.text[ls..le].char_indices().collect();
        if chars_in_line.len() < 2 {
            return;
        }
        // If at end of line, swap last two chars; otherwise swap char before cursor and char at cursor.
        let right_idx = if self.cursor_byte == le {
            chars_in_line.len() - 1
        } else {
            chars_in_line
                .iter()
                .position(|(off, _)| ls + *off == self.cursor_byte)
                .unwrap_or(chars_in_line.len() - 1)
        };
        if right_idx == 0 {
            return;
        }
        let left_idx = right_idx - 1;
        let left_start = ls + chars_in_line[left_idx].0;
        let left_ch = chars_in_line[left_idx].1;
        let right_start = ls + chars_in_line[right_idx].0;
        let right_ch = chars_in_line[right_idx].1;
        let right_end = right_start + right_ch.len_utf8();

        let swapped = format!("{right_ch}{left_ch}");
        self.text.replace_range(left_start..right_end, &swapped);
        self.cursor_byte = right_end;
    }

    /// Handle a key event using Emacs Readline + standard cursor navigation.
    /// Returns `true` if the event mutated or navigated inside the buffer.
    pub fn handle_key(&mut self, key: KeyEvent) -> bool {
        let mods = key.modifiers;
        let ctrl_only = mods == KeyModifiers::CONTROL;
        let alt_only = mods == KeyModifiers::ALT;
        let no_mod = mods.is_empty() || mods == KeyModifiers::SHIFT;

        match key.code {
            KeyCode::Char(c) if ctrl_only => match c.to_ascii_lowercase() {
                'a' => {
                    self.cursor_byte = self.line_start();
                    true
                }
                'e' => {
                    self.cursor_byte = self.line_end();
                    true
                }
                'f' => {
                    if let Some(next) = self.next_char_boundary(self.cursor_byte) {
                        self.cursor_byte = next;
                    }
                    true
                }
                'b' => {
                    if let Some(prev) = self.prev_char_boundary(self.cursor_byte) {
                        self.cursor_byte = prev;
                    }
                    true
                }
                'd' => {
                    self.delete_forward_char();
                    true
                }
                'h' => {
                    self.delete_backward_char();
                    true
                }
                'k' => {
                    self.kill_to_line_end();
                    true
                }
                'u' => {
                    self.kill_to_line_start();
                    true
                }
                'w' => {
                    self.kill_word_backward();
                    true
                }
                'y' => {
                    self.yank();
                    true
                }
                't' => {
                    self.transpose_chars();
                    true
                }
                'j' if self.multiline => {
                    self.insert_char('\n');
                    true
                }
                _ => false,
            },
            KeyCode::Char(c) if alt_only => match c.to_ascii_lowercase() {
                'f' => {
                    self.cursor_byte = self.next_word_end();
                    true
                }
                'b' => {
                    self.cursor_byte = self.prev_word_start();
                    true
                }
                'd' => {
                    self.kill_word_forward();
                    true
                }
                _ => false,
            },
            KeyCode::Backspace if alt_only => {
                self.kill_word_backward();
                true
            }
            KeyCode::Backspace if no_mod => {
                self.delete_backward_char();
                true
            }
            KeyCode::Delete if no_mod => {
                self.delete_forward_char();
                true
            }
            KeyCode::Left if no_mod => {
                if let Some(prev) = self.prev_char_boundary(self.cursor_byte) {
                    self.cursor_byte = prev;
                }
                true
            }
            KeyCode::Right if no_mod => {
                if let Some(next) = self.next_char_boundary(self.cursor_byte) {
                    self.cursor_byte = next;
                }
                true
            }
            KeyCode::Home if no_mod => {
                self.cursor_byte = self.line_start();
                true
            }
            KeyCode::End if no_mod => {
                self.cursor_byte = self.line_end();
                true
            }
            KeyCode::Up if no_mod => self.move_up(),
            KeyCode::Down if no_mod => self.move_down(),
            KeyCode::Enter if self.multiline && mods == KeyModifiers::SHIFT => {
                self.insert_char('\n');
                true
            }
            KeyCode::Char(c) if no_mod => {
                self.insert_char(c);
                true
            }
            _ => false,
        }
    }

    /// Wrap multiline text into visual rows fitting `wrap_width` terminal columns
    /// and return `(lines, (cursor_row, cursor_col))`.
    pub fn visual_lines(&self, wrap_width: usize) -> (Vec<String>, (usize, usize)) {
        let max_w = wrap_width.max(1);
        let mut lines = Vec::new();
        let mut current = String::new();
        let mut current_w = 0usize;
        let mut cursor_pos: Option<(usize, usize)> = None;

        for (byte_idx, ch) in self.text.char_indices() {
            if byte_idx == self.cursor_byte && cursor_pos.is_none() {
                cursor_pos = Some((lines.len(), current_w));
            }
            if ch == '\n' {
                lines.push(std::mem::take(&mut current));
                current_w = 0;
                continue;
            }
            let ch_w = UnicodeWidthChar::width(ch).unwrap_or(0);
            if current_w + ch_w > max_w && current_w > 0 {
                lines.push(std::mem::take(&mut current));
                current_w = 0;
                if byte_idx == self.cursor_byte {
                    cursor_pos = Some((lines.len(), 0));
                }
            }
            current.push(ch);
            current_w += ch_w;
        }

        if cursor_pos.is_none() {
            cursor_pos = Some((lines.len(), current_w));
        }
        lines.push(current);

        let pos = cursor_pos.unwrap_or((0, 0));
        (lines, pos)
    }

    /// Compute a horizontally scrolled single-line view for narrow single-line inputs.
    pub fn single_line_view(&self, max_width: usize) -> (String, usize) {
        let w = max_width.max(1);
        let mut prefix_w = 0usize;
        for (idx, ch) in self.text.char_indices() {
            if idx >= self.cursor_byte {
                break;
            }
            prefix_w += UnicodeWidthChar::width(ch).unwrap_or(0);
        }

        let scroll_start_col = if prefix_w >= w {
            prefix_w - w + 1
        } else {
            0
        };

        let mut visible = String::new();
        let mut col = 0usize;
        let mut out_w = 0usize;
        for ch in self.text.chars() {
            if ch == '\n' || ch == '\r' {
                continue;
            }
            let ch_w = UnicodeWidthChar::width(ch).unwrap_or(0);
            if col + ch_w <= scroll_start_col {
                col += ch_w;
                continue;
            }
            if out_w + ch_w > w {
                break;
            }
            visible.push(ch);
            out_w += ch_w;
            col += ch_w;
        }

        let cursor_col = prefix_w.saturating_sub(scroll_start_col).min(w.saturating_sub(1));
        (visible, cursor_col)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(code: KeyCode, modifiers: KeyModifiers) -> KeyEvent {
        KeyEvent::new(code, modifiers)
    }

    #[test]
    fn emacs_readline_editing_and_kill_ring() {
        let mut buf = TextBuffer::new(true);
        buf.insert_str("hello world");
        assert_eq!(buf.as_str(), "hello world");

        // Ctrl+A moves to start, Alt+F moves after "hello"
        assert!(buf.handle_key(key(KeyCode::Char('a'), KeyModifiers::CONTROL)));
        assert_eq!(buf.cursor_byte(), 0);
        assert!(buf.handle_key(key(KeyCode::Char('f'), KeyModifiers::ALT)));
        assert_eq!(buf.cursor_byte(), 5);

        // Ctrl+K kills " world" to kill ring, Ctrl+E / Ctrl+Y yanks it back
        assert!(buf.handle_key(key(KeyCode::Char('k'), KeyModifiers::CONTROL)));
        assert_eq!(buf.as_str(), "hello");
        assert!(buf.handle_key(key(KeyCode::Char('y'), KeyModifiers::CONTROL)));
        assert_eq!(buf.as_str(), "hello world");

        // Ctrl+W kills backward word "world"
        assert!(buf.handle_key(key(KeyCode::Char('w'), KeyModifiers::CONTROL)));
        assert_eq!(buf.as_str(), "hello ");

        // Ctrl+U kills to start of line
        assert!(buf.handle_key(key(KeyCode::Char('u'), KeyModifiers::CONTROL)));
        assert_eq!(buf.as_str(), "");
        assert!(buf.handle_key(key(KeyCode::Char('y'), KeyModifiers::CONTROL)));
        assert_eq!(buf.as_str(), "hello ");

        // Ctrl+T transpose
        let mut tbuf = TextBuffer::with_text("ab", false);
        assert!(tbuf.handle_key(key(KeyCode::Char('t'), KeyModifiers::CONTROL)));
        assert_eq!(tbuf.as_str(), "ba");
    }

    #[test]
    fn cjk_multiline_visual_cursor_wrapping() {
        let mut buf = TextBuffer::with_text("你好世界abc", true);
        // Move left 3 chars (before 'a')
        buf.handle_key(key(KeyCode::Left, KeyModifiers::NONE));
        buf.handle_key(key(KeyCode::Left, KeyModifiers::NONE));
        buf.handle_key(key(KeyCode::Left, KeyModifiers::NONE));

        let (lines, (row, col)) = buf.visual_lines(6);
        assert_eq!(lines, vec!["你好世", "界abc"]);
        assert_eq!((row, col), (1, 2));
    }
}
