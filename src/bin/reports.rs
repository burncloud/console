//! One JSON object via standard input. No inline credentials or arbitrary HTTP commands.
#![forbid(unsafe_code)]
use burncloud_console::sdk::{Client, Error, Reports, Site};
use interfaces::{
    model::{EntryPoint, Support},
    ports::ClientSurface,
};
use kernel::model::{
    AccountId, Currency, CustomerType, ModelId, Money, Period, PlatformId, RequestId, UnixMillis,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    io::{self, Read},
    path::PathBuf,
    process::ExitCode,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    port: u16,
    certificate: PathBuf,
    username: String,
    password: String,
    command: Command,
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Command {
    Balance {
        currency: String,
    },
    Statement {
        since_ms: u64,
        until_ms: u64,
    },
    Keys {
        page: u32,
    },
    Preference {
        choice: String,
    },
    Health {},
    Audit {
        since_ms: u64,
        until_ms: u64,
    },
    Failures {
        account: String,
        since_ms: u64,
        until_ms: u64,
    },
    Official {
        platform: String,
        model: String,
        at_ms: u64,
    },
}

fn period(start: u64, end: u64) -> Period {
    Period::new(UnixMillis::new(start), UnixMillis::new(end))
}

fn total<'a>(values: impl Iterator<Item = &'a Money>) -> String {
    values
        .map(|v| u128::from(v.minor_units))
        .sum::<u128>()
        .to_string()
}

async fn execute(client: &Client, command: Command) -> Result<Value, Error> {
    match command {
        Command::Balance { currency } => {
            let unit = match currency.as_str() {
                "USD" => Currency::Usd,
                "CNY" => Currency::Cny,
                _ => return Err(Error::InvalidInput),
            };
            let view = client.balance(unit).await?;
            Ok(
                json!({"available":view.available.minor_units.to_string(),"held":view.held.minor_units.to_string(),"currency":currency}),
            )
        }
        Command::Statement { since_ms, until_ms } => {
            let view = client.statement(period(since_ms, until_ms)).await?;
            Ok(
                json!({"credits":view.credits.len(),"charges":view.charges.len(),"credited":total(view.credits.values()),"charged":total(view.charges.values())}),
            )
        }
        Command::Keys { page } => {
            let (ids, more) = client.keys(page).await?;
            Ok(json!({"keys":ids.into_iter().map(|id|id.0).collect::<Vec<_>>(),"more":more}))
        }
        Command::Preference { choice } => {
            let selected = match choice.as_str() {
                "cheapest" => CustomerType::Cheapest,
                "stable" => CustomerType::Stable,
                "quality" => CustomerType::Quality,
                _ => return Err(Error::InvalidInput),
            };
            client.preference(selected).await?;
            Ok(json!({"customer_type":choice}))
        }
        Command::Health {} => {
            let h = client.health().await?;
            Ok(json!(h))
        }
        Command::Audit { since_ms, until_ms } => {
            let records = client.audit(period(since_ms, until_ms)).await?;
            Ok(json!(records.into_iter().map(|(r,status)|json!({"actor":r.operator,"action":r.action,"target":r.target.map(|id|id.0),
                            "status":status,"allowed":r.allowed,"at":r.at.0,"audit_id":r.audit_id})).collect::<Vec<_>>()))
        }
        Command::Failures {
            account,
            since_ms,
            until_ms,
        } => {
            let mut by_request = HashMap::<RequestId, usize>::new();
            let mut events = Vec::new();
            client
                .failures(
                    &AccountId::new(account),
                    period(since_ms, until_ms),
                    |event| {
                        let ordinal = by_request.len();
                        let group = by_request.entry(event.request.clone()).or_insert(ordinal);
                        events
                            .push(json!({"group":group,"channel":event.channel.0,"at":event.at.0}));
                    },
                )
                .await?;
            Ok(json!(events))
        }
        Command::Official {
            platform,
            model,
            at_ms,
        } => {
            let price = client
                .official(
                    &PlatformId::new(platform),
                    &ModelId::new(model),
                    UnixMillis::new(at_ms),
                )
                .await?;
            let Some(price) = price else {
                return Ok(Value::Null);
            };
            let currency = match price.input.currency {
                Currency::Usd => "USD",
                Currency::Cny => "CNY",
                _ => return Err(Error::Unavailable),
            };
            Ok(json!({"effective_at":price.effective.0,"currency":currency,
                "input":price.input.minor_units.to_string(),"cached":price.cached.minor_units.to_string(),"output":price.output.minor_units.to_string()}))
        }
    }
}

async fn run() -> Result<Value, Error> {
    if std::env::args_os().len() != 1 {
        return Err(Error::InvalidInput);
    }
    if Reports.support(EntryPoint::Cli).await? != Support::Enabled {
        return Err(Error::Disabled);
    }
    let mut raw = Vec::new();
    io::stdin()
        .take(16385)
        .read_to_end(&mut raw)
        .map_err(|_| Error::InvalidInput)?;
    if raw.len() > 16384 {
        return Err(Error::InvalidInput);
    }
    let input: Input = serde_json::from_slice(&raw).map_err(|_| Error::InvalidInput)?;
    let site = match input.command {
        Command::Balance { .. }
        | Command::Keys { .. }
        | Command::Statement { .. }
        | Command::Preference { .. } => Site::Customer,
        Command::Health { .. }
        | Command::Audit { .. }
        | Command::Failures { .. }
        | Command::Official { .. } => Site::Operator,
    };
    let mut der = Vec::new();
    std::fs::File::open(input.certificate)
        .and_then(|f| f.take(65537).read_to_end(&mut der))
        .map_err(|_| Error::InvalidInput)?;
    if der.len() > 65536 {
        return Err(Error::InvalidInput);
    }
    let client = Client::login(site, input.port, der, &input.username, &input.password).await?;
    let actor = client.actor().0.clone();
    let result = execute(&client, input.command).await;
    let closed = client.logout().await;
    let value = result?;
    closed?;
    Ok(json!({"actor":actor,"result":value}))
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    match run().await {
        Ok(v) => {
            println!("{v}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            println!("{}", json!({"error":format!("{e:?}")}));
            ExitCode::FAILURE
        }
    }
}
