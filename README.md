# Rust Blueprint System

A minimal blueprint system prototype implemented in Rust, inspired by Unreal Engine's visual scripting. This project features a ReactFlow-based web editor for creating and managing blueprints, with a Rust backend handling logic execution and persistence.

## Table of Contents

- [Features](#features)
- [Getting Started](#getting-started)
  - [Prerequisites](#prerequisites)
  - [Installation](#installation)
  - [Running the Application](#running-the-application)
- [Usage](#usage)
- [Project Structure](#project-structure)
- [Future Enhancements](#future-enhancements)
- [Contributing](#contributing)
- [License](#license)

## Features

-   **Visual Blueprint Editor:** A web-based editor built with React and ReactFlow, allowing intuitive drag-and-drop node manipulation.
-   **Event Nodes:** Includes `Begin Play` and `Event Tick` nodes to trigger blueprint execution.
-   **Print Log Node:** A custom node type that prints a specified message to the console when executed.
-   **Sequential Execution:** Supports connecting nodes in a sequence, allowing for more complex logic flows.
-   **Blueprint Persistence:** Blueprints can be saved to and loaded from a JSON file on the backend.
-   **Rust Backend:** Powered by the Bevy game engine (for game loop and ECS) and the Warp web framework (for API and serving the frontend).

## Getting Started

Follow these instructions to get a copy of the project up and running on your local machine.

### Prerequisites

Before you begin, ensure you have the following installed:

-   **Rust:** [Install Rust](https://www.rust-lang.org/tools/install) (Rustup is recommended).
-   **Node.js & npm/Yarn:** For the frontend development. [Install Node.js](https://nodejs.org/en/download/) (which includes npm) or [Yarn](https://yarnpkg.com/getting-started/install).

### Installation

1.  **Clone the repository:**
    ```bash
    git clone https://github.com/XPOL555/rust-bevy-blueprint.git
    cd blueprint_system
    ```

2.  **Frontend Setup:**
    Navigate to the `frontend` directory, install dependencies, and build the project.
    ```bash
    cd frontend
    npm install # or yarn install
    npm run build # or yarn build
    cd ..
    ```

3.  **Backend Setup:**
    The Rust backend dependencies will be automatically downloaded when you first build or run the project.

### Running the Application

From the root of the project directory, run the Rust application:

```bash
cargo run
```

This will:
-   Start the Rust backend server, which also serves the built frontend.
-   Listen for API requests on `http://localhost:3030`.
-   Initialize the Bevy game engine, which will execute the blueprint logic.

Open your web browser and navigate to `http://localhost:3030` to access the blueprint editor.

## Usage

1.  **Access the Editor:** Open `http://localhost:3030` in your web browser. You will see the `Begin Play` and `Event Tick` nodes.
2.  **Add Nodes:** Click the "Add Print Log Node" button to add new `Print Log` nodes to the canvas.
3.  **Connect Nodes:** Drag from the output handle (right side) of a node to the input handle (left side) of another node to create connections. Arrows indicate the direction of execution.
4.  **Edit Print Log Messages:** Click on the input field within a `Print Log` node to change its message.
5.  **Save Blueprint:** Click the "Save Blueprint" button to persist your graph. The blueprint will be saved to `blueprints/last_graph.json` and loaded automatically on subsequent runs.
6.  **Delete Edges/Nodes:** Select an edge or node and press the `Delete` key to remove it.

## Project Structure

-   `./`: Root directory of the Rust project.
-   `Cargo.toml`: Rust project manifest.
-   `src/main.rs`: Main Rust application logic, including the web server, blueprint VM, and Bevy integration.
-   `frontend/`: Contains the ReactFlow web editor.
    -   `frontend/src/App.jsx`: Main React component for the blueprint editor.
    -   `frontend/dist/`: Built frontend assets (generated after `npm run build`).
-   `blueprints/last_graph.json`: The file where the last saved blueprint is stored.

## Future Enhancements

-   More node types (e.g., arithmetic operations, conditional logic, variables).
-   Node groups and comments.
-   Improved error handling and visual feedback in the editor.
-   Support for different blueprint files.
-   A more robust VM with a stack-based execution model.

## Contributing

Contributions are welcome! Please feel free to open issues or submit pull requests.

## License

This project is open-source and available under the [MIT License](LICENSE).
