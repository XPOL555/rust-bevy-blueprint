//! A minimal blueprint system prototype implemented in Rust using the Bevy game
//! engine and a lightweight ReactFlow editor.  The goal of this prototype is
//! to approximate Unreal Engine's visual scripting paradigm in a much simpler
//! form.  A small set of fixed events (`BeginPlay` and `EventTick`) can be
//! connected to custom nodes.  At the moment only one node type is
//! implemented: `PrintLog`, which prints a string to the runtime log when
//! executed.  In future iterations additional nodes could be added by
//! registering functions through the same mechanism used here.

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use anyhow::Result;
use bevy::prelude::*;
use bevy::tasks::IoTaskPool;
use log::info;
use once_cell::sync::Lazy;
use serde::{Deserialize, Serialize};
use warp::{Filter, Rejection, Reply};

const GRAPH_PATH: &str = "blueprints/last_graph.json";

/// A registry of functions that can be invoked from within a blueprint.  Each
/// function takes a list of `String` arguments and returns nothing.  The
/// registry allows the blueprint VM to look up functions by name at runtime.
#[derive(Default)]
struct BlueprintRegistry {
    functions: HashMap<String, Arc<dyn Fn(Vec<String>) + Send + Sync>>,
}

impl BlueprintRegistry {
    fn new() -> Self {
        Self { functions: HashMap::new() }
    }

    /// Register a new function under the given name.  If another function is
    /// already registered with the same name it will be overwritten.
    fn register<F>(&mut self, name: impl Into<String>, func: F)
    where
        F: Fn(Vec<String>) + Send + Sync + 'static,
    {
        self.functions.insert(name.into(), Arc::new(func));
    }

    /// Invoke a function by name.  If the function is not found this call is
    /// ignored.  In a production system you may want to return an error or
    /// propagate it to the caller.
    fn call(&self, name: &str, args: Vec<String>) {
        if let Some(fun) = self.functions.get(name) {
            fun(args);
        } else {
            info!("Blueprint function '{}' not found", name);
        }
    }
}

/// Global registry instance that stores all blueprint functions.  This is
/// initialized once at program startup and populated in `main`.  Using a
/// `Lazy` static ensures thread‑safe one‑time initialization.
static REGISTRY: Lazy<Mutex<BlueprintRegistry>> = Lazy::new(|| {
    Mutex::new(BlueprintRegistry::new())
});

/// The types of nodes that can appear in a blueprint.  Each variant
/// corresponds to a distinct unit of executable behaviour.  Additional node
/// types could be added here in the future.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
enum NodeType {
    /// Triggers when the game begins.  There is no associated data.
    #[serde(rename = "event_begin_play")]
    EventBeginPlay,
    /// Triggers once every frame.  There is no associated data.
    #[serde(rename = "event_tick")]
    EventTick,
    /// Prints the contained message to the log when executed.
    #[serde(rename = "print_log")]
    PrintLog { message: String },
}

/// The position of a node in the ReactFlow graph.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Position {
    pub x: f64,
    pub y: f64,
}

/// A node in the blueprint graph.  Nodes are stored with an id (UUID) so
/// edges can refer to them.  The `data` field from ReactFlow is parsed into
/// concrete node type fields by serde based on the `type` tag.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct RfNode {
    /// Unique identifier for the node.  ReactFlow generates this on the front
    /// end.  We treat it as an opaque string here but convert into Uuid when
    /// necessary.
    id: String,
    #[serde(flatten)]
    node_type: NodeType,
    position: Position,
}

/// A directed edge between two nodes in the graph.  The `source` and
/// `target` fields must reference valid node ids.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct RfEdge {
    id: String,
    source: String,
    target: String,
    #[serde(rename = "markerEnd")]
    marker_end: Option<serde_json::Value>,
}

/// A full blueprint consists of a list of nodes and a list of edges.  This
/// structure mirrors ReactFlow's exported graph format.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct RfGraph {
    nodes: Vec<RfNode>,
    edges: Vec<RfEdge>,
}

/// An internal representation of a compiled blueprint ready for execution.  We
/// map the event triggers to a list of executable actions that can be
/// executed when those events occur.  For now the only supported action is
/// printing a log message.
#[derive(Debug, Clone)]
struct ExecutableNode {
    node_type: NodeType,
    next_node_id: Option<String>,
}

#[derive(Default)]
struct BlueprintVm {
    begin_play_start_node_id: Option<String>,
    tick_start_node_id: Option<String>,
    executable_nodes: HashMap<String, ExecutableNode>,
}

impl BlueprintVm {
    /// Build a new VM from the ReactFlow graph definition.  This function
    /// extracts all print_log nodes connected to the two event nodes.
    fn from_rf_graph(graph: &RfGraph) -> Self {
        let mut executable_nodes: HashMap<String, ExecutableNode> = HashMap::new();
        let mut begin_play_start_node_id: Option<String> = None;
        let mut tick_start_node_id: Option<String> = None;

        // First, create all executable nodes from RfNodes
        for rf_node in &graph.nodes {
            executable_nodes.insert(
                rf_node.id.clone(),
                ExecutableNode {
                    node_type: rf_node.node_type.clone(),
                    next_node_id: None,
                },
            );
        }

        // Then, process edges to establish connections and identify start nodes
        for edge in &graph.edges {
            if let Some(source_node) = executable_nodes.get_mut(&edge.source) {
                match &source_node.node_type {
                    NodeType::EventBeginPlay => {
                        begin_play_start_node_id = Some(edge.target.clone());
                    }
                    NodeType::EventTick => {
                        tick_start_node_id = Some(edge.target.clone());
                    }
                    NodeType::PrintLog { .. } => {
                        source_node.next_node_id = Some(edge.target.clone());
                    }
                }
            }
        }

        Self {
            begin_play_start_node_id,
            tick_start_node_id,
            executable_nodes,
        }
    }

    /// Execute all actions attached to the begin play event.  Each action
    /// resolves the function in the global registry and calls it with the
    /// appropriate arguments.
    fn run_begin_play(&self) {
        if let Some(start_node_id) = &self.begin_play_start_node_id {
            self.execute_sequence(start_node_id);
        }
    }

    /// Execute all actions attached to the tick event.  This should be run
    /// every frame in the Bevy update loop.
    fn run_tick(&self) {
        if let Some(start_node_id) = &self.tick_start_node_id {
            self.execute_sequence(start_node_id);
        }
    }

    fn execute_sequence(&self, start_node_id: &str) {
        let mut current_node_id = Some(start_node_id.to_string());
        let registry = REGISTRY.lock().unwrap();

        while let Some(node_id) = current_node_id {
            if let Some(node) = self.executable_nodes.get(&node_id) {
                match &node.node_type {
                    NodeType::PrintLog { message } => {
                        registry.call("print_log", vec![message.clone()]);
                    }
                    _ => {
                        // Other node types can be handled here
                    }
                }
                current_node_id = node.next_node_id.clone();
            } else {
                current_node_id = None; // Node not found, stop execution
            }
        }
    }
}

/// A resource wrapper for the blueprint VM so that Bevy systems can access
/// and update it.  We store the VM behind an `Arc<Mutex<...>>` because the
/// warp web server runs on a separate thread and needs to mutate the same
/// data.
#[derive(Clone, Resource, Default)]
struct BlueprintResource {
    vm: Arc<Mutex<BlueprintVm>>,
}

/// This system runs once at startup and triggers the begin play actions.  It
/// reads the current blueprint from the resource and calls `run_begin_play`.
fn begin_play_system(blueprint: Res<BlueprintResource>) {
    let vm = blueprint.vm.lock().unwrap();
    vm.run_begin_play();
}

/// This system runs every frame and triggers the tick actions.  It will do
/// nothing if no blueprint has been submitted yet.
fn tick_system(blueprint: Res<BlueprintResource>) {
    let vm = blueprint.vm.lock().unwrap();
    vm.run_tick();
}

async fn handle_get_graph() -> Result<impl Reply, Rejection> {
    match sync_fs::read_to_string(GRAPH_PATH) {
        Ok(s) => {
            let graph: RfGraph = serde_json::from_str(&s).unwrap_or_default();
            Ok(warp::reply::json(&graph).into_response())
        }
        Err(_) => Ok(warp::reply::json(&RfGraph::default()).into_response()),
    }
}

async fn handle_save_graph(
    graph: RfGraph,
    resource: BlueprintResource,
) -> Result<impl Reply, Rejection> {
    let json = serde_json::to_string_pretty(&graph).unwrap();
    // crea la cartella se serve
    if let Some(parent) = PathBuf::from(GRAPH_PATH).parent() {
        sync_fs::create_dir_all(parent).ok();
    }
    sync_fs::write(GRAPH_PATH, json).unwrap();
    info!("💾 Blueprint saved to {}", GRAPH_PATH);

    // After saving, update the blueprint VM in memory
    let new_vm = BlueprintVm::from_rf_graph(&graph);
    let mut vm_guard = resource.vm.lock().unwrap();
    *vm_guard = new_vm;
    info!("🔄 Blueprint VM updated in memory");

    Ok(warp::reply::with_status(
        "Blueprint saved and updated",
        warp::http::StatusCode::OK,
    ).into_response())
}

fn load_graph_at_startup() -> Option<RfGraph> {
    sync_fs::read_to_string(GRAPH_PATH)
        .ok()
        .and_then(|s| serde_json::from_str::<RfGraph>(&s).ok())
}

use std::fs as sync_fs;
use std::thread;
use tokio::fs as async_fs;
use tokio::runtime::Runtime;
use bytes::Bytes;
use warp::hyper::Body;

//locally usable if you want to run the frontend in development mode separately (vite exposes the proxy)
const NO_FRONTEND: bool = false;

fn start_frontend_server(resource: BlueprintResource) {
    thread::spawn(move || {
        let rt = Runtime::new().unwrap();
        rt.block_on(async {
            let with_resource = warp::any().map(move || resource.clone());

            // GET /api/graph -> current JSON (if it exists)
            let get_graph = warp::path!("api" / "graph")
                .and(warp::get())
                .and_then(handle_get_graph);

            // POST /api/graph -> save to disk and update VM
            let save_graph = warp::path!("api" / "graph")
                .and(warp::post())
                .and(warp::body::json())
                .and(with_resource)
                .and_then(handle_save_graph);

            let api_routes = get_graph.or(save_graph);

            let frontend_routes = if NO_FRONTEND {
                warp::any().map(|| warp::reply::Response::new(Body::from(""))).boxed()
            } else {
                warp::fs::dir("frontend/dist")
                    .map(|reply: warp::fs::File| {
                        reply.into_response()
                    })
                    .boxed()
            };

            let final_routes = api_routes.or(frontend_routes).with(warp::log("combined"));

            info!("🌐 Combined server listening on http://localhost:3030");
            warp::serve(final_routes).run(([127, 0, 0, 1], 3030)).await;
        });
    });
}




fn main() -> Result<()> {
    // Initialize a simple logger so that `info!` calls produce output to stdout.
    simple_logger::SimpleLogger::new()
        .with_level(log::LevelFilter::Info)
        .init()
        .unwrap();

    // Register the print_log function so the VM can find it by name.
    {
        let mut registry = REGISTRY.lock().unwrap();
        registry.register("print_log", |args: Vec<String>| {
            if let Some(msg) = args.get(0) {
                info!("[Blueprint] {}", msg);
            }
        });
    }

    // Load the last saved graph, if any.
    let initial_vm = if let Some(graph) = load_graph_at_startup() {
        info!("📄 Loaded initial blueprint from {}", GRAPH_PATH);
        BlueprintVm::from_rf_graph(&graph)
    } else {
        info!("📄 No initial blueprint found, starting with an empty one.");
        BlueprintVm::default()
    };

    // Shared blueprint state between Bevy and the warp server.
    let blueprint_resource = BlueprintResource {
        vm: Arc::new(Mutex::new(initial_vm)),
    };

    // Start the web servers in separate threads.
    start_frontend_server(blueprint_resource.clone());

    // Build the Bevy app.
    App::new()
        .insert_resource(blueprint_resource)
        .add_plugins(DefaultPlugins)
        .add_systems(Startup, begin_play_system)
        .add_systems(Update, tick_system)
        .run();

    Ok(())
}

