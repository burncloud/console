//! Shared native surfaces. All coordinates and widths are terminal cells.
//! The shell reserves a top rail and a command guide. Only shortcut hints
//! are split for display. The 6 × 8 logo glyphs use two pixels per cell.
use ratatui::{
    backend::Backend,
    layout::{Alignment, Rect},
    style::{Color, Modifier, Style},
    widgets::{Block, Paragraph},
    Frame,
};
use unicode_width::UnicodeWidthStr;

pub(crate) const BASE: Color = Color::Rgb(16, 16, 17);
pub(crate) const PANEL: Color = Color::Rgb(26, 26, 28);
pub(crate) const LIFT: Color = Color::Rgb(37, 37, 40);
pub(crate) const PICK: Color = Color::Rgb(52, 41, 34);
pub(crate) const INK: Color = Color::Rgb(237, 236, 233);
pub(crate) const SOFT: Color = Color::Rgb(170, 169, 173);
pub(crate) const DIM: Color = Color::Rgb(141, 140, 147);
pub(crate) const ORANGE: Color = Color::Rgb(255, 178, 113);
pub(crate) const GREEN: Color = Color::Rgb(155, 211, 170);
pub(crate) const BLUE: Color = Color::Rgb(143, 191, 235);
pub(crate) const RED: Color = Color::Rgb(255, 139, 130);

pub(crate) fn fg(c: Color) -> Style {
    Style::default().fg(c)
}
pub(crate) fn strong(c: Color) -> Style {
    fg(c).add_modifier(Modifier::BOLD)
}
pub(crate) fn size(t: &str) -> u16 {
    t.width().try_into().unwrap_or(u16::MAX)
}

pub(crate) fn rect(area: Rect, x: u16, y: u16, w: u16, h: u16) -> Rect {
    Rect::new(
        area.x + x.min(area.width),
        area.y + y.min(area.height),
        w.min(area.width.saturating_sub(x)),
        h.min(area.height.saturating_sub(y)),
    )
}
pub(crate) fn row(r: Rect, y: u16) -> Rect {
    rect(r, 0, y, r.width, 1)
}
pub(crate) fn center(r: Rect, w: u16, h: u16) -> Rect {
    rect(
        r,
        r.width.saturating_sub(w) / 2,
        r.height.saturating_sub(h) / 2,
        w,
        h,
    )
}
pub(crate) fn paint<B: Backend>(f: &mut Frame<'_, B>, r: Rect, c: Color) {
    f.render_widget(Block::default().style(fg(INK).bg(c)), r);
}
pub(crate) fn put<B: Backend>(
    f: &mut Frame<'_, B>,
    r: Rect,
    text: &str,
    style: Style,
    right: bool,
) {
    if r.width == 0 || r.height == 0 {
        return;
    }
    let n = size(text).min(r.width);
    if n == 0 {
        return;
    }
    let r = rect(r, if right { r.width - n } else { 0 }, 0, n, 1);
    let align = if right {
        Alignment::Right
    } else {
        Alignment::Left
    };
    f.render_widget(
        Paragraph::new(text).style(style).alignment(align),
        row(r, 0),
    );
}
pub(crate) fn at<B: Backend>(
    f: &mut Frame<'_, B>,
    r: Rect,
    x: u16,
    y: u16,
    text: &str,
    style: Style,
) {
    put(f, rect(r, x, y, r.width, 1), text, style, false);
}
pub(crate) fn end<B: Backend>(f: &mut Frame<'_, B>, r: Rect, y: u16, text: &str, style: Style) {
    put(f, row(r, y), text, style, true);
}

pub(crate) fn viewport<B: Backend>(f: &mut Frame<'_, B>) -> Option<Rect> {
    let s = f.size();
    paint(f, s, BASE);
    if s.width < 80 || s.height < 20 {
        let hint = center(s, 36, 3);
        at(f, hint, 0, 0, "BurnCloud   80 × 20", strong(ORANGE));
        at(f, hint, 0, 2, "请放大终端 / Enlarge terminal", fg(INK));
        return None;
    }
    Some(center(s, s.width.min(152), s.height.min(52)))
}

pub(crate) fn shell<B: Backend>(
    f: &mut Frame<'_, B>,
    r: Rect,
    title: &str,
    right: &str,
    hints: &str,
) -> Rect {
    let space = if r.width >= 94 { 2 } else { 1 };
    let bar = rect(r, space, 0, r.width - 2 * space, r.height);
    paint(f, row(r, 0), PANEL);
    at(f, bar, 0, 0, "▐", strong(ORANGE));
    at(f, bar, 3, 0, "burn", strong(SOFT));
    at(f, bar, 7, 0, "cloud", strong(INK));
    at(f, bar, 14, 0, "/", fg(DIM));
    at(f, bar, 17, 0, title, fg(INK));
    end(f, bar, 0, right, fg(SOFT));
    let y = r.height - 1;
    paint(f, row(r, y), PANEL);
    commands(f, row(bar, y), hints);
    rect(bar, 0, 1, bar.width, r.height - 2)
}

pub(crate) fn commands<B: Backend>(f: &mut Frame<'_, B>, r: Rect, hints: &str) {
    let count = hints.split("   ").count();
    let gap = if usize::from(size(hints)) + count.saturating_sub(1) * 2 <= usize::from(r.width) {
        5
    } else if size(hints) <= r.width {
        3
    } else {
        1
    };
    let mut x = 0;
    for part in hints.split("   ") {
        let name = part.split_once(' ').map_or(part, |p| p.0);
        at(f, r, x, 0, name, fg(INK));
        at(f, r, x + size(name), 0, &part[name.len()..], fg(SOFT));
        x += size(part) + gap;
    }
}

const GLYPHS: [[u8; 8]; 9] = [
    [48, 48, 62, 51, 51, 51, 51, 62],
    [0, 0, 51, 51, 51, 51, 51, 31],
    [0, 0, 55, 60, 48, 48, 48, 48],
    [0, 0, 62, 51, 51, 51, 51, 51],
    [0, 0, 31, 48, 48, 48, 48, 31],
    [48, 48, 48, 48, 48, 48, 48, 30],
    [0, 0, 30, 51, 51, 51, 51, 30],
    [0, 0, 51, 51, 51, 51, 51, 31],
    [3, 3, 31, 51, 51, 51, 51, 31],
];
fn logo<B: Backend>(f: &mut Frame<'_, B>, r: Rect) {
    let stripe = center(r, 62, 4);
    for (i, g) in (0_u16..).zip(GLYPHS) {
        for y in 0_u16..4 {
            let top = g[usize::from(y) * 2];
            let bottom = g[usize::from(y) * 2 + 1];
            let pixels: String = (0..6)
                .rev()
                .map(|x| {
                    let pair = (((top >> x) & 1) << 1) | ((bottom >> x) & 1);
                    [' ', '▄', '▀', '█'][usize::from(pair)]
                })
                .collect();
            at(
                f,
                stripe,
                7 * i,
                y,
                &pixels,
                fg(if i < 4 { ORANGE } else { INK }),
            );
        }
    }
}

pub(crate) struct SignIn<'a> {
    pub title: &'a str,
    pub user: &'a str,
    pub password: &'a str,
    pub password_focus: bool,
    pub submit: &'a str,
    pub alternate: &'a str,
    pub note: [&'a str; 3],
    pub notice: &'a str,
    pub zh: bool,
}

impl SignIn<'_> {
    pub(crate) fn draw<B: Backend>(&self, f: &mut Frame<'_, B>, area: Rect) {
        let roomy = area.height >= 24;
        let gap = if roomy { 2 } else { 1 };
        let h = if roomy { 22 } else { 18 };
        let logo_top = u16::from(area.height < 20);
        let box_area = center(area, 70, h);
        logo(f, rect(box_area, 0, logo_top, box_area.width, 4));
        let body = rect(
            box_area,
            0,
            4 + gap + logo_top,
            box_area.width,
            if roomy { 10 } else { 9 - logo_top },
        );
        paint(f, body, PANEL);
        let inset = rect(body, 3, 0, body.width - 6, body.height);
        at(f, inset, 0, 1, self.title, strong(INK));
        let labels = if self.zh {
            ["账号", "密码"]
        } else {
            ["Username", "Password"]
        };
        for (idx, (name, val)) in (0_u16..).zip(labels.into_iter().zip([self.user, self.password]))
        {
            let focus = self.password_focus == (idx == 1);
            let y = 3 - logo_top + idx * 2;
            let field = rect(body, 1, y, body.width - 2, 1);
            paint(f, field, if focus { LIFT } else { PANEL });
            if focus {
                at(f, field, 0, 0, "▏", fg(ORANGE));
            }
            at(f, inset, 0, y, name, fg(if focus { ORANGE } else { SOFT }));
            at(f, inset, 11, y, val, fg(INK));
            if focus {
                at(f, inset, 11 + size(val), y, "▎", strong(ORANGE));
            } else if val.is_empty() {
                at(f, inset, 11, y, "–", fg(DIM));
            }
        }
        let y = body.height - 2;
        at(
            f,
            inset,
            0,
            y,
            &format!(" {} ", self.submit),
            strong(BASE).bg(ORANGE),
        );
        end(f, inset, y, self.alternate, fg(SOFT));
        let first = 4 + gap + logo_top + body.height + u16::from(roomy);
        for (i, s) in (first..).zip(self.note) {
            at(f, box_area, 0, i, s, fg(DIM));
        }
        if !self.notice.is_empty() {
            put(f, row(area, area.height - 1), self.notice, fg(RED), false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{backend::TestBackend, Terminal};

    #[test]
    fn cell_alignment_keeps_chinese_and_both_signed_values_in_their_columns() {
        let mut term = Terminal::new(TestBackend::new(80, 20)).unwrap();
        term.draw(|f| {
            let area = f.size();
            paint(f, area, PANEL);
            at(f, area, 2, 2, "可用余额", fg(SOFT));
            end(f, rect(area, 11, 2, 24, 1), 0, "-23.123456789", fg(RED));
            end(f, rect(area, 36, 2, 24, 1), 0, "+9.000000001", fg(GREEN));
        })
        .unwrap();
        let b = term.backend().buffer();
        assert_eq!(b.get(8, 2).symbol, "额");
        assert_eq!(b.get(22, 2).symbol, "-");
        assert_eq!(b.get(34, 2).symbol, "9");
        assert_eq!(b.get(35, 2).symbol, " ");
        assert_eq!(b.get(35, 2).bg, PANEL);
        assert_eq!(b.get(48, 2).symbol, "+");
        assert_eq!(b.get(59, 2).symbol, "1");
        assert_eq!(b.get(59, 2).fg, GREEN);
    }

    #[test]
    fn login_notes_and_error_have_separate_lines_even_on_short_terminals() {
        for h in 20..=30 {
            let mut term = Terminal::new(TestBackend::new(80, h)).unwrap();
            term.draw(|f| {
                let r = viewport(f).unwrap();
                let area = shell(f, r, "运营控制台", "Ctrl+O 客户入口", "Tab");
                SignIn {
                    title: "运营登录",
                    user: "test",
                    password: "****",
                    password_focus: true,
                    submit: "Enter 登录",
                    alternate: "Esc 清空",
                    note: ["A", "B", "C"],
                    notice: "!",
                    zh: true,
                }
                .draw(f, area);
            })
            .unwrap();
            let b = term.backend().buffer();
            for c in ["A", "B", "C"] {
                let y = (1..h - 2).find(|&y| b.get(5, y).symbol == c).unwrap();
                assert_eq!(b.get(5, y).bg, BASE);
            }
            assert_eq!(b.get(1, h - 2).symbol, "!");
        }
    }
}
