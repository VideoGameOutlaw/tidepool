//! The cell buffer: a grid of characters with foreground and background
//! colours.  The pool and the panels all draw into one [`Screen`].

use crate::colour::Rgb;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cell {
    pub ch: char,
    pub fg: Rgb,
    pub bg: Rgb,
}

impl Cell {
    pub const fn new(ch: char, fg: Rgb, bg: Rgb) -> Self {
        Self { ch, fg, bg }
    }
}

impl Default for Cell {
    fn default() -> Self {
        Self {
            ch: ' ',
            fg: Rgb::new(200, 220, 220),
            bg: Rgb::new(8, 18, 26),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: usize,
    pub y: usize,
    pub w: usize,
    pub h: usize,
}

impl Rect {
    pub const fn new(x: usize, y: usize, w: usize, h: usize) -> Self {
        Self { x, y, w, h }
    }

    pub fn right(&self) -> usize {
        self.x + self.w
    }

    pub fn bottom(&self) -> usize {
        self.y + self.h
    }

    pub fn inset(&self, dx: usize, dy: usize) -> Self {
        let w = self.w.saturating_sub(dx * 2);
        let h = self.h.saturating_sub(dy * 2);
        Self::new(self.x + dx, self.y + dy, w, h)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Screen {
    pub width: usize,
    pub height: usize,
    pub cells: Vec<Cell>,
}

impl Screen {
    pub fn new(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            cells: vec![Cell::default(); width * height],
        }
    }

    pub fn clear(&mut self, fg: Rgb, bg: Rgb) {
        for cell in &mut self.cells {
            *cell = Cell { ch: ' ', fg, bg };
        }
    }

    pub fn set(&mut self, x: usize, y: usize, ch: char, fg: Rgb, bg: Rgb) {
        if x < self.width && y < self.height {
            self.cells[y * self.width + x] = Cell { ch, fg, bg };
        }
    }

    pub fn put(&mut self, x: usize, y: usize, cell: Cell) {
        if x < self.width && y < self.height {
            self.cells[y * self.width + x] = cell;
        }
    }

    pub fn get(&self, x: usize, y: usize) -> Option<&Cell> {
        (x < self.width && y < self.height).then(|| &self.cells[y * self.width + x])
    }

    pub fn put_str(&mut self, x: usize, y: usize, text: &str, fg: Rgb, bg: Option<Rgb>) {
        for (i, ch) in text.chars().enumerate() {
            let cx = x + i;
            if cx >= self.width || y >= self.height {
                break;
            }
            let cell = &mut self.cells[y * self.width + cx];
            cell.ch = ch;
            cell.fg = fg;
            if let Some(bg) = bg {
                cell.bg = bg;
            }
        }
    }

    pub fn put_str_clipped(
        &mut self,
        x: usize,
        y: usize,
        max_width: usize,
        text: &str,
        fg: Rgb,
        bg: Option<Rgb>,
    ) {
        let clipped: String = text.chars().take(max_width).collect();
        self.put_str(x, y, &clipped, fg, bg);
    }

    pub fn fill_rect(&mut self, rect: Rect, ch: char, fg: Rgb, bg: Rgb) {
        let x_end = rect.right().min(self.width);
        let y_end = rect.bottom().min(self.height);
        for y in rect.y..y_end {
            for x in rect.x..x_end {
                self.cells[y * self.width + x] = Cell { ch, fg, bg };
            }
        }
    }

    pub fn draw_box(&mut self, rect: Rect, fg: Rgb, bg: Rgb) {
        if rect.w < 2 || rect.h < 2 {
            return;
        }
        let x1 = rect.right() - 1;
        let y1 = rect.bottom() - 1;
        for x in rect.x..=x1 {
            self.set(x, rect.y, '─', fg, bg);
            self.set(x, y1, '─', fg, bg);
        }
        for y in rect.y..=y1 {
            self.set(rect.x, y, '│', fg, bg);
            self.set(x1, y, '│', fg, bg);
        }
        self.set(rect.x, rect.y, '╭', fg, bg);
        self.set(x1, rect.y, '╮', fg, bg);
        self.set(rect.x, y1, '╰', fg, bg);
        self.set(x1, y1, '╯', fg, bg);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_outside_the_screen_are_ignored() {
        let mut screen = Screen::new(10, 4);
        let before = screen.clone();
        screen.set(99, 0, '!', Rgb::default(), Rgb::default());
        screen.put(0, 99, Cell::default());
        screen.fill_rect(Rect::new(9, 9, 50, 50), 'x', Rgb::default(), Rgb::default());
        screen.put_str(0, 7, "below", Rgb::default(), None);
        assert_eq!(screen, before);
        screen.put_str(8, 0, "abcdef", Rgb::default(), None);
        assert_eq!(screen.get(9, 0).unwrap().ch, 'b');
        assert!(screen.get(10, 0).is_none());
    }

    #[test]
    fn text_keeps_the_background_unless_told() {
        let mut screen = Screen::new(3, 1);
        let blue = Rgb::new(0, 0, 99);
        screen.clear(Rgb::default(), blue);
        screen.put_str(0, 0, "ab", Rgb::new(1, 1, 1), None);
        screen.put_str(1, 0, "c", Rgb::new(1, 1, 1), Some(Rgb::default()));
        assert_eq!(screen.get(0, 0).unwrap().bg, blue);
        assert_eq!(screen.get(1, 0).unwrap().bg, Rgb::default());
    }
}
