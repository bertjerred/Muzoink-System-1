//! Interactive Iced 0.14 Canvas rendering draggable MIDI nodes and cubic Bézier patch cables.

use iced::mouse;
use iced::widget::canvas::{self, Canvas, Event, Frame, Geometry, Path, Stroke, Text};
use iced::{Color, Element, Fill, Point, Rectangle, Renderer, Size, Theme, Vector};

use crate::model::{NodeId, NodeKind, PatchGraph, PatchNode, PortDir, PortId};

const NODE_WIDTH: f32 = 210.0;
const HEADER_HEIGHT: f32 = 44.0;
const PORT_ROW_HEIGHT: f32 = 26.0;
const PORT_RADIUS: f32 = 6.5;
const PORT_HIT_RADIUS: f32 = 12.0;

#[derive(Debug, Clone, Copy)]
pub enum PatchbayEvent {
    MoveNode { id: NodeId, x: f32, y: f32 },
    Connect { from: PortId, to: PortId },
    DisconnectPort(PortId),
}

pub fn view<'a>(graph: &'a PatchGraph) -> Element<'a, PatchbayEvent> {
    Canvas::new(PatchbayProgram { graph })
        .width(Fill)
        .height(Fill)
        .into()
}

#[derive(Debug, Default)]
enum DragState {
    #[default]
    Idle,
    DraggingNode {
        id: NodeId,
        grab_offset: Vector,
    },
    DraggingCable {
        from: PortId,
        cursor: Point,
    },
}

struct PatchbayProgram<'a> {
    graph: &'a PatchGraph,
}

impl canvas::Program<PatchbayEvent> for PatchbayProgram<'_> {
    type State = DragState;

    fn update(
        &self,
        state: &mut Self::State,
        event: &Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<canvas::Action<PatchbayEvent>> {
        let cursor_pos = cursor.position_in(bounds)?;

        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                // 1. Check ports first (highest hit priority)
                if let Some(port) = self.hit_test_port(cursor_pos) {
                    *state = DragState::DraggingCable {
                        from: port,
                        cursor: cursor_pos,
                    };
                    return Some(canvas::Action::request_redraw().and_capture());
                }

                // 2. Check node bodies (top-most drawn last)
                if let Some((node, origin)) = self.hit_test_node(cursor_pos) {
                    *state = DragState::DraggingNode {
                        id: node.id,
                        grab_offset: cursor_pos - origin,
                    };
                    return Some(canvas::Action::request_redraw().and_capture());
                }

                None
            }

            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right)) => {
                if let Some(port) = self.hit_test_port(cursor_pos) {
                    *state = DragState::Idle;
                    return Some(
                        canvas::Action::publish(PatchbayEvent::DisconnectPort(port)).and_capture(),
                    );
                }
                None
            }

            Event::Mouse(mouse::Event::CursorMoved { .. }) => match state {
                DragState::Idle => None,
                DragState::DraggingNode { id, grab_offset } => {
                    let target = cursor_pos - *grab_offset;
                    Some(
                        canvas::Action::publish(PatchbayEvent::MoveNode {
                            id: *id,
                            x: target.x,
                            y: target.y,
                        })
                        .and_capture(),
                    )
                }
                DragState::DraggingCable { cursor, .. } => {
                    *cursor = cursor_pos;
                    Some(canvas::Action::request_redraw().and_capture())
                }
            },

            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                let prev = std::mem::take(state);
                match prev {
                    DragState::DraggingCable { from, .. } => {
                        if let Some(to) = self.hit_test_port(cursor_pos) {
                            return Some(
                                canvas::Action::publish(PatchbayEvent::Connect { from, to })
                                    .and_capture(),
                            );
                        }
                        Some(canvas::Action::request_redraw().and_capture())
                    }
                    DragState::DraggingNode { .. } => {
                        Some(canvas::Action::request_redraw().and_capture())
                    }
                    DragState::Idle => None,
                }
            }

            _ => None,
        }
    }

    fn draw(
        &self,
        state: &Self::State,
        renderer: &Renderer,
        theme: &Theme,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        let palette = theme.extended_palette();

        // Subtle patchbay dot/line grid
        draw_grid(&mut frame, bounds.size(), palette.background.strong.color);

        // Draw existing patch cables
        for cable in &self.graph.cables {
            if let (Some(a), Some(b)) = (self.port_center(cable.from), self.port_center(cable.to)) {
                let active = self.graph.last_active_nodes.contains(&cable.from.node)
                    && self.graph.last_active_nodes.contains(&cable.to.node);
                let color = if active {
                    palette.success.base.color
                } else {
                    palette.primary.base.color
                };
                draw_cable(&mut frame, a, b, color, if active { 3.5 } else { 2.5 });
            }
        }

        // Draw live rubber-band cable while dragging
        if let DragState::DraggingCable { from, cursor: end } = state
            && let Some(start) = self.port_center(*from)
        {
            let (p0, p1) = match from.dir {
                PortDir::Output => (start, *end),
                PortDir::Input => (*end, start),
            };
            draw_cable(&mut frame, p0, p1, palette.warning.base.color, 2.5);
        }

        // Draw nodes on top of cables
        let hovered_port = cursor
            .position_in(bounds)
            .and_then(|pos| self.hit_test_port(pos));

        for node in &self.graph.nodes {
            let active = self.graph.last_active_nodes.contains(&node.id);
            draw_node(&mut frame, node, theme, active, hovered_port);
        }

        vec![frame.into_geometry()]
    }

    fn mouse_interaction(
        &self,
        state: &Self::State,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> mouse::Interaction {
        match state {
            DragState::DraggingNode { .. } => mouse::Interaction::Grabbing,
            DragState::DraggingCable { .. } => mouse::Interaction::Crosshair,
            DragState::Idle => {
                if let Some(pos) = cursor.position_in(bounds) {
                    if self.hit_test_port(pos).is_some() {
                        return mouse::Interaction::Crosshair;
                    }
                    if self.hit_test_node(pos).is_some() {
                        return mouse::Interaction::Grab;
                    }
                }
                mouse::Interaction::default()
            }
        }
    }
}

impl PatchbayProgram<'_> {
    fn hit_test_port(&self, pos: Point) -> Option<PortId> {
        for node in self.graph.nodes.iter().rev() {
            for (idx, port) in node.ports.iter().enumerate() {
                let id = PortId {
                    node: node.id,
                    index: idx,
                    dir: port.dir,
                };
                if let Some(center) = self.port_center(id)
                    && center.distance(pos) <= PORT_HIT_RADIUS
                {
                    return Some(id);
                }
            }
        }
        None
    }

    fn hit_test_node(&self, pos: Point) -> Option<(&PatchNode, Point)> {
        for node in self.graph.nodes.iter().rev() {
            let rect = node_rect(node);
            if rect.contains(pos) {
                return Some((node, Point::new(node.x, node.y)));
            }
        }
        None
    }

    fn port_center(&self, port: PortId) -> Option<Point> {
        let node = self.graph.node(port.node)?;
        port_center_for_node(node, port.index, port.dir)
    }
}

fn node_rect(node: &PatchNode) -> Rectangle {
    let in_count = node.inputs().count();
    let out_count = node.outputs().count();
    let rows = in_count.max(out_count).max(1) as f32;
    let height = HEADER_HEIGHT + rows * PORT_ROW_HEIGHT + 12.0;
    Rectangle {
        x: node.x,
        y: node.y,
        width: NODE_WIDTH,
        height,
    }
}

fn port_center_for_node(node: &PatchNode, port_index: usize, dir: PortDir) -> Option<Point> {
    let row = match dir {
        PortDir::Input => node.inputs().position(|(i, _)| i == port_index)?,
        PortDir::Output => node.outputs().position(|(i, _)| i == port_index)?,
    };
    let x = match dir {
        PortDir::Input => node.x,
        PortDir::Output => node.x + NODE_WIDTH,
    };
    let y = node.y + HEADER_HEIGHT + 16.0 + (row as f32) * PORT_ROW_HEIGHT;
    Some(Point::new(x, y))
}

fn draw_grid(frame: &mut Frame, size: Size, grid_color: Color) {
    let step = 28.0;
    let line_color = Color {
        a: 0.25,
        ..grid_color
    };
    let path = Path::new(|p| {
        let mut x = step;
        while x < size.width {
            p.move_to(Point::new(x, 0.0));
            p.line_to(Point::new(x, size.height));
            x += step;
        }
        let mut y = step;
        while y < size.height {
            p.move_to(Point::new(0.0, y));
            p.line_to(Point::new(size.width, y));
            y += step;
        }
    });
    frame.stroke(&path, Stroke::default().with_width(1.0).with_color(line_color));
}

fn draw_cable(frame: &mut Frame, from: Point, to: Point, color: Color, width: f32) {
    let dx = ((to.x - from.x).abs() * 0.5).max(55.0);
    let c1 = Point::new(from.x + dx, from.y);
    let c2 = Point::new(to.x - dx, to.y);

    let path = Path::new(|p| {
        p.move_to(from);
        p.bezier_curve_to(c1, c2, to);
    });
    frame.stroke(&path, Stroke::default().with_width(width).with_color(color));
}

fn draw_node(
    frame: &mut Frame,
    node: &PatchNode,
    theme: &Theme,
    active: bool,
    hovered_port: Option<PortId>,
) {
    let palette = theme.extended_palette();
    let rect = node_rect(node);

    let accent = match node.kind {
        NodeKind::Source => palette.primary.base.color,
        NodeKind::Router => palette.warning.base.color,
        NodeKind::Sink => palette.success.base.color,
    };

    // Body background
    let body = Path::rounded_rectangle(rect.position(), rect.size(), 8.0.into());
    frame.fill(&body, palette.background.weak.color);

    // Header band
    let header = Path::rounded_rectangle(
        rect.position(),
        Size::new(rect.width, HEADER_HEIGHT),
        8.0.into(),
    );
    frame.fill(
        &header,
        Color {
            a: 0.28,
            ..accent
        },
    );

    // Border (highlights when MIDI just flowed through this node)
    let border_color = if active { accent } else { palette.background.strong.color };
    frame.stroke(
        &body,
        Stroke::default()
            .with_width(if active { 2.5 } else { 1.5 })
            .with_color(border_color),
    );

    // Node title & subtitle
    frame.fill_text(Text {
        content: node.title.clone(),
        position: Point::new(rect.x + 12.0, rect.y + 8.0),
        color: palette.background.weak.text,
        size: 14.0.into(),
        ..Text::default()
    });
    frame.fill_text(Text {
        content: node.subtitle.clone(),
        position: Point::new(rect.x + 12.0, rect.y + 26.0),
        color: Color {
            a: 0.72,
            ..palette.background.weak.text
        },
        size: 11.0.into(),
        ..Text::default()
    });

    // Ports + labels
    for (idx, port) in node.ports.iter().enumerate() {
        let port_id = PortId {
            node: node.id,
            index: idx,
            dir: port.dir,
        };
        if let Some(center) = port_center_for_node(node, idx, port.dir) {
            let is_hovered = hovered_port == Some(port_id);
            let circle = Path::circle(
                center,
                if is_hovered {
                    PORT_RADIUS + 2.0
                } else {
                    PORT_RADIUS
                },
            );
            let fill_color = match port.dir {
                PortDir::Input => palette.success.base.color,
                PortDir::Output => palette.primary.base.color,
            };
            frame.fill(&circle, fill_color);
            frame.stroke(
                &circle,
                Stroke::default()
                    .with_width(1.5)
                    .with_color(palette.background.base.color),
            );

            let label_pos = match port.dir {
                PortDir::Input => Point::new(center.x + 12.0, center.y - 7.0),
                PortDir::Output => Point::new(center.x - 62.0, center.y - 7.0),
            };
            frame.fill_text(Text {
                content: port.name.clone(),
                position: label_pos,
                color: palette.background.weak.text,
                size: 12.0.into(),
                ..Text::default()
            });
        }
    }
}
