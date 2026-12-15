//! Native full-screen Ratatui backend. All cell output passes the same control filter.
//! Counter columns retain integer precision. Button hints come from the controller,
//! including explicit acknowledgement for single-use keys that Esc cannot dismiss.
use crate::flow::{
    view::{Scene, Tone},
    Controller,
};
use crate::terminal::skin::{
    at, center, end, fg, paint, put, rect, row, shell, size, strong, viewport, SignIn, BASE, BLUE,
    DIM, GREEN, INK, LIFT, ORANGE, PANEL, PICK, RED, SOFT,
};
use ratatui::{
    backend::Backend,
    buffer::Cell,
    layout::Rect,
    style::{Color, Modifier, Style},
    Frame,
};
use std::{
    io::{self, Write},
    process::{Command, Stdio},
};
use unicode_width::UnicodeWidthStr;

fn stty(args: &[&str]) -> io::Result<String> {
    let reply = Command::new("/usr/bin/stty")
        .args(args)
        .stdin(Stdio::inherit())
        .output()?;
    if !reply.status.success() {
        return Err(io::Error::other("stty failed"));
    }
    String::from_utf8(reply.stdout).map_err(io::Error::other)
}

/// Restores the prior settings on all normal exits, early errors and unwinding.
pub struct Guard(String);
impl Guard {
    /// Enable a private alternate screen, focus tracking and bracketed paste.
    ///
    /// # Errors
    /// Standard input and output must be connected to a terminal.
    pub fn acquire() -> io::Result<Self> {
        let previous = stty(&["-g"])?;
        let guard = Self(previous.trim().to_owned());
        stty(&["raw", "-echo", "min", "1", "time", "0"])?;
        let mut out = io::stdout().lock();
        out.write_all(b"\x1b[?1049h\x1b[2J\x1b[?25l\x1b[?2004h\x1b[?1004h")?;
        out.flush()?;
        Ok(guard)
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        let mut out = io::stdout().lock();
        if out
            .write_all(b"\x1b[0m\x1b[?1004l\x1b[?2004l\x1b[?25h\x1b[2J\x1b[?1049l")
            .and_then(|()| out.flush())
            .is_err()
        {
            eprintln!("终端画面恢复失败");
        }
        if stty(&[&self.0]).is_err() {
            eprintln!("请运行 stty sane 恢复终端");
        }
    }
}

/// Read the PTY dimensions. Bound the frame to the Ratatui cell index space.
///
/// # Errors
/// The terminal did not report a usable size.
pub fn bounds() -> io::Result<Rect> {
    let size = stty(&["size"])?;
    let mut numbers = size.split_whitespace();
    let mut parse = || {
        numbers
            .next()
            .and_then(|n| n.parse::<u16>().ok())
            .filter(|n| *n > 0)
            .ok_or_else(|| io::Error::other("terminal size unavailable"))
    };
    let h = parse()?.min(160);
    let w = parse()?.min(360);
    Ok(Rect::new(0, 0, w, h))
}

/// A Ratatui diff writer for 24-bit ANSI terminals.
pub struct Ansi<W> {
    out: W,
    cursor: (u16, u16),
    /// Last known viewport.
    pub area: Rect,
}
impl<W> Ansi<W> {
    /// Retain the stream for the lifetime of the display.
    pub const fn new(out: W, area: Rect) -> Self {
        Self {
            out,
            cursor: (0, 0),
            area,
        }
    }
}

fn safe(c: char) -> bool {
    !c.is_control()
        && !matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'|'\u{200b}'..='\u{200f}'|'\u{061c}')
}
impl<W: Write> Backend for Ansi<W> {
    fn draw<'a, I>(&mut self, content: I) -> io::Result<()>
    where
        I: Iterator<Item = (u16, u16, &'a Cell)>,
    {
        let mut previous = None;
        let mut position = None;
        for (x, y, cell) in content {
            if position != Some((x, y)) {
                self.set_cursor(x, y)?;
            }
            if previous != Some((cell.fg, cell.bg, cell.modifier)) {
                self.out.write_all(b"\x1b[0m")?;
                if cell.modifier.contains(Modifier::BOLD) {
                    self.out.write_all(b"\x1b[1m")?;
                }
                for (prefix, color) in [(38, cell.fg), (48, cell.bg)] {
                    if let Color::Rgb(r, g, b) = color {
                        write!(self.out, "\x1b[{prefix};2;{r};{g};{b}m")?;
                    }
                }
                previous = Some((cell.fg, cell.bg, cell.modifier));
            }
            let symbol = if cell.symbol.chars().all(safe) {
                cell.symbol.as_str()
            } else {
                "?"
            };
            self.out.write_all(symbol.as_bytes())?;
            let width = u16::try_from(symbol.width()).map_err(io::Error::other)?;
            self.cursor = (x.saturating_add(width), y);
            position = Some(self.cursor);
        }
        Ok(())
    }
    fn hide_cursor(&mut self) -> io::Result<()> {
        self.out.write_all(b"\x1b[?25l")
    }
    fn show_cursor(&mut self) -> io::Result<()> {
        self.out.write_all(b"\x1b[?25h")
    }
    fn get_cursor(&mut self) -> io::Result<(u16, u16)> {
        Ok(self.cursor)
    }
    fn set_cursor(&mut self, x: u16, y: u16) -> io::Result<()> {
        self.cursor = (x, y);
        write!(self.out, "\x1b[{};{}H", y + 1, x + 1)
    }
    fn clear(&mut self) -> io::Result<()> {
        self.out.write_all(b"\x1b[0m\x1b[2J")
    }
    fn size(&self) -> io::Result<Rect> {
        Ok(self.area)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.out.flush()
    }
}

/// Palette for emphasis in both console origins.
#[must_use]
pub fn style(tone: Tone) -> Style {
    match tone {
        Tone::Title => strong(INK),
        Tone::Focus => strong(ORANGE).bg(PICK),
        Tone::Plain => fg(INK),
        Tone::Muted => fg(SOFT),
        Tone::Alert => fg(RED),
        Tone::Good => fg(GREEN),
    }
}

/// Cover the entire previous screen before a request or an input error.
pub fn message<B: Backend>(f: &mut Frame<'_, B>, text: &str, invalid: bool) {
    let r = f.size();
    paint(f, r, BASE);
    let w = (size(text) + 6).min(r.width);
    let a = center(r, w, 3);
    paint(f, a, PANEL);
    at(f, a, 1, 1, "▏", fg(if invalid { RED } else { ORANGE }));
    at(f, a, 3, 1, text, fg(INK));
}

fn label(scene: &Scene, x: u16, y: u16) -> &str {
    scene
        .labels
        .iter()
        .find(|l| l.col == x && l.row == y)
        .map_or("", |l| &l.content)
}
fn sign_in<B: Backend>(f: &mut Frame<'_, B>, r: Rect, scene: &Scene, h: u16, zh: bool) {
    let title = if zh {
        "客户控制台"
    } else {
        "Customer console"
    };
    let bar = if zh {
        "Ctrl+O 切换运营   Ctrl+C 退出"
    } else {
        "Ctrl+O Operations   Ctrl+C Quit"
    };
    let body = shell(f, r, title, bar, label(scene, 5, 15));
    let focus = scene
        .labels
        .iter()
        .any(|l| l.row == 7 && l.tone == Tone::Focus);
    let input = |y| label(scene, 20, y).strip_suffix('_').unwrap_or_default();
    SignIn {
        title: label(scene, 5, 3),
        user: input(5),
        password: input(7),
        password_focus: focus,
        submit: label(scene, 5, 12),
        alternate: label(scene, 30, 12),
        zh,
        note: [label(scene, 5, 9), label(scene, 5, 10), label(scene, 5, 14)],
        notice: label(scene, 1, h - 1),
    }
    .draw(f, body);
}

fn overlay<B: Backend>(f: &mut Frame<'_, B>, area: Rect, scene: &Scene, h: u16) {
    let card = center(area, 84, 18);
    paint(f, card, PANEL);
    let inner = center(card, 78, 18);
    at(f, card, 0, 1, "▍", fg(ORANGE));
    for l in &scene.labels {
        if l.row == 0 || l.row == h - 1 {
            continue;
        }
        let mut tone = style(l.tone);
        if l.content.starts_with("Enter ") {
            tone = strong(ORANGE);
        }
        put(
            f,
            rect(inner, l.col, l.row, l.width, 1),
            &l.content,
            tone,
            l.right,
        );
    }
}

fn tabs<B: Backend>(f: &mut Frame<'_, B>, body: Rect, scene: &Scene, zh: bool) {
    let top = row(body, 0);
    for (idx, (x, y)) in (0u16..).zip([(33, 0), (43, 0), (1, 1), (26, 1)]) {
        let Some(tab) = scene.labels.iter().find(|t| t.col == x && t.row == y) else {
            continue;
        };
        let r = rect(
            top,
            idx * top.width / 4,
            0,
            (idx + 1) * top.width / 4 - idx * top.width / 4 - 1,
            1,
        );
        let caption = if idx == 1 && zh {
            "2 密钥"
        } else if idx == 2 && !zh && r.width < 21 {
            "3 Models"
        } else {
            &tab.content
        };
        let selected = tab.tone == Tone::Focus;
        let color = if selected { ORANGE } else { DIM };
        paint(f, r, if selected { PICK } else { PANEL });
        at(f, r, 0, 0, if selected { "▌" } else { " " }, fg(color));
        at(
            f,
            r,
            2,
            0,
            caption,
            if selected { strong(color) } else { fg(SOFT) },
        );
    }
}

fn funds<B: Backend>(frame: &mut Frame<'_, B>, body: Rect, scene: &Scene) {
    let width = body.width;
    for (i, (x, value)) in (0..).zip([(1, 16), (40, 55)]) {
        let a = rect(body, i * width / 2, 2, width / 2 - 1, 1);
        paint(frame, a, PANEL);
        let band = rect(a, 1, 0, a.width - 2, 1);
        let number = label(scene, value, 2);
        let color = if number.starts_with('-') {
            RED
        } else if i == 0 {
            GREEN
        } else {
            INK
        };
        at(frame, band, 0, 0, label(scene, x, 2), fg(SOFT));
        end(frame, band, 0, number, strong(color));
    }
    for (i, x) in (0..).zip([1, 27, 53]) {
        let left = i * width / 3;
        let a = rect(body, left, 4, (i + 1) * width / 3 - left - 1, 2);
        let selected = scene
            .labels
            .iter()
            .any(|t| t.col == x && t.row == 4 && t.tone == Tone::Focus);
        let color = if selected { ORANGE } else { SOFT };
        paint(frame, a, if selected { PICK } else { PANEL });
        let band = rect(a, 1, 0, a.width - 2, 2);
        at(frame, band, 0, 0, label(scene, x, 4), fg(color));
        end(
            frame,
            band,
            1,
            label(scene, x, 5),
            strong(if selected { ORANGE } else { INK }),
        );
    }
    for y in [6, 7, 8] {
        let text = label(scene, 1, y);
        let (a, b) = text.rsplit_once("   ").unwrap_or((text, ""));
        at(frame, body, 1, y, a, fg(SOFT));
        at(frame, body, (width / 2).max(size(a) + 3), y, b, fg(SOFT));
    }
    at(frame, body, 1, 9, label(scene, 1, 9), strong(BLUE));
}

fn render_rows<B: Backend>(
    frame: &mut Frame<'_, B>,
    body: Rect,
    scene: &Scene,
    height: u16,
    active: usize,
) {
    let width = body.width;
    let extra = width - 78;
    let head = match active {
        0 => 10,
        1 => 4,
        2 => 3,
        _ => 0,
    };
    if active == 0 {
        funds(frame, body, scene);
    }
    if head > 0 {
        paint(frame, row(body, head), LIFT);
    }
    let last_model = scene
        .labels
        .iter()
        .filter(|item| item.col == 39 && item.row < height - 8)
        .map(|item| item.row)
        .max()
        .unwrap_or(3);
    let rates_y = (last_model + 3).min(height - 8);
    if active == 2 && !label(scene, 1, height - 8).is_empty() {
        paint(frame, rect(body, 0, rates_y, width, 4), PANEL);
        at(frame, body, 0, rates_y, "▌", fg(BLUE));
    }
    for item in &scene.labels {
        let (x, y) = (item.col, item.row);
        if y < 2 || y >= height - 2 || active == 0 && y < 10 {
            continue;
        }
        let mut ink = style(item.tone);
        let mut right = item.right;
        let (left, span) = match active {
            0 => match x {
                45 | 55 => (x + extra, item.width),
                20 => (20, 23 + extra),
                53 if y == height - 4 => (x + extra, item.width),
                _ => (x, item.width),
            },
            1 => match x {
                20 | 17 => (x + extra / 3, item.width),
                40 | 33 => (x + extra * 2 / 3, item.width),
                50 | 53 => (x + extra, item.width),
                _ => (x, item.width),
            },
            2 if y >= height - 8 => match x {
                18 => {
                    right = true;
                    (x + extra / 3, 28)
                }
                47 => (x + extra / 3, item.width),
                _ => (x, item.width),
            },
            2 if x == 39 => (width / 2, width - width / 2),
            2 if x == 1 => (x, width / 2 - 1),
            3 if x == 30 => (width / 2, 24),
            _ => (x, item.width),
        };
        let y = if active == 2 && (height - 8..=height - 5).contains(&y) {
            rates_y + (y - (height - 8))
        } else {
            y
        };
        if item.tone == Tone::Focus {
            if (x == 1 || active == 3 && x == 3) && y > head {
                paint(frame, row(body, y), PICK);
                at(frame, body, 0, y, "▌", fg(ORANGE));
            }
            ink = strong(ORANGE);
        } else if head > 0 && y == head {
            ink = fg(SOFT);
        } else if active == 0 && x == 55 && item.content.starts_with('+') {
            ink = fg(GREEN);
        } else if active == 1 && y == 2 && x != 50 {
            ink = fg(if x == 33 { RED } else { BLUE });
        }
        if item.content == ">" && x == 1 {
            continue;
        }
        put(
            frame,
            rect(body, left, y, span, 1),
            &item.content,
            ink,
            right,
        );
    }
}

/// Render the shared controller without modifying its action or credential state.
pub fn customer<B: Backend>(f: &mut Frame<'_, B>, ui: &mut Controller) {
    let Some(r) = viewport(f) else { return };
    let h = (r.height - 2).min(42);
    let scene = ui.scene(h);
    let zh = label(&scene, 66, 0).starts_with("[中");
    if label(&scene, 12, 0).is_empty() {
        sign_in(f, r, &scene, h, zh);
        return;
    }
    let active = [(33, 0), (43, 0), (1, 1), (26, 1)]
        .into_iter()
        .position(|(x, y)| {
            scene
                .labels
                .iter()
                .any(|l| l.col == x && l.row == y && l.tone == Tone::Focus)
        });
    let hints = if active.is_some() {
        scene
            .labels
            .iter()
            .filter(|l| l.row == h - 2)
            .map(|l| l.content.as_str())
            .collect::<Vec<_>>()
            .join("   ")
    } else {
        scene
            .labels
            .iter()
            .filter(|l| l.row > 0 && scene.click(l.col, l.row).is_some())
            .map(|l| l.content.as_str())
            .collect::<Vec<_>>()
            .join("   ")
    };
    let account = label(&scene, 12, 0);
    let state = label(&scene, 53, 0);
    let rail = if zh {
        "Ctrl+O 运营  Ctrl+C 退出"
    } else {
        "Ctrl+O Ops  Ctrl+C Quit"
    };
    let body = shell(f, r, account, &format!("{state}    {rail}"), &hints);
    if let Some(idx) = active {
        let offset = u16::from(body.height >= 24);
        let table = rect(body, 0, offset, body.width, body.height - offset);
        tabs(f, table, &scene, zh);
        render_rows(f, table, &scene, h, idx);
    } else {
        overlay(f, body, &scene, h);
    }
    if let Some(msg) = scene
        .labels
        .iter()
        .find(|l| l.row == h - 1 && !l.content.is_empty())
    {
        at(f, body, 0, body.height - 1, &msg.content, style(msg.tone));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{widgets::Paragraph, Terminal};
    #[test]
    fn native_backend_preserves_wide_characters() {
        let mut sink = vec![];
        let mut term = Terminal::new(Ansi::new(&mut sink, Rect::new(0, 0, 12, 2))).unwrap();
        term.draw(|f| f.render_widget(Paragraph::new("客户 100"), f.size()))
            .unwrap();
        drop(term);
        assert!(String::from_utf8(sink).unwrap().contains("客户"));
    }
    #[test]
    fn do_not_emit_control_sequences_from_response_cells() {
        let mut ansi = Ansi::new(vec![], Rect::new(0, 0, 40, 1));
        let mut cell = Cell::default();
        cell.set_symbol("\u{1b}]52;c;abc");
        ansi.draw([(0, 0, &cell)].into_iter()).unwrap();
        assert!(!String::from_utf8(ansi.out).unwrap().contains("]52;"));
    }
}

#[cfg(test)]
mod layout_tests {
    use super::*;
    use crate::flow::{Clock, Input};
    use crate::{
        i18n::Lang,
        time::{UnixMillis, UtcOffset},
    };
    use ratatui::{backend::TestBackend, Terminal};

    #[test]
    fn login_masks_credentials_in_both_languages_and_hides_them_below_minimum() {
        for (lang, title) in [(Lang::Zh, "客户控制台"), (Lang::En, "Customer console")] {
            let mut ui = Controller::terminal(
                lang,
                Clock {
                    now: UnixMillis(1_800_000_000_000),
                    offset: UtcOffset::from_minutes(480).unwrap(),
                },
            );
            let session = ui.next_request().unwrap();
            ui.receive(session.id, Some((401, "")));
            ui.paste("tester.demo");
            ui.press(Input::Tab);
            ui.paste("Private-input");
            for (w, h) in [(80, 20), (79, 25), (94, 19), (94, 26), (114, 32), (200, 60)] {
                let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
                t.draw(|f| customer(f, &mut ui)).unwrap();
                let b = t.backend().buffer();
                let screen: String = (0..h)
                    .flat_map(|y| (0..w).map(move |x| b.get(x, y).symbol.as_str()))
                    .filter(|s| *s != " ")
                    .collect();
                assert!(!screen.contains("Private"));
                let fits = w >= 80 && h >= 20;
                assert_eq!(screen.contains(&title.replace(' ', "")), fits);
                assert_eq!(screen.contains("tester.demo"), fits);
                assert_eq!(screen.contains("*************"), fits);
                assert_eq!(screen.contains("请放大终端"), !fits);
            }
        }
    }
}
