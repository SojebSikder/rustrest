//! Vertical scrollbar for the response body editor.
//!
//! The editor scrolls itself (so only the lines in view are laid out) and
//! draws no scrollbar of its own. This one is drawn beside it from the
//! mirrored offset in [`super::response_scroll::EditorScroll`] and reports
//! the offset the user drags or clicks it to.

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Tree, tree};
use iced::advanced::{Clipboard, Shell, renderer};
use iced::{Border, Color, Element, Event, Length, Rectangle, Renderer, Size, Theme, mouse};

/// width of the whole bar, which is also its hit area
pub const WIDTH: f32 = 10.0;
const THUMB_THICKNESS: f32 = 4.0;
const MIN_THUMB: f32 = 20.0;
/// text lines scrolled per wheel "line", matching `text_editor`.
const WHEEL_TEXT_LINES: f32 = 4.0;

pub struct VScrollbar<'a, Message> {
    offset: f32,
    max_offset: f32,
    line_height: f32,
    on_scroll: Box<dyn Fn(f32) -> Message + 'a>,
}

/// `offset` is in `0..=max_offset`; `on_scroll` gets the offset to move to.
pub fn vscrollbar<'a, Message>(
    offset: f32,
    max_offset: f32,
    line_height: f32,
    on_scroll: impl Fn(f32) -> Message + 'a,
) -> VScrollbar<'a, Message> {
    VScrollbar {
        offset,
        max_offset: max_offset.max(0.0),
        line_height,
        on_scroll: Box::new(on_scroll),
    }
}

#[derive(Default)]
struct State {
    /// where along the thumb it was grabbed, while dragging
    drag: Option<f32>,
}

impl<Message> VScrollbar<'_, Message> {
    fn track(bounds: Rectangle) -> Rectangle {
        Rectangle {
            y: bounds.y + 2.0,
            height: (bounds.height - 4.0).max(0.0),
            ..bounds
        }
    }

    /// (top, length) of the thumb in `track`
    fn thumb(&self, track: Rectangle) -> (f32, f32) {
        let content = track.height + self.max_offset;
        let len = (track.height * track.height / content.max(1.0))
            .clamp(MIN_THUMB.min(track.height), track.height);
        let progress = if self.max_offset > 0.0 {
            (self.offset / self.max_offset).clamp(0.0, 1.0)
        } else {
            0.0
        };
        (track.y + (track.height - len) * progress, len)
    }

    fn offset_for_thumb(&self, track: Rectangle, thumb_top: f32) -> f32 {
        let (_, len) = self.thumb(track);
        let free = (track.height - len).max(1.0);
        (((thumb_top - track.y) / free) * self.max_offset).clamp(0.0, self.max_offset)
    }

    fn scroll_to(&self, offset: f32, shell: &mut Shell<'_, Message>) {
        let offset = offset.clamp(0.0, self.max_offset);
        if offset != self.offset {
            shell.publish((self.on_scroll)(offset));
        }
    }
}

impl<Message> iced::advanced::Widget<Message, Theme, Renderer> for VScrollbar<'_, Message> {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fixed(WIDTH), Length::Fill)
    }

    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn layout(
        &mut self,
        _tree: &mut Tree,
        _renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        layout::Node::new(limits.resolve(Length::Fixed(WIDTH), Length::Fill, Size::ZERO))
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _viewport: &Rectangle,
    ) {
        if self.max_offset <= 0.0 {
            return;
        }
        let bounds = layout.bounds();
        let track = Self::track(bounds);
        let state = tree.state.downcast_mut::<State>();

        match event {
            Event::Mouse(mouse::Event::WheelScrolled { delta }) if cursor.is_over(bounds) => {
                let dy = match *delta {
                    mouse::ScrollDelta::Lines { y, .. } => y * WHEEL_TEXT_LINES * self.line_height,
                    mouse::ScrollDelta::Pixels { y, .. } => y,
                };
                self.scroll_to(self.offset - dy, shell);
                shell.capture_event();
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let Some(position) = cursor.position_over(bounds) else {
                    return;
                };
                let (thumb_top, thumb_len) = self.thumb(track);
                let grab = if (thumb_top..=thumb_top + thumb_len).contains(&position.y) {
                    position.y - thumb_top
                } else {
                    // clicking the track jumps the thumb's center there
                    let grab = thumb_len / 2.0;
                    self.scroll_to(self.offset_for_thumb(track, position.y - grab), shell);
                    grab
                };
                state.drag = Some(grab);
                shell.capture_event();
            }
            Event::Mouse(mouse::Event::CursorMoved { position }) => {
                if let Some(grab) = state.drag {
                    self.scroll_to(self.offset_for_thumb(track, position.y - grab), shell);
                    shell.capture_event();
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
                if state.drag.take().is_some() =>
            {
                shell.request_redraw();
                shell.capture_event();
            }
            _ => {}
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        _theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
    ) {
        use iced::advanced::Renderer as _;

        if self.max_offset <= 0.0 {
            return;
        }
        let bounds = layout.bounds();
        let track = Self::track(bounds);
        let (thumb_top, thumb_len) = self.thumb(track);
        let state = tree.state.downcast_ref::<State>();

        let mut color = crate::theme::colors().border;
        if !(cursor.is_over(bounds) || state.drag.is_some()) {
            color = Color {
                a: color.a * 0.7,
                ..color
            };
        }
        renderer.fill_quad(
            renderer::Quad {
                bounds: Rectangle {
                    x: bounds.x + (bounds.width - THUMB_THICKNESS) / 2.0,
                    y: thumb_top,
                    width: THUMB_THICKNESS,
                    height: thumb_len,
                },
                border: Border {
                    radius: (THUMB_THICKNESS / 2.0).into(),
                    ..Border::default()
                },
                ..renderer::Quad::default()
            },
            color,
        );
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        _renderer: &Renderer,
    ) -> mouse::Interaction {
        let dragging = tree.state.downcast_ref::<State>().drag.is_some();
        if self.max_offset > 0.0 && (dragging || cursor.is_over(layout.bounds())) {
            mouse::Interaction::Idle
        } else {
            mouse::Interaction::None
        }
    }
}

impl<'a, Message: 'a> From<VScrollbar<'a, Message>> for Element<'a, Message> {
    fn from(bar: VScrollbar<'a, Message>) -> Self {
        Element::new(bar)
    }
}
