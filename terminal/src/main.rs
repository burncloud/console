//! Native Linux terminal. The launcher never passes passwords as arguments.
#![forbid(unsafe_code)]
mod keys;
use burncloud_console::client::Fault;
use burncloud_console::flow::{Clock, Controller};
use burncloud_console::terminal::{
    desk::Desk,
    display::{self, Ansi, Guard},
    transport::{Local, Session, Site},
};
use burncloud_console::{
    i18n::Lang,
    time::{UnixMillis, UtcOffset},
};
use keys::{Event, Reader};
use ratatui::{layout::Rect, Terminal};
use std::{
    env, fs,
    io::{self, IsTerminal},
    process::ExitCode,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc,
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
#[cfg(unix)]
use tokio::signal::unix::{signal, SignalKind};

fn clock(offset: UtcOffset) -> io::Result<Clock> {
    let ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(io::Error::other)?
        .as_millis();
    Ok(Clock {
        now: UnixMillis(u64::try_from(ms).map_err(io::Error::other)?),
        offset,
    })
}

enum Window<'a> {
    Customer(Box<Controller>, Session<'a>),
    Ops(Box<Desk<'a>>),
}

impl<'a> Window<'a> {
    fn customer(local: &'a Local, now: Clock) -> Self {
        let mut session = local.open(Site::Customer);
        let mut screen = Box::new(Controller::terminal(Lang::Zh, now));
        session.pump(&mut screen);
        Self::Customer(screen, session)
    }
    fn close(&mut self) -> Result<(), Fault> {
        match self {
            Self::Customer(_, session) => session.close(),
            Self::Ops(desk) => desk.close(),
        }
    }
    fn handle(&mut self, event: Event, now: Clock, term: &mut Screen) -> io::Result<()> {
        match self {
            Self::Customer(ui, session) => {
                let secret = ui.secret().is_some();
                ui.set_clock(now);
                ui.tick();
                match event {
                    Event::Paste(s) => ui.paste(&s),
                    Event::Press(key) => ui.press(key),
                    Event::Blur => ui.hide_secret(),
                    Event::Tick | Event::Switch | Event::Invalid | Event::Ignore | Event::Quit => {}
                }
                if secret && ui.secret().is_none() || ui.busy() && !ui.background() {
                    wait_screen(term)?;
                }
                session.pump(ui);
            }
            Self::Ops(desk) => {
                if matches!(
                    event,
                    Event::Blur
                        | Event::Press(
                            burncloud_console::flow::Input::Enter
                                | burncloud_console::flow::Input::Key(
                                    burncloud_console::keymap::Key::Char('q')
                                )
                        )
                ) {
                    wait_screen(term)?;
                }
                match event {
                    Event::Paste(s) => desk.paste(&s),
                    Event::Press(key) => desk.press(key),
                    Event::Blur => desk.lock(),
                    Event::Tick | Event::Switch | Event::Invalid | Event::Ignore | Event::Quit => {}
                }
            }
        }
        Ok(())
    }
}
type Screen = Terminal<Ansi<io::BufWriter<io::Stdout>>>;
fn wait_screen(term: &mut Screen) -> io::Result<()> {
    term.draw(|f| display::message(f, "BurnCloud    正在连接本地服务…", false))?;
    Ok(())
}

#[cfg(not(unix))]
fn signals(_local: &Local) -> io::Result<Arc<AtomicBool>> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "this terminal requires Unix signals and stty",
    ))
}

#[cfg(unix)]
fn signals(local: &Local) -> io::Result<Arc<AtomicBool>> {
    let stop = Arc::new(AtomicBool::new(false));
    let flag = stop.clone();
    let _enter = local.runtime().enter();
    let mut term = signal(SignalKind::terminate())?;
    let mut hup = signal(SignalKind::hangup())?;
    let mut interrupt = signal(SignalKind::interrupt())?;
    local.runtime().spawn(async move {
        tokio::select! {_=term.recv()=>{},_=hup.recv()=>{},_=interrupt.recv()=>{}}
        flag.store(true, Ordering::Release);
    });
    Ok(stop)
}

fn viewable(area: Rect) -> bool {
    area.width >= 80 && area.height >= 20
}
fn paint(ui: &mut Window<'_>, invalid: bool, term: &mut Screen) -> io::Result<()> {
    if invalid {
        term.draw(|f| {
            display::message(
                f,
                "输入含不支持的字符或超限，已禁止提交。按 Esc 清空后重试。",
                true,
            );
        })?;
    } else {
        term.draw(|f| match ui {
            Window::Customer(customer, _) => display::customer(f, customer),
            Window::Ops(desk) => desk.draw(f),
        })?;
    }
    Ok(())
}

fn run<'a>(local: &'a Local, offset: UtcOffset, ui: &mut Window<'a>) -> io::Result<()> {
    let stop = signals(local)?;
    let _guard = Guard::acquire()?;
    let blurred = Arc::new(AtomicU64::new(0));
    let overload = Arc::new(AtomicBool::new(false));
    let rx = keys::stream(blurred.clone(), overload.clone())?;
    let mut decoder = Reader::default();
    let mut area = display::bounds()?;
    let mut term = Terminal::new(Ansi::new(io::BufWriter::new(io::stdout()), area))?;
    let mut tick = Instant::now();
    let mut last_key = tick;
    let mut repaint = true;
    let mut invalid = false;
    while !stop.load(Ordering::Acquire) {
        let full = overload.swap(false, Ordering::AcqRel);
        invalid |= full;
        if decoder.lost(&blurred) || full {
            ui.handle(Event::Blur, clock(offset)?, &mut term)?;
            repaint = true;
        }
        if repaint {
            paint(ui, invalid, &mut term)?;
            repaint = false;
        }
        let event = decoder.next(&rx);
        if matches!(event, Event::Quit) {
            break;
        }
        let now = clock(offset)?;
        if tick.elapsed() >= Duration::from_millis(500) {
            let size = display::bounds()?;
            if area != size {
                area = size;
                term.backend_mut().area = area;
                if !viewable(area) {
                    ui.handle(Event::Blur, now, &mut term)?;
                }
                repaint = true;
            }
            if last_key.elapsed() >= Duration::from_mins(15) && matches!(ui, Window::Ops(_)) {
                ui.handle(Event::Blur, now, &mut term)?;
                last_key = Instant::now();
                repaint = true;
                continue;
            }
            tick = Instant::now();
            if matches!(ui, Window::Customer(..)) {
                ui.handle(Event::Tick, now, &mut term)?;
                repaint = true;
            }
        }
        if matches!(event, Event::Ignore | Event::Tick | Event::Blur)
            || !viewable(area)
            || !decoder.active(&blurred)
            || overload.load(Ordering::Acquire)
        {
            continue;
        }
        if matches!(event, Event::Invalid) {
            invalid = true;
            repaint = true;
            continue;
        }
        if invalid {
            if matches!(
                event,
                Event::Press(burncloud_console::flow::Input::Key(
                    burncloud_console::keymap::Key::Esc
                ))
            ) {
                invalid = false;
            } else {
                continue;
            }
        }
        if matches!(event, Event::Switch) {
            wait_screen(&mut term)?;
            ui.close()
                .map_err(|_| io::Error::other("无法确认注销，已停止切换"))?;
            *ui = match ui {
                Window::Customer(..) => Window::Ops(Box::new(Desk::new(local))),
                Window::Ops(_) => Window::customer(local, now),
            };
        } else {
            ui.handle(event, now, &mut term)?;
        }
        last_key = Instant::now();
        repaint = true;
    }
    Ok(())
}

fn start() -> io::Result<()> {
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return Err(io::Error::other("需要交互终端"));
    }
    let args = env::args_os().skip(1).collect::<Vec<_>>();
    let [customer, ops, certificate, minutes] = &args[..] else {
        return Err(io::Error::other(
            "用法 burncloud-tui 客户端口 运营端口 证书.der 时区偏移分钟",
        ));
    };
    let port = |arg: &std::ffi::OsStr| {
        arg.to_str()
            .and_then(|s| s.parse::<u16>().ok())
            .ok_or_else(|| io::Error::other("端口无效"))
    };
    let offset = minutes
        .to_str()
        .and_then(|s| s.parse().ok())
        .and_then(UtcOffset::from_minutes)
        .ok_or_else(|| io::Error::other("时区偏移无效"))?;
    let mut local = Local::new(port(customer)?, port(ops)?, fs::read(certificate)?)
        .map_err(|_| io::Error::other("证书或端口无效"))?;
    local.credential_hint(std::path::Path::new(certificate));
    let mut ui = Window::customer(&local, clock(offset)?);
    let outcome = run(&local, offset, &mut ui);
    let close = ui.close();
    outcome?;
    close.map_err(|_| io::Error::other("服务端注销未确认"))?;
    if !io::stderr().is_terminal() && env::var_os("BURN_TUI_COVERAGE").is_some_and(|v| v == "1") {
        for route in local.successful_routes() {
            eprintln!("{route}");
        }
    }
    Ok(())
}
fn main() -> ExitCode {
    match start() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("BurnCloud TUI  {e}");
            ExitCode::FAILURE
        }
    }
}
