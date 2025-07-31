//! A minimal blueprint system prototype implemented in Rust using the Bevy game
//! engine and a lightweight ReactFlow editor.  The goal of this prototype is
//! to approximate Unreal Engine's visual scripting paradigm in a much simpler
//! form.  A small set of fixed events (`BeginPlay` and `EventTick`) can be
//! connected to custom nodes.  At the moment only one node type is
//! implemented: `PrintLog`, which prints a string to the runtime log when
//! executed.  In future iterations additional nodes could be added by
//! registering functions through the same mechanism used here.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result};
use bevy::prelude::*;
use log::info;
use once_cell::sync::Lazy;
use serde::Deserialize;
use serde_json::Value;
use tokio::sync::mpsc;
use uuid::Uuid;
use warp::Filter;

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
#[derive(Debug, Clone, Deserialize)]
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

/// A node in the blueprint graph.  Nodes are stored with an id (UUID) so
/// edges can refer to them.  The `data` field from ReactFlow is parsed into
/// concrete node type fields by serde based on the `type` tag.
#[derive(Debug, Clone, Deserialize)]
struct RfNode {
    /// Unique identifier for the node.  ReactFlow generates this on the front
    /// end.  We treat it as an opaque string here but convert into Uuid when
    /// necessary.
    id: String,
    #[serde(flatten)]
    node_type: NodeType,
}

/// A directed edge between two nodes in the graph.  The `source` and
/// `target` fields must reference valid node ids.
#[derive(Debug, Clone, Deserialize)]
struct RfEdge {
    id: String,
    source: String,
    target: String,
}

/// A full blueprint consists of a list of nodes and a list of edges.  This
/// structure mirrors ReactFlow's exported graph format.
#[derive(Debug, Clone, Deserialize)]
struct RfGraph {
    nodes: Vec<RfNode>,
    edges: Vec<RfEdge>,
}

/// An internal representation of a compiled blueprint ready for execution.  We
/// map the event triggers to a list of executable actions that can be
/// executed when those events occur.  For now the only supported action is
/// printing a log message.
#[derive(Default)]
struct BlueprintVm {
    /// Actions to run when the `BeginPlay` event triggers.
    begin_play_actions: Vec<PrintLogAction>,
    /// Actions to run every frame when the `EventTick` event triggers.
    tick_actions: Vec<PrintLogAction>,
}

/// A compiled action representing a call to the `print_log` function with a
/// message.  We store the function name separately so future action types
/// could point to other registered functions.
#[derive(Clone)]
struct PrintLogAction {
    function_name: String,
    message: String,
}

impl BlueprintVm {
    /// Build a new VM from the ReactFlow graph definition.  This function
    /// extracts all print_log nodes connected to the two event nodes.
    fn from_rf_graph(graph: RfGraph) -> Self {
        // Build a map of node id to node type for quick lookup.
        let mut node_map: HashMap<String, &RfNode> = HashMap::new();
        for node in &graph.nodes {
            node_map.insert(node.id.clone(), node);
        }
        // Determine which nodes are connected to the event nodes via edges.
        let mut begin_play_actions = Vec::new();
        let mut tick_actions = Vec::new();
        for edge in &graph.edges {
            if let (Some(source_node), Some(target_node)) = (
                node_map.get(&edge.source),
                node_map.get(&edge.target),
            ) {
                match (&source_node.node_type, &target_node.node_type) {
                    // If an event node points to a print_log node, record the action.
                    (NodeType::EventBeginPlay, NodeType::PrintLog { message }) => {
                        begin_play_actions.push(PrintLogAction {
                            function_name: "print_log".to_string(),
                            message: message.clone(),
                        });
                    }
                    (NodeType::EventTick, NodeType::PrintLog { message }) => {
                        tick_actions.push(PrintLogAction {
                            function_name: "print_log".to_string(),
                            message: message.clone(),
                        });
                    }
                    _ => {
                        // For unsupported combinations we simply ignore the edge.
                    }
                }
            }
        }
        Self {
            begin_play_actions,
            tick_actions,
        }
    }

    /// Execute all actions attached to the begin play event.  Each action
    /// resolves the function in the global registry and calls it with the
    /// appropriate arguments.
    fn run_begin_play(&self) {
        let registry = REGISTRY.lock().unwrap();
        for action in &self.begin_play_actions {
            registry.call(&action.function_name, vec![action.message.clone()]);
        }
    }

    /// Execute all actions attached to the tick event.  This should be run
    /// every frame in the Bevy update loop.
    fn run_tick(&self) {
        let registry = REGISTRY.lock().unwrap();
        for action in &self.tick_actions {
            registry.call(&action.function_name, vec![action.message.clone()]);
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

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    // Initialize a simple logger so that `info!` calls produce output to stdout.
    simple_logger::SimpleLogger::new()
        .with_level(log::LevelFilter::Info)
        .init()
        .unwrap();

    // Register the print_log function so the VM can find it by name.  In a
    // larger system you might discover these via procedural macros or
    // reflection.  For this prototype we do it manually.
    {
        let mut registry = REGISTRY.lock().unwrap();
        registry.register("print_log", |args: Vec<String>| {
            if let Some(msg) = args.get(0) {
                info!("[Blueprint] {}", msg);
            }
        });
    }

    // Shared blueprint state between Bevy and the warp server.
    let blueprint_resource = BlueprintResource {
        vm: Arc::new(Mutex::new(BlueprintVm::default())),
    };

    // Clone for the server closure.
    let server_blueprint = blueprint_resource.clone();

    // Spawn the warp server on a separate asynchronous task.  It serves the
    // ReactFlow editor and accepts POSTed blueprint graphs from the browser.
    tokio::task::spawn(async move {
        // Serve static files from the `frontend/dist` directory.  When the
        // frontend is built with a tool like Vite or Create React App the
        // compiled assets will reside in that folder.  In development you
        // might instead proxy to a dev server.
        let static_files = warp::fs::dir("frontend/dist");

        // Endpoint for uploading a blueprint JSON.  Clients should send the
        // ReactFlow graph as the request body.  Upon success we rebuild the
        // blueprint VM and update the shared resource.
        let blueprint_api = warp::path("blueprint")
            .and(warp::post())
            .and(warp::body::json())
            .and_then(move |graph: RfGraph| {
                // Clone so that we can move into async closure.
                let vm_arc = server_blueprint.vm.clone();
                async move {
                    // Compile the graph into a VM.
                    let vm = BlueprintVm::from_rf_graph(graph);
                    // Replace the stored VM.  Lock the mutex and swap.
                    let mut guard = vm_arc.lock().unwrap();
                    *guard = vm;
                    Ok::<_, warp::Rejection>(warp::reply::with_status(
                        "Blueprint updated", warp::http::StatusCode::OK,
                    ))
                }
            });

        // Combine the routes.  The order matters; the API route comes first.
        let routes = blueprint_api.or(static_files);
        // Start the server on localhost:3030.  If this port is occupied you
        // should pick another one.
        warp::serve(routes).run(([127, 0, 0, 1], 3030)).await;
    });


    tokio::signal::ctrl_c().await.expect("failed to listen for ctrl_c");
    // Build the Bevy app.  We add our blueprint resource as a resource so
    // systems can access it.  We schedule a startup system to run begin play
    // actions once, and a regular system that fires every frame to run tick
    // actions.
    App::new()
        .insert_resource(blueprint_resource)
        .add_plugins(DefaultPlugins)
        // In Bevy 0.12 the recommended way to register systems is via
        // `add_systems` with a schedule label.  The `Startup` schedule runs
        // exactly once before the first frame, and `Update` runs every frame.
        .add_systems(Startup, begin_play_system)
        .add_systems(Update, tick_system)
        .run();

    Ok(())
}
