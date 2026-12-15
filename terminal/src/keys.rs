//! Bounded VT decoding. Paste bytes are never interpreted as keyboard shortcuts.
use burncloud_console::flow::Input;
use burncloud_console::keymap::Key;
use std::{
    io::{self, Read},
    sync::mpsc::{self, Receiver, RecvTimeoutError},
    thread,
    time::Duration,
};

pub enum Event {
    Press(Input),
    Switch,
    Paste(String),
    Blur,
    Quit,
    Tick,
    Ignore,
    Invalid,
}

const END: &[u8] = b"\x1b[201~";

#[derive(Default)]
pub struct Reader {
    paste: Option<Vec<u8>>,
    matched: usize,
    noticed: u64,
    resumed: u64,
}

impl Reader {
    fn pasted(&mut self, b: u8) -> Event {
        let Some(data) = &mut self.paste else {
            return Event::Ignore;
        };
        if data.len() < 263 {
            data.push(b);
        }
        if b == END[self.matched] {
            self.matched += 1;
        } else {
            self.matched = usize::from(b == END[0]);
        }
        if self.matched < END.len() {
            return Event::Ignore;
        }
        self.matched = 0;
        let mut value = self.paste.take().unwrap_or_default();
        if value.len() > 256 + END.len() {
            return Event::Invalid;
        }
        value.truncate(value.len().saturating_sub(END.len()));
        if !value.iter().all(|c| (32..=126).contains(c)) {
            return Event::Invalid;
        }
        String::from_utf8(value).map_or(Event::Invalid, Event::Paste)
    }

    fn escape(&mut self, rx: &Receiver<(u8, u64)>) -> Event {
        let mut seq = Vec::new();
        let mut stamp = 0;
        while seq.len() < 16 {
            let Ok((b, epoch)) = rx.recv_timeout(Duration::from_millis(100)) else {
                return if seq.is_empty() {
                    Event::Press(Input::Key(Key::Esc))
                } else {
                    Event::Ignore
                };
            };
            stamp = epoch;
            seq.push(b);
            if seq.len() == 1 {
                if !matches!(b, b'[' | b'O') {
                    return Event::Press(Input::Key(Key::Esc));
                }
            } else if (0x40..=0x7e).contains(&b) {
                break;
            }
        }
        Event::Press(match seq.as_slice() {
            b"[200~" => {
                self.paste = Some(Vec::new());
                return Event::Ignore;
            }
            b"[O" => return Event::Blur,
            b"[I" => {
                self.resumed = stamp;
                return Event::Ignore;
            }
            b"OQ" | b"[12~" => Input::Register,
            b"OS" | b"[14~" => Input::Language,
            b"[A" | b"OA" => Input::Key(Key::Up),
            b"[B" | b"OB" => Input::Key(Key::Down),
            b"[5~" => Input::Key(Key::PageUp),
            b"[6~" => Input::Key(Key::PageDown),
            b"[H" | b"OH" | b"[1~" | b"[7~" => Input::Key(Key::Home),
            b"[F" | b"OF" | b"[4~" | b"[8~" => Input::Key(Key::End),
            _ => return Event::Ignore,
        })
    }
    pub fn lost(&mut self, loss: &AtomicU64) -> bool {
        let latest = loss.load(Ordering::Acquire);
        let changed = self.noticed != latest;
        self.noticed = latest;
        changed
    }

    pub fn active(&self, loss: &AtomicU64) -> bool {
        self.resumed == self.noticed && self.resumed == loss.load(Ordering::Acquire)
    }

    pub fn next(&mut self, rx: &Receiver<(u8, u64)>) -> Event {
        let b = match rx.recv_timeout(Duration::from_millis(160)) {
            Err(RecvTimeoutError::Timeout) => return Event::Tick,
            Err(RecvTimeoutError::Disconnected) => return Event::Quit,
            Ok((b, _)) => b,
        };
        if b == 3 {
            return Event::Quit;
        }
        if self.paste.is_some() {
            return self.pasted(b);
        }
        match b {
            15 => Event::Switch,
            27 => self.escape(rx),
            18 => Event::Press(Input::Register),
            12 => Event::Press(Input::Language),
            10 | 13 => Event::Press(Input::Enter),
            8 | 127 => Event::Press(Input::Backspace),
            9 => Event::Press(Input::Tab),
            32..=126 => Event::Press(Input::Key(Key::Char(char::from(b)))),
            _ => Event::Invalid,
        }
    }
}

use std::sync::{
    atomic::{AtomicBool, AtomicU64, Ordering},
    Arc,
};

#[derive(Default)]
struct FocusWatch([u8; 3]);
impl FocusWatch {
    fn observe(&mut self, b: u8) -> bool {
        self.0.rotate_left(1);
        self.0[2] = b;
        self.0 == *b"\x1b[O"
    }
}

fn enqueue(tx: &mpsc::SyncSender<(u8, u64)>, input: (u8, u64), overload: &AtomicBool) -> bool {
    match tx.try_send(input) {
        Ok(()) => true,
        Err(mpsc::TrySendError::Disconnected(_)) => false,
        Err(mpsc::TrySendError::Full(item)) => {
            overload.store(true, Ordering::Release);
            tx.send(item).is_ok()
        }
    }
}

pub fn stream(
    blurred: Arc<AtomicU64>,
    overload: Arc<AtomicBool>,
) -> io::Result<Receiver<(u8, u64)>> {
    let (tx, rx) = mpsc::sync_channel(1024);
    thread::Builder::new()
        .name("terminal-input".into())
        .spawn(move || {
            let mut input = io::stdin().lock();
            let mut buf = [0_u8; 256];
            let mut focus = FocusWatch::default();
            let mut stamps = [0_u64; 256];
            let mut epoch = 0_u64;
            loop {
                match input.read(&mut buf) {
                    Ok(0) => return,
                    Ok(n) => {
                        for (i, &byte) in buf[..n].iter().enumerate() {
                            if focus.observe(byte) {
                                epoch = epoch.wrapping_add(1);
                                blurred.store(epoch, Ordering::Release);
                            }
                            stamps[i] = epoch;
                        }
                        for (&byte, &stamp) in buf[..n].iter().zip(&stamps) {
                            if !enqueue(&tx, (byte, stamp), &overload) {
                                return;
                            }
                        }
                    }
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                    Err(_) => return,
                }
            }
        })?;
    Ok(rx)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn decode(bytes: &[u8]) -> Vec<Event> {
        let (tx, rx) = mpsc::channel();
        for &b in bytes {
            tx.send((b, 0)).unwrap();
        }
        drop(tx);
        let mut decoder = Reader::default();
        let mut events = vec![];
        loop {
            match decoder.next(&rx) {
                Event::Quit => return events,
                Event::Ignore => {}
                e => events.push(e),
            }
        }
    }
    #[test]
    fn a_full_queue_retains_framing_and_allows_recovery() {
        let (tx, rx) = mpsc::sync_channel(1);
        let overloaded = AtomicBool::new(false);
        assert!(enqueue(&tx, (b'a', 0), &overloaded));
        thread::scope(|s| {
            let producer = s.spawn(|| enqueue(&tx, (b'b', 0), &overloaded));
            let start = std::time::Instant::now();
            while !overloaded.load(Ordering::Acquire) && start.elapsed() < Duration::from_secs(5) {
                thread::yield_now();
            }
            let observed = overloaded.load(Ordering::Acquire);
            assert_eq!(rx.recv().unwrap(), (b'a', 0));
            assert!(producer.join().unwrap());
            assert!(observed);
            assert_eq!(rx.recv().unwrap(), (b'b', 0));
        });
        assert!(enqueue(&tx, (27, 1), &overloaded));
        assert_eq!(rx.recv().unwrap(), (27, 1));
    }
    #[test]
    fn focus_loss_survives_split_reads() {
        let mut watch = FocusWatch::default();
        for b in b"abc\x1b[I\x1b[" {
            assert!(!watch.observe(*b));
        }
        assert!(watch.observe(b'O'));
    }
    #[test]
    fn older_focus_in_cannot_resume_queued_commands() {
        let latest = AtomicU64::new(2);
        let mut reader = Reader::default();
        let (tx, rx) = mpsc::channel();
        for epoch in [1, 2] {
            for &b in b"\x1b[In" {
                tx.send((b, epoch)).unwrap();
            }
        }
        assert!(reader.lost(&latest));
        assert!(!reader.lost(&latest));
        for enabled in [false, true] {
            assert!(matches!(reader.next(&rx), Event::Ignore));
            assert!(matches!(reader.next(&rx), Event::Press(_)));
            assert_eq!(reader.active(&latest), enabled);
        }
        latest.store(3, Ordering::Release);
        assert!(!reader.active(&latest));
    }
    #[test]
    fn brackets_never_become_actions() {
        let input = decode(b"\x1b[200~qY\r\x0f\x1b[201~r");
        assert!(matches!(
            &input[..],
            [Event::Invalid, Event::Press(Input::Key(Key::Char('r')))]
        ));
        let input = decode(b"\x1b[200~abc\x1b[201~");
        assert!(matches!(&input[..],[Event::Paste(s)] if s=="abc"));
        let long = format!("\x1b[200~{}YES\r\x1b[201~", "x".repeat(1024));
        assert!(matches!(&decode(long.as_bytes())[..], [Event::Invalid]));
    }
    #[test]
    fn unicode_decimal_input_is_never_silently_joined() {
        for invalid in ["1。25", "1．25", "1，25"] {
            assert!(decode(invalid.as_bytes())
                .iter()
                .any(|e| matches!(e, Event::Invalid)));
        }
    }
    #[test]
    fn escape_before_an_enter_always_cancels() {
        assert!(matches!(
            &decode(b"\x1b\r")[..],
            [Event::Press(Input::Key(Key::Esc))]
        ));
    }
    #[test]
    fn native_function_and_paging_keys() {
        let events = decode(b"\x1bOQ\x1b[14~\x1b[6~\x1b[O\x0f");
        assert!(matches!(
            events[..],
            [
                Event::Press(Input::Register),
                Event::Press(Input::Language),
                Event::Press(Input::Key(Key::PageDown)),
                Event::Blur,
                Event::Switch
            ]
        ));
    }
}
