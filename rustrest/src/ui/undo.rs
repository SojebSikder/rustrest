//! Undo / redo for `text_input` and `text_editor`.
//!
//! [`input`] and [`editor`] wrap a widget and keep a per-widget history in
//! the widget tree. Ctrl+Z undoes, Ctrl+Y or Ctrl+Shift+Z redoes (Cmd on macOS).
//! The wrapped widget applies a restored value itself: it is sent a "select all"
//! followed by an IME commit of the old text. Its normal `on_input` / `on_action`
//! messages carry the change, so app code needs no undo-specific messages.

use std::time::{Duration, Instant};

use iced::advanced::input_method;
use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Operation, Tree, operation, tree};
use iced::advanced::{Clipboard, Shell, overlay, renderer};
use iced::keyboard::{self, Key, key};
use iced::widget::text_editor;
use iced::{Element, Event, Length, Rectangle, Renderer, Size, Theme, Vector, mouse};

/// edits closer together than this undo as one step.
const GROUP_WINDOW: Duration = Duration::from_millis(800);
const MAX_HISTORY: usize = 200;

/// adds undo / redo to a `text_input` whose value is `value`.
pub fn input<'a, Message: 'a>(
    widget: impl Into<Element<'a, Message>>,
    value: impl Into<String>,
) -> Element<'a, Message> {
    Element::new(Undoable {
        content: widget.into(),
        source: Source::Text(value.into()),
    })
}

/// adds undo / redo to an editable `text_editor` showing `content`.
pub fn editor<'a, Message: 'a>(
    widget: impl Into<Element<'a, Message>>,
    content: &'a text_editor::Content,
) -> Element<'a, Message> {
    Element::new(Undoable {
        content: widget.into(),
        source: Source::Editor(content),
    })
}

enum Source<'a> {
    Text(String),
    /// read lazily: only needed on key presses while focused.
    Editor(&'a text_editor::Content),
}

impl Source<'_> {
    fn text(&self) -> String {
        match self {
            Source::Text(text) => text.clone(),
            Source::Editor(content) => content.text(),
        }
    }
}

struct Undoable<'a, Message> {
    content: Element<'a, Message>,
    source: Source<'a>,
}

#[derive(Default)]
struct History {
    focused: bool,
    /// the value as last seen.
    current: String,
    undo: Vec<String>,
    redo: Vec<String>,
    /// when the last recorded edit happened, for grouping.
    last_edit: Option<Instant>,
    /// the wrapped widget handled an event since the last sync, so a change
    /// in value is the user's edit rather than the app swapping the value.
    edited: bool,
    /// an undo / redo was sent and the app hasn't shown its result yet.
    awaiting: bool,
}

impl History {
    fn reset(&mut self, value: String) {
        *self = History {
            focused: self.focused,
            current: value,
            ..History::default()
        };
    }

    /// records the value the widget now shows.
    fn sync(&mut self, value: String) {
        if value == self.current {
            self.awaiting = false;
            self.edited = false;
            return;
        }
        if self.awaiting {
            // still showing the value from before our own undo / redo
            return;
        }
        if !self.edited {
            // the app changed the value (another request opened, a reload...)
            self.reset(value);
            return;
        }

        let now = Instant::now();
        let grouped = self
            .last_edit
            .is_some_and(|at| now.duration_since(at) < GROUP_WINDOW);
        if !grouped || self.undo.is_empty() {
            self.undo.push(std::mem::take(&mut self.current));
            if self.undo.len() > MAX_HISTORY {
                self.undo.remove(0);
            }
        }
        self.redo.clear();
        self.current = value;
        self.last_edit = Some(now);
        self.edited = false;
    }

    /// moves one step back (or forward). returns the value to restore.
    fn step(&mut self, redo: bool) -> Option<String> {
        let (from, to) = if redo {
            (&mut self.redo, &mut self.undo)
        } else {
            (&mut self.undo, &mut self.redo)
        };
        let target = from.pop()?;
        to.push(std::mem::replace(&mut self.current, target.clone()));
        // the next edit starts a fresh step
        self.last_edit = None;
        self.edited = false;
        self.awaiting = true;
        Some(target)
    }
}

enum Command {
    Undo,
    Redo,
}

fn command(event: &Event) -> Option<Command> {
    let Event::Keyboard(keyboard::Event::KeyPressed {
        key,
        physical_key,
        modifiers,
        ..
    }) = event
    else {
        return None;
    };
    match key {
        Key::Named(key::Named::Undo) => return Some(Command::Undo),
        Key::Named(key::Named::Redo) => return Some(Command::Redo),
        _ => {}
    }
    if !modifiers.command() || modifiers.alt() {
        return None;
    }
    match key.to_latin(*physical_key) {
        Some('z') if modifiers.shift() => Some(Command::Redo),
        Some('z') => Some(Command::Undo),
        Some('y') if !modifiers.shift() => Some(Command::Redo),
        _ => None,
    }
}

/// events after which the shown value may differ because of the user.
fn may_edit(event: &Event) -> bool {
    matches!(
        event,
        Event::Keyboard(keyboard::Event::KeyPressed { .. }) | Event::InputMethod(_)
    )
}

struct IsFocused(bool);

impl Operation for IsFocused {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }

    fn focusable(
        &mut self,
        _id: Option<&iced::advanced::widget::Id>,
        _bounds: Rectangle,
        state: &mut dyn operation::Focusable,
    ) {
        self.0 |= state.is_focused();
    }
}

struct SelectAll;

impl Operation for SelectAll {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }

    fn text_input(
        &mut self,
        _id: Option<&iced::advanced::widget::Id>,
        _bounds: Rectangle,
        state: &mut dyn operation::TextInput,
    ) {
        state.select_all();
    }
}

fn select_all_key() -> Event {
    Event::Keyboard(keyboard::Event::KeyPressed {
        key: Key::Character("a".into()),
        modified_key: Key::Character("a".into()),
        physical_key: key::Physical::Code(key::Code::KeyA),
        location: keyboard::Location::Standard,
        modifiers: keyboard::Modifiers::COMMAND,
        text: None,
        repeat: false,
    })
}

impl<'a, Message> iced::advanced::Widget<Message, Theme, Renderer> for Undoable<'a, Message> {
    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn size_hint(&self) -> Size<Length> {
        self.content.as_widget().size_hint()
    }

    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<History>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(History::default())
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.content
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        self.content
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, operation);
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let mut is_focused = IsFocused(false);
        self.content.as_widget_mut().operate(
            &mut tree.children[0],
            layout,
            renderer,
            &mut is_focused,
        );

        let history = tree.state.downcast_mut::<History>();
        if !is_focused.0 {
            history.focused = false;
        } else {
            if !history.focused {
                // history only covers one focus session's worth of a value.
                // the app may have swapped it while we weren't looking.
                history.focused = true;
                history.reset(self.source.text());
            } else if may_edit(event) {
                history.sync(self.source.text());
            }

            if let Some(command) = command(event) {
                let target = history.step(matches!(command, Command::Redo));
                if let Some(target) = target {
                    let child = &mut tree.children[0];
                    self.content
                        .as_widget_mut()
                        .operate(child, layout, renderer, &mut SelectAll);
                    for event in [
                        select_all_key(),
                        Event::InputMethod(input_method::Event::Commit(target)),
                    ] {
                        self.content.as_widget_mut().update(
                            child, &event, layout, cursor, renderer, clipboard, shell, viewport,
                        );
                    }
                }
                shell.capture_event();
                return;
            }
        }

        let was_captured = shell.is_event_captured();
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
        // only events the widget handled count: a shortcut it ignores (say, switching tabs)
        // may change the value without the user editing it.
        // text_editor doesn't capture IME commits, so those count regardless.
        let handled = !was_captured && shell.is_event_captured();
        let committed = matches!(event, Event::InputMethod(input_method::Event::Commit(_)));
        if is_focused.0 && (handled || committed) {
            tree.state.downcast_mut::<History>().edited = true;
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        self.content.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.content.as_widget().mouse_interaction(
            &tree.children[0],
            layout,
            cursor,
            viewport,
            renderer,
        )
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}
