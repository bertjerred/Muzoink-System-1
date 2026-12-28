//! Pure, GUI-independent MIDI patchbay domain model for Muzoink S1.
//!
//! Designed to follow The Elm Architecture: this module has zero dependency
//! on Iced widgets or PipeWire, making routing logic trivially unit-testable
//! and ready to bridge to `pipewire-rs` (`pw_registry` / `pw_link` / `pw_filter`)
//! in a future milestone.

use std::collections::{HashSet, VecDeque};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NodeId(pub usize);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PortId {
    pub node: NodeId,
    pub index: usize,
    pub dir: PortDir,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PortDir {
    Input,
    Output,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeKind {
    Source,
    Router,
    Sink,
}

#[derive(Debug, Clone)]
pub struct PortSpec {
    pub name: String,
    pub dir: PortDir,
}

#[derive(Debug, Clone)]
pub struct PatchNode {
    pub id: NodeId,
    pub title: String,
    pub subtitle: String,
    pub kind: NodeKind,
    pub x: f32,
    pub y: f32,
    pub ports: Vec<PortSpec>,
}

impl PatchNode {
    pub fn inputs(&self) -> impl Iterator<Item = (usize, &PortSpec)> {
        self.ports
            .iter()
            .enumerate()
            .filter(|(_, p)| p.dir == PortDir::Input)
    }

    pub fn outputs(&self) -> impl Iterator<Item = (usize, &PortSpec)> {
        self.ports
            .iter()
            .enumerate()
            .filter(|(_, p)| p.dir == PortDir::Output)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Cable {
    pub from: PortId,
    pub to: PortId,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TestMidiEvent {
    NoteOnC4,
    NoteOffC4,
    Cc74Timbre,
    UmpMidi2NoteOnC4,
}

impl TestMidiEvent {
    pub fn label(self) -> &'static str {
        match self {
            Self::NoteOnC4 => "Note On C4 (Ch 1, vel 100)",
            Self::NoteOffC4 => "Note Off C4 (Ch 1)",
            Self::Cc74Timbre => "CC#74 Timbre = 96 (Ch 1)",
            Self::UmpMidi2NoteOnC4 => "MIDI 2.0 UMP Note On C4 (16-bit vel 0xC800)",
        }
    }

    pub fn wire_preview(self) -> &'static str {
        match self {
            Self::NoteOnC4 => "MIDI 1.0 [90 3C 64]",
            Self::NoteOffC4 => "MIDI 1.0 [80 3C 40]",
            Self::Cc74Timbre => "MIDI 1.0 [B0 4A 60]",
            Self::UmpMidi2NoteOnC4 => "UMP MT=0x4 [40903C00 C8000000]",
        }
    }
}

#[derive(Debug, Clone)]
pub struct PatchGraph {
    pub nodes: Vec<PatchNode>,
    pub cables: Vec<Cable>,
    pub last_active_nodes: HashSet<NodeId>,
    pub event_log: Vec<String>,
    next_seq: u64,
}

impl Default for PatchGraph {
    fn default() -> Self {
        let mut graph = Self {
            nodes: vec![
                PatchNode {
                    id: NodeId(0),
                    title: "MIDI Controller".into(),
                    subtitle: "Virtual Source (Ch 1)".into(),
                    kind: NodeKind::Source,
                    x: 40.0,
                    y: 70.0,
                    ports: vec![PortSpec {
                        name: "MIDI Out".into(),
                        dir: PortDir::Output,
                    }],
                },
                PatchNode {
                    id: NodeId(1),
                    title: "Muzoink S1 Router".into(),
                    subtitle: "PipeWire Node (Future)".into(),
                    kind: NodeKind::Router,
                    x: 340.0,
                    y: 50.0,
                    ports: vec![
                        PortSpec {
                            name: "MIDI In".into(),
                            dir: PortDir::Input,
                        },
                        PortSpec {
                            name: "Thru A".into(),
                            dir: PortDir::Output,
                        },
                        PortSpec {
                            name: "Thru B".into(),
                            dir: PortDir::Output,
                        },
                    ],
                },
                PatchNode {
                    id: NodeId(2),
                    title: "Soft Synth".into(),
                    subtitle: "SPA_CONTROL_UMP Sink".into(),
                    kind: NodeKind::Sink,
                    x: 660.0,
                    y: 35.0,
                    ports: vec![PortSpec {
                        name: "MIDI In".into(),
                        dir: PortDir::Input,
                    }],
                },
                PatchNode {
                    id: NodeId(3),
                    title: "MIDI Monitor".into(),
                    subtitle: "Event Inspector".into(),
                    kind: NodeKind::Sink,
                    x: 660.0,
                    y: 195.0,
                    ports: vec![PortSpec {
                        name: "In".into(),
                        dir: PortDir::Input,
                    }],
                },
            ],
            cables: Vec::new(),
            last_active_nodes: HashSet::new(),
            event_log: vec![
                "Muzoink S1 Patchbay ready — drag nodes, drag Output -> Input to patch, right-click a port to unplug."
                    .into(),
            ],
            next_seq: 1,
        };

        // Seed a default initial patch: Controller -> Router -> Synth & Monitor
        let _ = graph.connect(
            PortId {
                node: NodeId(0),
                index: 0,
                dir: PortDir::Output,
            },
            PortId {
                node: NodeId(1),
                index: 0,
                dir: PortDir::Input,
            },
        );
        let _ = graph.connect(
            PortId {
                node: NodeId(1),
                index: 1,
                dir: PortDir::Output,
            },
            PortId {
                node: NodeId(2),
                index: 0,
                dir: PortDir::Input,
            },
        );
        let _ = graph.connect(
            PortId {
                node: NodeId(1),
                index: 2,
                dir: PortDir::Output,
            },
            PortId {
                node: NodeId(3),
                index: 0,
                dir: PortDir::Input,
            },
        );

        graph
    }
}

impl PatchGraph {
    pub fn node(&self, id: NodeId) -> Option<&PatchNode> {
        self.nodes.iter().find(|n| n.id == id)
    }

    pub fn node_mut(&mut self, id: NodeId) -> Option<&mut PatchNode> {
        self.nodes.iter_mut().find(|n| n.id == id)
    }

    pub fn move_node(&mut self, id: NodeId, x: f32, y: f32) {
        if let Some(node) = self.node_mut(id) {
            node.x = x.max(12.0);
            node.y = y.max(12.0);
        }
    }

    /// Connect an Output port to an Input port (preventing self-loops and duplicates).
    pub fn connect(&mut self, a: PortId, b: PortId) -> bool {
        let (from, to) = match (a.dir, b.dir) {
            (PortDir::Output, PortDir::Input) => (a, b),
            (PortDir::Input, PortDir::Output) => (b, a),
            _ => return false,
        };

        if from.node == to.node {
            return false;
        }

        let cable = Cable { from, to };
        if self.cables.contains(&cable) {
            return false;
        }

        self.cables.push(cable);
        self.push_log(format!(
            "PATCH: {}.{} -> {}.{}",
            self.node_title(from.node),
            self.port_name(from),
            self.node_title(to.node),
            self.port_name(to)
        ));
        true
    }

    pub fn disconnect_port(&mut self, port: PortId) -> usize {
        let before = self.cables.len();
        self.cables.retain(|c| c.from != port && c.to != port);
        let removed = before - self.cables.len();
        if removed > 0 {
            self.push_log(format!(
                "UNPLUG: removed {removed} cable(s) from {}.{}",
                self.node_title(port.node),
                self.port_name(port)
            ));
        }
        removed
    }

    pub fn disconnect_all(&mut self) {
        let count = self.cables.len();
        self.cables.clear();
        self.last_active_nodes.clear();
        if count > 0 {
            self.push_log(format!("UNPLUG ALL: cleared {count} cable(s)."));
        }
    }

    /// Propagate a simulated MIDI event from NodeId(0) through all connected cables (BFS).
    pub fn trigger_midi(&mut self, event: TestMidiEvent) -> Vec<NodeId> {
        let start = NodeId(0);
        let mut visited = HashSet::new();
        let mut queue = VecDeque::new();
        let mut reached = Vec::new();

        visited.insert(start);
        queue.push_back(start);

        while let Some(current) = queue.pop_front() {
            reached.push(current);
            for cable in &self.cables {
                if cable.from.node == current && visited.insert(cable.to.node) {
                    queue.push_back(cable.to.node);
                }
            }
        }

        self.last_active_nodes = visited;

        let targets: Vec<String> = reached
            .iter()
            .skip(1)
            .map(|id| self.node_title(*id).to_string())
            .collect();

        let route_summary = if targets.is_empty() {
            "unpatched (no downstream nodes)".to_string()
        } else {
            format!("delivered to [{}]", targets.join(", "))
        };

        let seq = self.next_seq;
        self.next_seq += 1;
        self.push_log(format!(
            "#{seq:03} {} | {} -> {route_summary}",
            event.wire_preview(),
            event.label()
        ));

        reached
    }

    pub fn clear_log(&mut self) {
        self.event_log.clear();
        self.last_active_nodes.clear();
    }

    fn node_title(&self, id: NodeId) -> &str {
        self.node(id).map(|n| n.title.as_str()).unwrap_or("?")
    }

    fn port_name(&self, port: PortId) -> &str {
        self.node(port.node)
            .and_then(|n| n.ports.get(port.index))
            .map(|p| p.name.as_str())
            .unwrap_or("?")
    }

    fn push_log(&mut self, line: String) {
        self.event_log.push(line);
        if self.event_log.len() > 200 {
            let drain = self.event_log.len() - 200;
            self.event_log.drain(0..drain);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_patch_routes_midi_to_all_nodes() {
        let mut graph = PatchGraph::default();
        let reached = graph.trigger_midi(TestMidiEvent::UmpMidi2NoteOnC4);
        assert_eq!(reached.len(), 4);
        assert!(reached.contains(&NodeId(2)));
        assert!(reached.contains(&NodeId(3)));
    }

    #[test]
    fn unplugging_router_input_isolates_downstream_nodes() {
        let mut graph = PatchGraph::default();
        let removed = graph.disconnect_port(PortId {
            node: NodeId(1),
            index: 0,
            dir: PortDir::Input,
        });
        assert_eq!(removed, 1);

        let reached = graph.trigger_midi(TestMidiEvent::NoteOnC4);
        assert_eq!(reached, vec![NodeId(0)]);
    }

    #[test]
    fn self_loop_and_same_direction_connections_are_rejected() {
        let mut graph = PatchGraph::default();
        let router_in = PortId {
            node: NodeId(1),
            index: 0,
            dir: PortDir::Input,
        };
        let router_out = PortId {
            node: NodeId(1),
            index: 1,
            dir: PortDir::Output,
        };
        let synth_in = PortId {
            node: NodeId(2),
            index: 0,
            dir: PortDir::Input,
        };

        assert!(!graph.connect(router_out, router_in));
        assert!(!graph.connect(router_in, synth_in));
    }
}
