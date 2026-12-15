//! Native acceptance driver for `bin/console_client.py`. Only the parent handles HTTPS and cookies.
#![forbid(unsafe_code)]

use burncloud_console::client::{Action, Client, Fault};
use burncloud_console::time::{UnixMillis, UsageWindow, UtcOffset};
use serde::Deserialize;
use serde_json::json;
use std::io::{self, IsTerminal, Write};

#[derive(Deserialize)]
struct Setup {
    username: String,
    password: String,
    now: u64,
    offset: i32,
}

#[derive(Deserialize)]
struct Reply {
    status: u16,
    payload: String,
}

fn read<T: serde::de::DeserializeOwned>() -> Result<T, Fault> {
    let mut line = String::new();
    io::stdin()
        .read_line(&mut line)
        .map_err(|_| Fault::Protocol)?;
    serde_json::from_str(&line).map_err(|_| Fault::Protocol)
}

fn exchange(client: &mut Client, action: Action) -> Result<(), Fault> {
    let request = client.request(action)?;
    let mut pipe = io::stdout().lock();
    let packet = json!({
        "method":request.method, "path":request.path,
        "csrf":request.csrf, "body":request.body,
    });
    writeln!(pipe, "{packet}").map_err(|_| Fault::Protocol)?;
    pipe.flush().map_err(|_| Fault::Protocol)?;
    let reply: Reply = read()?;
    client.receive_for(request.id, reply.status, &reply.payload)
}

fn check(valid: bool) -> Result<(), Fault> {
    if valid {
        Ok(())
    } else {
        Err(Fault::Protocol)
    }
}

fn check_wallet(client: &mut Client, setup: &Setup) -> Result<(), Fault> {
    exchange(client, Action::Balance)?;
    check(client.available() == Some(1_019_802_500) && client.held() == Some(0))?;
    let now = UnixMillis(setup.now);
    let offset = UtcOffset::from_minutes(setup.offset).ok_or(Fault::Invalid)?;
    for window in [
        UsageWindow::Today,
        UsageWindow::Last7Days,
        UsageWindow::Last30Days,
    ] {
        exchange(
            client,
            Action::Usage {
                window,
                now,
                offset,
            },
        )?;
        let u = client.usage(window).ok_or(Fault::Protocol)?;
        check((u.amount, u.requests, u.unknown_requests) == (197_500, 2, 0))?;
        check((u.input_tokens, u.cached_input_tokens, u.output_tokens) == (20, 6, 14))?;
    }
    exchange(
        client,
        Action::Ledger {
            window: UsageWindow::Today,
            now,
            offset,
        },
    )?;
    let mut ids = std::collections::BTreeSet::new();
    let mut charged = 0_u64;
    let mut credited = 0_u64;
    for page in 0..2 {
        if page == 1 {
            check(client.has_next() && !client.has_prev())?;
            exchange(client, Action::NextLedger)?;
        }
        for entry in client.ledger() {
            check(ids.insert(entry.reference.clone()))?;
            if entry.kind == "charge" {
                check(entry.output_tokens == Some(7))?;
                charged = charged.checked_add(entry.amount).ok_or(Fault::Protocol)?;
            } else {
                check(entry.output_tokens.is_none())?;
                credited = credited.checked_add(entry.amount).ok_or(Fault::Protocol)?;
            }
        }
    }
    check(ids.len() == 53 && charged == 197_500 && credited == 1_020_000_000)?;
    check(!client.has_next() && client.has_prev())?;
    exchange(client, Action::PrevLedger)?;
    check(client.ledger().len() == 50 && !client.has_prev())
}

fn main() -> Result<(), Fault> {
    check(!io::stdin().is_terminal() && !io::stdout().is_terminal())?;
    let setup: Setup = read()?;
    let mut client = Client::default();
    check(exchange(&mut client, Action::Session) == Err(Fault::Unauthorized))?;
    exchange(
        &mut client,
        Action::Register {
            username: setup.username.clone(),
            password: setup.password.clone(),
        },
    )?;
    exchange(&mut client, Action::Session)?;
    check(client.username() == Some(setup.username.as_str()))?;
    exchange(&mut client, Action::Issue)?;
    check(client.take_plaintext().is_some() && client.take_plaintext().is_none())?;
    check_wallet(&mut client, &setup)?;
    exchange(&mut client, Action::Keys(0))?;
    let [key] = client.keys() else {
        return Err(Fault::Protocol);
    };
    let revoke = Action::Revoke {
        key_id: key.key_id.clone(),
        prefix: key.prefix.clone(),
    };
    exchange(&mut client, revoke)?;
    exchange(&mut client, Action::Keys(0))?;
    check(
        client
            .keys()
            .first()
            .is_some_and(|key| key.status == "revoked"),
    )?;
    exchange(&mut client, Action::Logout)?;
    check(client.username().is_none() && client.ledger().is_empty() && client.keys().is_empty())?;
    check(exchange(&mut client, Action::Session) == Err(Fault::Unauthorized))?;
    exchange(
        &mut client,
        Action::Login {
            username: setup.username,
            password: setup.password,
        },
    )?;
    exchange(&mut client, Action::Balance)?;
    check(client.available() == Some(1_019_802_500))?;
    exchange(&mut client, Action::Logout)
}
