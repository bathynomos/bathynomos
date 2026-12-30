//! `bathynomos-home`: the home service
//! ([ADR 0085](../../../docs/adr/0085-the-home-service.md)), and the commands that speak to it.

use std::io::{self, IsTerminal as _, Write as _};
use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::{Context as _, anyhow, bail};
use bathynomos_book_files::{Shelf, Work, read_confined};
use bathynomos_game_files::chd::READ_DISC;
use bathynomos_home::control::{
    Answer, Book, Connection, Control, Device, Request, Series, Status, Unanswered,
};
use bathynomos_home::service::Service;
use bathynomos_home::settings::{Name, Settings, Size};
use bathynomos_id::is_bidi_format;
use bathynomos_peer::{DeviceKind, Network};
use clap::{Arg, Args, CommandFactory as _, FromArgMatches as _, Parser, Subcommand};
use tokio::signal::unix::{SignalKind, signal};
use tracing_subscriber::EnvFilter;

/// The home service of BathynomOS: keeps the saves and the games of the consoles of a home.
#[derive(Parser)]
#[command(version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Run the service until it is told to stop.
    Serve(ServeArgs),
    /// Show the service that runs.
    Status(DataArgs),
    /// Pair the service that runs with a console, to put it in its home, or with an application.
    Pair(PairArgs),
    /// List the devices of the home.
    Devices(DataArgs),
    /// List the books of the directory of books.
    Books(DataArgs),
    /// Choose the player who reads on an application, when the home has several.
    Reader(ReaderArgs),
    /// Take a device out of the home, for every other device too.
    Remove(RemoveArgs),
}

#[derive(Args)]
struct DataArgs {
    /// The directory where the service keeps everything.
    #[arg(
        long,
        value_name = "DIRECTORY",
        env = "BATHYNOMOS_HOME_DATA",
        default_value = "/var/lib/bathynomos-home"
    )]
    data: PathBuf,
}

#[derive(Args)]
struct PairArgs {
    #[command(flatten)]
    data: DataArgs,
    /// Pair with an application, such as that of a phone or an e-reader, which reads the books.
    #[arg(long)]
    application: bool,
}

#[derive(Args)]
struct ReaderArgs {
    #[command(flatten)]
    data: DataArgs,
    /// The name of the application, or the start of its key, as `devices` shows them.
    device: String,
    /// The name of the player, or the start of an id of theirs.
    player: String,
}

#[derive(Args)]
struct RemoveArgs {
    #[command(flatten)]
    data: DataArgs,
    /// The name of the device, or the start of its key, as `devices` shows them.
    device: String,
}

#[derive(Args)]
struct ServeArgs {
    #[command(flatten)]
    data: DataArgs,
    /// A directory of games to offer to the consoles. It is only read.
    #[arg(long, value_name = "DIRECTORY", env = "BATHYNOMOS_HOME_GAMES")]
    games: Option<PathBuf>,
    /// A directory of books. It is only read.
    #[arg(long, value_name = "DIRECTORY", env = "BATHYNOMOS_HOME_BOOKS")]
    books: Option<PathBuf>,
    /// What the consoles call this service [default: the name of the machine].
    #[arg(long, env = "BATHYNOMOS_HOME_NAME")]
    name: Option<Name>,
    /// Addresses to answer besides those of the local network, such as 10.8.0.0/24 for a
    /// private tunnel. Several are separated by commas.
    #[arg(
        long,
        value_name = "RANGE",
        env = "BATHYNOMOS_HOME_ALLOW",
        value_delimiter = ','
    )]
    allow: Vec<Network>,
    /// What the earlier saves of all games may take, in K, M, G or T.
    #[arg(
        long,
        value_name = "SIZE",
        env = "BATHYNOMOS_HOME_HISTORY_LIMIT",
        default_value = "20G"
    )]
    history_limit: Size,
}

impl ServeArgs {
    fn settings(self) -> anyhow::Result<Settings> {
        let name = match self.name {
            Some(name) => name,
            None => Name::of_the_machine()
                .context("the name of this machine cannot be used, so give one with --name")?,
        };
        Ok(Settings {
            data: self.data.data,
            games: self.games,
            books: self.books,
            name,
            allow: self.allow,
            history_limit: self.history_limit,
        })
    }
}

fn main() -> ExitCode {
    let task = std::env::args_os().nth(1);
    if task.as_deref() == Some(READ_DISC.as_ref()) {
        return bathynomos_game_files::read_disc();
    }
    if let Some(work) = task.as_deref().and_then(Work::asked) {
        return read_confined(work);
    }
    let command = Cli::command().mut_subcommands(|command| command.mut_args(unless_empty));
    let cli = Cli::from_arg_matches(&command.get_matches()).unwrap_or_else(|error| error.exit());
    let done = match cli.command {
        Command::Serve(args) => serve(args),
        Command::Status(args) => status(&args),
        Command::Pair(args) => pair(&args),
        Command::Devices(args) => devices(&args),
        Command::Books(args) => books(&args),
        Command::Reader(args) => choose_reader(args),
        Command::Remove(args) => remove(args),
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("bathynomos-home: {error:#}");
            ExitCode::FAILURE
        }
    }
}

/// Leaves out the environment variable of an argument when it is empty, as a file of settings
/// writes one that is not set.
fn unless_empty(arg: Arg) -> Arg {
    let value = arg.get_env().and_then(std::env::var_os);
    if value.is_some_and(|value| value.is_empty()) {
        arg.env(None::<&str>)
    } else {
        arg
    }
}

fn serve(args: ServeArgs) -> anyhow::Result<()> {
    start_log();
    let runtime = tokio::runtime::Runtime::new().context("cannot start")?;
    let (mut ended, mut interrupted) = {
        let _guard = runtime.enter();
        // First, since the first process of a container is only stopped by the signals it asks
        // for.
        let asked = |kind| signal(kind).context("cannot wait for the end");
        (
            asked(SignalKind::terminate())?,
            asked(SignalKind::interrupt())?,
        )
    };
    let settings = args.settings()?;
    settings.prepare()?;
    let control = Control::take(&settings.data)?;
    let (service, work) = Service::new(settings)?;
    control
        .serve(move |connection, request| service.answer(connection, request))
        .context("cannot answer the terminal")?;
    let stop = async {
        tokio::select! {
            _ = ended.recv() => {}
            _ = interrupted.recv() => {}
        }
        tracing::info!("stops");
    };
    let ended = runtime.block_on(work.run(stop));
    // What is being read may be large, and nothing here is lost by being cut.
    runtime.shutdown_background();
    Ok(ended?)
}

/// Logs to stderr, without the time where the journal adds it.
fn start_log() {
    let log = tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .with_writer(std::io::stderr)
        .with_ansi(std::io::stderr().is_terminal())
        .with_target(false);
    if std::env::var_os("JOURNAL_STREAM").is_some() {
        log.without_time().init();
    } else {
        log.init();
    }
}

/// Asks the service that runs one thing.
fn ask(args: &DataArgs, request: &Request) -> anyhow::Result<Answer> {
    expected(Connection::open(&args.data)?.ask(request)?)
}

/// An answer, unless it says that the request failed.
fn expected(answer: Answer) -> anyhow::Result<Answer> {
    match answer {
        Answer::Failed { reason } => bail!(printable(&reason)),
        answer => Ok(answer),
    }
}

/// What an answer to another request means: the service is of another version.
fn misunderstood() -> anyhow::Error {
    anyhow!("the service that runs answers something else. Restart it if it was updated")
}

fn status(args: &DataArgs) -> anyhow::Result<()> {
    let Answer::Status(status) = ask(args, &Request::Status)? else {
        return Err(misunderstood());
    };
    show(&status);
    Ok(())
}

fn show(status: &Status) {
    println!("Name:     {}", status.name);
    println!("Version:  {}", status.version);
    println!(
        "Data:     {}, room for {}",
        status.data.display(),
        Size(status.room)
    );
    if let Some(games) = &status.games {
        println!("Games:    {}", games.display());
    }
    if let Some(books) = &status.books {
        let directory = books.directory.display();
        match &books.refused {
            Some(why) => println!("Books:    {directory}, none can be read: {why}"),
            None => println!("Books:    {directory}, {} so far", books.count),
        }
    }
    if let Some(port) = status.port {
        println!("Port:     {port} (UDP)");
    }
    let networks = [&["the network of the home".to_owned()], &*status.networks].concat();
    println!("Answers:  {}", networks.join(", "));
}

fn pair(args: &PairArgs) -> anyhow::Result<()> {
    let kind = if args.application {
        DeviceKind::Application
    } else {
        DeviceKind::Console
    };
    let mut connection = Connection::open(&args.data.data)?;
    let mut answer = connection.ask(&Request::Pair { kind })?;
    connection.wait_for_a_person()?;
    loop {
        match expected(answer)? {
            Answer::Waiting if args.application => {
                println!("In the application, choose to add this service.");
                println!("It will read the books, and see neither saves nor games.");
            }
            Answer::Waiting => {
                println!(
                    "On the console, open Settings, Network, My devices, Add a console, and choose this service."
                );
            }
            Answer::Compare { digits, name } => {
                let (first, last) = digits.split_at_checked(3).unwrap_or((&digits, ""));
                println!("\n\"{name}\" has to show the same digits:\n\n    {first} {last}\n");
                let are_the_same = agrees("Are they the same? [y/N] ")?;
                connection.send(&Request::Compared { are_the_same })?;
                if are_the_same {
                    println!("Now say so on \"{name}\" too.");
                }
            }
            Answer::Paired { name, players } => {
                println!("Paired with \"{name}\".");
                if !players.is_empty() {
                    println!(
                        "Say with `bathynomos-home reader` who reads on it: {}.",
                        printable(&players.join(", "))
                    );
                }
                if !args.application {
                    println!("The other consoles of its home follow by themselves.");
                }
                return Ok(());
            }
            _ => return Err(misunderstood()),
        }
        answer = connection.receive()?.ok_or(Unanswered::Stopped)?;
    }
}

/// Asks the person at the terminal. Only a yes is one.
fn agrees(question: &str) -> io::Result<bool> {
    print!("{question}");
    io::stdout().flush()?;
    let mut line = String::new();
    io::stdin().read_line(&mut line)?;
    Ok(["y", "yes"].contains(&line.trim().to_ascii_lowercase().as_str()))
}

fn devices(args: &DataArgs) -> anyhow::Result<()> {
    let Answer::Devices { devices } = ask(args, &Request::Devices)? else {
        return Err(misunderstood());
    };
    if devices.is_empty() {
        println!(
            "No device yet. `bathynomos-home pair` pairs this service with a console, and `bathynomos-home pair --application` with an application."
        );
    }
    let width = devices
        .iter()
        .map(|device| device.name.chars().count())
        .max();
    for device in &devices {
        println!(
            "{:width$}  {}",
            device.name,
            line(device),
            width = width.unwrap_or(0)
        );
    }
    Ok(())
}

fn books(args: &DataArgs) -> anyhow::Result<()> {
    let mut connection = Connection::open(&args.data)?;
    let mut answer = connection.ask(&Request::Books)?;
    // The service does not wait for whoever reads them.
    let mut lines = Vec::new();
    loop {
        match expected(answer)? {
            Answer::Series(series) => lines.push(told_series(&series)),
            Answer::Book(book) => lines.push(told_book(&book)),
            Answer::NoMoreBooks => break,
            _ => return Err(misunderstood()),
        }
        answer = connection.receive()?.ok_or(Unanswered::Stopped)?;
    }
    if lines.is_empty() {
        println!("No book yet. A new file is read once it has stayed the same for a while.");
    }
    let mut output = io::stdout().lock();
    for line in &lines {
        match writeln!(output, "{line}") {
            Err(error) if error.kind() == io::ErrorKind::BrokenPipe => break,
            written => written?,
        }
    }
    Ok(())
}

/// The line about a series: its title, its kind, who made it, and since when.
fn told_series(series: &Series) -> String {
    let edition = series.edition.as_deref().unwrap_or_default();
    let title = format!("{} {edition}", series.title);
    let shelf = match series.shelf {
        Shelf::Novels => "novels",
        Shelf::Manga => "manga",
        Shelf::Comics => "comics",
    };
    let year = series.year.map(|year| year.to_string()).unwrap_or_default();
    joined(&[title.trim(), shelf, &series.authors.join(", "), &year])
}

/// The line about a book, below that of its series.
fn told_book(book: &Book) -> String {
    let chapter = if book.is_chapter { "chapter " } else { "" };
    let number = format!("{chapter}{}", book.number);
    format!("    {}", joined(&[&number, &book.title, &book.path]))
}

/// The parts that are not empty, on one line.
fn joined(parts: &[&str]) -> String {
    let parts = parts.iter().filter(|part| !part.is_empty());
    parts
        .map(|part| printable(part))
        .collect::<Vec<_>>()
        .join(" · ")
}

/// A text of strangers without what would drive the terminal or reorder the line.
fn printable(text: &str) -> String {
    let is_unsafe = |character: char| character.is_control() || is_bidi_format(character);
    text.replace(is_unsafe, "\u{fffd}")
}

/// What a line says of a device after its name.
fn line(device: &Device) -> String {
    /// Enough to tell the devices of a home apart.
    const KEY_SHOWN: usize = 12;
    let kind = match device.kind {
        DeviceKind::Console => "console",
        DeviceKind::HomeService => "home service",
        DeviceKind::Application => "application",
        DeviceKind::Unknown => "device",
    };
    let state = match (device.is_undecided, device.is_connected) {
        (true, _) => "set aside until a console says whether it stays",
        (false, true) => "connected",
        (false, false) => "not connected",
    };
    let key = device.key.get(..KEY_SHOWN).unwrap_or(&device.key);
    let reader = match &device.reader {
        Some(reader) => format!(", \"{}\" reads on it", printable(reader)),
        None if device.needs_a_reader => {
            ", `bathynomos-home reader` chooses who reads on it".to_owned()
        }
        None => String::new(),
    };
    format!("{kind}  {key}  {state}{reader}")
}

fn choose_reader(args: ReaderArgs) -> anyhow::Result<()> {
    let request = Request::ChooseReader {
        device: args.device,
        player: args.player,
    };
    let Answer::Reads { device, player } = ask(&args.data, &request)? else {
        return Err(misunderstood());
    };
    println!("\"{}\" reads on \"{device}\".", printable(&player));
    Ok(())
}

fn remove(args: RemoveArgs) -> anyhow::Result<()> {
    let request = Request::Remove {
        device: args.device,
    };
    let Answer::Removed { name, kept } = ask(&args.data, &request)? else {
        return Err(misunderstood());
    };
    println!(
        "\"{name}\" is out of the home. The devices that know it are told as soon as they are connected."
    );
    if !kept.is_empty() {
        println!("It had added these, which stay: {}", kept.join(", "));
    }
    Ok(())
}
