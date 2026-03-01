use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(name = "torc", about = "TORC: networked motor control over Ethernet")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Discover TORC nodes on the local network.
    Discover,
    /// Monitor a topic in real-time.
    Monitor {
        /// Topic path (e.g., /drive/status).
        topic: String,
    },
    /// Publish a message to a topic.
    Pub {
        /// Topic path.
        topic: String,
        /// JSON payload.
        payload: String,
    },
    /// Query and control PoE switch ports.
    Power {
        /// Optional: "cycle <node>" to power-cycle a node.
        action: Option<String>,
        node: Option<String>,
    },
    /// Flash firmware to a node over the network.
    Flash {
        /// Node name or ID.
        node: String,
        /// Path to firmware binary.
        firmware: String,
    },
    /// Show detailed info about a specific node.
    Info {
        /// Node name or ID.
        node: String,
    },
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt::init();
    let cli = Cli::parse();

    match cli.command {
        Command::Discover => {
            eprintln!("discovering TORC nodes...");
            // TODO: listen for Announce messages, print table
        }
        Command::Monitor { topic } => {
            eprintln!("monitoring {topic}...");
            // TODO: subscribe to topic, print decoded messages
        }
        Command::Pub { topic, payload } => {
            eprintln!("publishing to {topic}: {payload}");
            // TODO: encode and send
        }
        Command::Power { action, node } => {
            eprintln!("power: {action:?} {node:?}");
            // TODO: query switch or power-cycle
        }
        Command::Flash { node, firmware } => {
            eprintln!("flashing {node} with {firmware}");
            // TODO: OTA upload
        }
        Command::Info { node } => {
            eprintln!("info for {node}");
            // TODO: query node announce + heartbeat data
        }
    }
}
