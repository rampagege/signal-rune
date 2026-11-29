//! Spike CLI: link to a Signal account as a secondary device with presage, then send and receive.
//!
//! Answers one question: does pure-Rust presage still link, sync and exchange messages against
//! Signal's production servers today? Use a test account — a linked device reads every message.
//!
//! ```sh
//! export SR_DB_PASSPHRASE='...'   # SQLCipher key for the local store
//! cargo run -p sr-backend -- link          # prints a QR; scan it in Signal > Settings > Linked devices
//! cargo run -p sr-backend -- sync          # drain the queue, print messages
//! cargo run -p sr-backend -- contacts
//! cargo run -p sr-backend -- send --to <ACI-UUID> "你好 from Rune"
//! cargo run -p sr-backend -- listen        # stay connected, print as messages arrive
//! ```

use std::path::PathBuf;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use anyhow::{Context as _, bail};
use clap::{Parser, Subcommand};
use futures::channel::oneshot;
use futures::{StreamExt, future, pin_mut};
use presage::libsignal_service::configuration::SignalServers;
use presage::libsignal_service::content::{Content, ContentBody, DataMessage};
use presage::libsignal_service::protocol::ServiceId;
use presage::manager::Registered;
use presage::model::contacts::Contact;
use presage::model::identity::OnNewIdentity;
use presage::model::messages::Received;
use presage::proto::SyncMessage;
use presage::proto::sync_message::{Content as SyncContent, Sent};
use presage::store::ContentsStore as _;
use presage::Manager;
use presage_store_sqlite::SqliteStore;

#[derive(Parser)]
#[command(about = "signal-rune backend spike (presage)")]
struct Args {
    /// Local store path (SQLCipher). Defaults to the OS data dir.
    #[arg(long, global = true)]
    db: Option<PathBuf>,
    /// SQLCipher passphrase for the local store.
    #[arg(long, env = "SR_DB_PASSPHRASE", hide_env_values = true, global = true)]
    passphrase: Option<String>,
    /// Allow an unencrypted store (identity keys on disk in the clear). Spike use only.
    #[arg(long, global = true)]
    insecure_no_passphrase: bool,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Link as a secondary device: prints a provisioning QR to scan with the phone.
    Link {
        #[arg(long, default_value = "signal-rune spike")]
        name: String,
    },
    /// Ask the server who this device is.
    Whoami,
    /// Pull contacts/groups from Storage Service, drain the message queue, print what arrives.
    Sync,
    /// List contacts in the local store.
    Contacts,
    /// Send a text to an ACI (bare UUID).
    Send {
        #[arg(long)]
        to: String,
        text: String,
    },
    /// Stay connected and print messages as they arrive (Ctrl-C to stop).
    Listen,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "warn".into()))
        .with_writer(std::io::stderr)
        .init();
    let args = Args::parse();

    let passphrase = match (&args.passphrase, args.insecure_no_passphrase) {
        (Some(p), _) if !p.is_empty() => Some(p.as_str()),
        (_, true) => {
            eprintln!("warning: unencrypted store; identity keys are written in the clear");
            None
        }
        _ => bail!("set SR_DB_PASSPHRASE (or pass --insecure-no-passphrase for a throwaway store)"),
    };
    let db = match args.db {
        Some(p) => p,
        None => directories::ProjectDirs::from("dev", "signal-rune", "sr-spike")
            .context("no home directory")?
            .data_dir()
            .join("presage.db3"),
    };
    if let Some(dir) = db.parent() {
        std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    }
    let started = Instant::now();
    let store = SqliteStore::open_with_passphrase(&db.to_string_lossy(), passphrase, OnNewIdentity::Trust)
        .await
        .with_context(|| format!("opening store {}", db.display()))?;
    eprintln!("store {} opened in {:?}", db.display(), started.elapsed());

    // presage's futures are !Send; run them on one thread.
    let local = tokio::task::LocalSet::new();
    local.run_until(run(args.cmd, store)).await
}

async fn run(cmd: Cmd, store: SqliteStore) -> anyhow::Result<()> {
    match cmd {
        Cmd::Link { name } => link(store, name).await,
        Cmd::Whoami => {
            let manager = Manager::load_registered(store).await?;
            println!("{:?}", manager.whoami().await?);
            Ok(())
        }
        Cmd::Sync => {
            let manager = Manager::load_registered(store).await?;
            let t = Instant::now();
            match manager.sync_from_storage_service().await {
                Ok(()) => eprintln!("storage service sync in {:?}", t.elapsed()),
                Err(e) => eprintln!("storage service sync failed: {e}"),
            }
            receive(manager, true).await
        }
        Cmd::Contacts => {
            let manager = Manager::load_registered(store).await?;
            let mut n = 0;
            for Contact { name, uuid, phone_number, .. } in manager.store().contacts().await?.flatten() {
                let phone = phone_number.map(|p| p.to_string()).unwrap_or_default();
                println!("{uuid}  {phone:>16}  {name}");
                n += 1;
            }
            eprintln!("{n} contacts");
            Ok(())
        }
        Cmd::Send { to, text } => {
            let mut manager = Manager::load_registered(store).await?;
            let recipient = if to == "self" {
                // Note to Self: our own ACI.
                ServiceId::Aci(manager.registration_data().service_ids.aci.into())
            } else {
                ServiceId::parse_from_service_id_string(&to)
                    .with_context(|| format!("not a service id: {to} (expected an ACI UUID or `self`)"))?
            };
            // Keep the receive side running while sending, as presage-cli does: it processes
            // session/sync traffic the send may depend on.
            tokio::task::spawn_local(receive(manager.clone(), false));
            let timestamp = now_millis();
            let message = DataMessage { body: Some(text), timestamp: Some(timestamp), ..Default::default() };
            let t = Instant::now();
            manager.send_message(recipient, message, timestamp).await?;
            println!("sent in {:?} (timestamp {timestamp})", t.elapsed());
            Ok(())
        }
        Cmd::Listen => {
            let manager = Manager::load_registered(store).await?;
            receive(manager, false).await
        }
    }
}

async fn link(store: SqliteStore, name: String) -> anyhow::Result<()> {
    let (url_tx, url_rx) = oneshot::channel();
    let t = Instant::now();
    let png = std::env::temp_dir().join(format!("sr-link-qr-{}.png", std::process::id()));
    let png_shown = png.clone();
    let (linked, ()) = future::join(
        Manager::link_secondary_device(store, SignalServers::Production, name, url_tx),
        async move {
            match url_rx.await {
                Ok(url) => {
                    eprintln!("provisioning URL from server in {:?}", t.elapsed());
                    if let Err(e) = show_qr(url.as_str(), &png_shown) {
                        eprintln!("could not draw QR: {e}");
                    }
                }
                Err(_) => eprintln!("linking cancelled before a provisioning URL arrived"),
            }
        },
    )
    .await;
    // The provisioning QR is single-use; don't leave it on disk.
    let _ = std::fs::remove_file(&png);
    let manager = linked.context("linking failed")?;
    println!("linked in {:?}: device id {}", t.elapsed(), manager.device_id());
    println!("{:?}", manager.whoami().await?);
    Ok(())
}

/// Draws the provisioning QR compactly in the terminal (two modules per character row) and, on
/// macOS, also opens it as a PNG in Preview in case the terminal is too small or light-themed.
fn show_qr(url: &str, png: &std::path::Path) -> anyhow::Result<()> {
    use qrcode::render::unicode::Dense1x2;
    let code = qrcode::QrCode::new(url.as_bytes())?;
    // Inverted for dark terminals: light modules are drawn, dark ones are the background.
    let art = code.render::<Dense1x2>().dark_color(Dense1x2::Light).light_color(Dense1x2::Dark).quiet_zone(true).build();
    println!("\nScan with Signal on the phone: Settings > Linked devices > Link new device (+)\n");
    println!("{art}\n");
    let img = code.render::<image::Luma<u8>>().min_dimensions(480, 480).build();
    img.save(png)?;
    if cfg!(target_os = "macos") && std::process::Command::new("open").arg(png).status().is_ok_and(|s| s.success()) {
        println!("(also opened in Preview: {})", png.display());
    }
    println!("Waiting for the phone to approve…");
    Ok(())
}

async fn receive(mut manager: Manager<SqliteStore, Registered>, stop_when_empty: bool) -> anyhow::Result<()> {
    let t = Instant::now();
    let messages = manager.receive_messages().await.context("opening message stream")?;
    pin_mut!(messages);
    let mut count = 0usize;
    while let Some(item) = messages.next().await {
        match item {
            Received::QueueEmpty => {
                eprintln!("queue drained: {count} envelopes in {:?}", t.elapsed());
                if stop_when_empty {
                    break;
                }
            }
            Received::DecryptionError(sender) => {
                eprintln!("decryption failed from {}", sender.service_id_string());
            }
            Received::Content(content) => {
                count += 1;
                print_content(&content);
            }
        }
    }
    Ok(())
}

fn print_content(c: &Content) {
    let from = c.metadata.sender.service_id_string();
    let ts = c.metadata.client_timestamp.with_timezone(&chrono::Local).format("%m-%d %H:%M:%S");
    match &c.body {
        ContentBody::DataMessage(DataMessage { body: Some(body), group_v2, .. }) => {
            let place = if group_v2.is_some() { " [group]" } else { "" };
            println!("{ts} {from}{place}: {body}");
        }
        ContentBody::SynchronizeMessage(SyncMessage {
            content:
                Some(SyncContent::Sent(Sent {
                    message: Some(DataMessage { body: Some(body), group_v2, .. }),
                    destination_service_id,
                    destination_service_id_binary,
                    ..
                })),
            ..
        }) => {
            // Newer clients fill only the binary form of the destination.
            let to = destination_service_id
                .clone()
                .or_else(|| {
                    destination_service_id_binary
                        .as_deref()
                        .and_then(ServiceId::parse_from_service_id_binary)
                        .map(|id| id.service_id_string())
                })
                .unwrap_or_else(|| if group_v2.is_some() { "group".into() } else { "?".into() });
            println!("{ts} me -> {to}: {body}");
        }
        other => println!("{ts} {from}: <{}>", kind(other)),
    }
}

fn kind(body: &ContentBody) -> &'static str {
    match body {
        ContentBody::DataMessage(_) => "data (no text)",
        ContentBody::SynchronizeMessage(_) => "sync",
        ContentBody::CallMessage(_) => "call",
        ContentBody::ReceiptMessage(_) => "receipt",
        ContentBody::TypingMessage(_) => "typing",
        ContentBody::StoryMessage(_) => "story",
        ContentBody::EditMessage(_) => "edit",
        _ => "other",
    }
}

fn now_millis() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).expect("clock before 1970").as_millis() as u64
}
